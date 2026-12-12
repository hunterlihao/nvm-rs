//! HTTP 客户端：代理识别、超时、下载进度和镜像回退。

use std::io::{Read, Write};
use std::path::Path;
use std::time::Duration;

use nvm_rs_shared::config::Config;
use nvm_rs_shared::logger;

/// 请求失败的原因
#[derive(Debug)]
pub enum HttpError {
    NotFound,
    /// 证书或 TLS 校验失败
    InvalidCert(String),
    Timeout(String),
    Status(u16, String),
    Transport(String),
}

impl HttpError {
    fn message(&self) -> String {
        match self {
            HttpError::NotFound => "地址不存在（404）".to_string(),
            HttpError::InvalidCert(m) => format!("证书校验失败：{m}"),
            HttpError::Timeout(m) => format!("连接超时：{m}"),
            HttpError::Status(code, m) => format!("服务器返回 {code}：{m}"),
            HttpError::Transport(m) => m.clone(),
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message())
    }
}

pub struct Http {
    agent: ureq::Agent,
    pub proxy: Option<String>,
}

struct ProgressReader<R: Read, F: Fn(u64, Option<u64>)> {
    inner: R,
    read: u64,
    total: Option<u64>,
    callback: F,
}

impl<R: Read, F: Fn(u64, Option<u64>)> Read for ProgressReader<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        (self.callback)(self.read, self.total);
        Ok(n)
    }
}

fn classify(err: ureq::Error) -> HttpError {
    match err {
        ureq::Error::Status(404, _) => HttpError::NotFound,
        ureq::Error::Status(code, r) => HttpError::Status(code, r.status_text().to_string()),
        ureq::Error::Transport(t) => {
            let text = t.to_string();
            let kind = format!("{:?}", t.kind());
            if kind.contains("InvalidCertificate") || text.contains("certificate") || text.contains("tls") {
                HttpError::InvalidCert(text)
            } else if kind.contains("Dns") {
                HttpError::Transport(format!("域名解析失败：{text}"))
            } else if kind.contains("ConnectionFailed") {
                HttpError::Transport(format!("连接失败：{text}"))
            } else if text.contains("timed out") || text.contains("deadline") {
                HttpError::Timeout(text)
            } else {
                HttpError::Transport(text)
            }
        }
    }
}

impl Http {
    /// 按配置创建客户端。代理优先级：配置项、环境变量、系统代理
    pub fn new(cfg: &Config) -> Result<Http, String> {
        let proxy = resolve_proxy(cfg);
        if cfg.allow_insecure_downloads {
            return Err("当前版本不支持接受无效的 SSL 证书，请关闭 allow_insecure_downloads".to_string());
        }
        let mut builder = ureq::AgentBuilder::new()
            .user_agent(concat!("nvm-rs/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Duration::from_millis(cfg.timeout_reachability_ms.max(500)))
            // 读取超时按空闲时间计算，避免大文件下载被整体时限中断
            .timeout_read(Duration::from_millis(cfg.timeout_download_ms.max(5000)))
            .timeout_write(Duration::from_millis(cfg.timeout_download_ms.max(5000)));
        if let Some(p) = &proxy {
            let parsed = ureq::Proxy::new(p)
                .map_err(|e| format!("代理地址 {p} 无效：{e}"))?;
            builder = builder.proxy(parsed);
        }
        Ok(Http {
            agent: builder.build(),
            proxy,
        })
    }

    fn get(&self, url: &str, timeout: Duration) -> Result<ureq::Response, HttpError> {
        self.agent
            .get(url)
            .timeout(timeout)
            .call()
            .map_err(classify)
    }

    /// 下载时不设整体时限，只依赖读取空闲超时，避免大文件被中途掐断
    fn get_stream(&self, url: &str) -> Result<ureq::Response, HttpError> {
        self.agent.get(url).call().map_err(classify)
    }

    /// 读取文本内容
    pub fn get_text(&self, url: &str, timeout: Duration) -> Result<String, HttpError> {
        let resp = self.get(url, timeout)?;
        resp.into_string().map_err(|e| HttpError::Transport(e.to_string()))
    }

    /// 下载到文件。`on_progress` 收到已下载字节数和总字节数
    pub fn download(
        &self,
        url: &str,
        dest: &Path,
        on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<(), HttpError> {
        // 网络抖动时重试，最多三次
        let mut last_error = HttpError::Transport("下载未开始".to_string());
        for _ in 0..3 {
            match self.download_once(url, dest, on_progress) {
                Ok(()) => return Ok(()),
                Err(e @ (HttpError::NotFound | HttpError::InvalidCert(_) | HttpError::Status(..))) => {
                    return Err(e)
                }
                Err(e) => last_error = e,
            }
        }
        Err(last_error)
    }

    fn download_once(
        &self,
        url: &str,
        dest: &Path,
        on_progress: &(dyn Fn(u64, Option<u64>) + Send + Sync),
    ) -> Result<(), HttpError> {
        let resp = self.get_stream(url)?;
        if resp.status() != 200 {
            return Err(HttpError::Status(resp.status(), resp.status_text().to_string()));
        }
        let total: Option<u64> = resp
            .header("Content-Length")
            .and_then(|v| v.parse().ok());
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = dest.with_extension("part");
        let mut file = std::fs::File::create(&tmp)
            .map_err(|e| HttpError::Transport(format!("无法创建文件 {}：{e}", tmp.display())))?;
        let mut reader = ProgressReader {
            inner: resp.into_reader(),
            read: 0,
            total,
            callback: |read: u64, total: Option<u64>| on_progress(read, total),
        };
        let result = std::io::copy(&mut reader, &mut file)
            .and_then(|_| file.flush())
            .map_err(|e| HttpError::Transport(format!("写入下载文件失败：{e}")));
        drop(file);
        match result {
            Ok(_) => std::fs::rename(&tmp, dest).map_err(|e| HttpError::Transport(e.to_string())),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    /// 探测地址是否可以访问以及响应耗时
    pub fn probe(&self, url: &str, timeout: Duration) -> Result<u128, HttpError> {
        let start = std::time::Instant::now();
        let resp = self.get(url, timeout)?;
        match resp.status() {
            200 | 301 | 302 => Ok(start.elapsed().as_millis()),
            code => Err(HttpError::Status(code, resp.status_text().to_string())),
        }
    }
}

/// 解析应使用的代理地址
pub fn resolve_proxy(cfg: &Config) -> Option<String> {
    let custom = cfg.proxy.trim();
    if !custom.is_empty() {
        return Some(normalize_proxy(custom));
    }
    for name in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY"] {
        if let Ok(v) = std::env::var(name) {
            let v = v.trim();
            if !v.is_empty() && !v.eq_ignore_ascii_case("none") {
                return Some(normalize_proxy(v));
            }
        }
    }
    system_proxy()
}

fn normalize_proxy(value: &str) -> String {
    if value.contains("://") {
        value.to_string()
    } else {
        format!("http://{value}")
    }
}

/// 读取 Windows 系统代理设置中 HTTPS 协议的代理
fn system_proxy() -> Option<String> {
    use windows_sys::Win32::Networking::WinInet::{
        InternetCloseHandle, InternetOpenW, InternetQueryOptionW, INTERNET_OPEN_TYPE_DIRECT,
        INTERNET_OPTION_PROXY, INTERNET_PROXY_INFO,
    };
    const INTERNET_FLAG_NO_CACHE: u32 = 0x0040_0000;
    let empty: Vec<u16> = vec![0];
    unsafe {
        let handle = InternetOpenW(
            empty.as_ptr(),
            INTERNET_OPEN_TYPE_DIRECT,
            std::ptr::null(),
            std::ptr::null(),
            INTERNET_FLAG_NO_CACHE,
        );
        if handle.is_null() {
            return None;
        }
        let mut info = INTERNET_PROXY_INFO {
            dwAccessType: 0,
            lpszProxy: std::ptr::null_mut(),
            lpszProxyBypass: std::ptr::null_mut(),
        };
        let mut len = std::mem::size_of::<INTERNET_PROXY_INFO>() as u32;
        let ok = InternetQueryOptionW(
            handle,
            INTERNET_OPTION_PROXY,
            &mut info as *mut _ as *mut _,
            &mut len,
        );
        let result = if ok != 0 && !info.lpszProxy.is_null() {
            let text = std::ffi::CStr::from_ptr(info.lpszProxy as *const _)
                .to_string_lossy()
                .to_string();
            parse_system_proxy(&text)
        } else {
            None
        };
        InternetCloseHandle(handle);
        result
    }
}

/// 解析类似 `http=a;https=b` 或 `host:port` 的系统代理写法
fn parse_system_proxy(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    for part in text.split(';') {
        if let Some((key, value)) = part.split_once('=') {
            if key.trim().eq_ignore_ascii_case("https") || key.trim().eq_ignore_ascii_case("http") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(normalize_proxy(value));
                }
            }
        }
    }
    if text.contains('=') {
        return None;
    }
    Some(normalize_proxy(text))
}

/// 记录一次 HTTP 失败
pub fn note_failure(paths: &nvm_rs_shared::paths::Paths, url: &str, err: &HttpError) {
    logger::log(paths, "WARN", &format!("请求失败 {url}：{}", err.message()));
}
