//! 包装程序共用的逻辑：解析参数、选择 Node 版本、安全开关。
//!
//! 包装程序每次执行命令时都会运行，因此这里只依赖轻量的本地文件。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::paths::Paths;
use crate::resolver::{self, ResolveCtx};
use crate::version::{self, NodeVersion};
use crate::{catalog, constraint, detect};

/// 包装程序自己的参数，处理后不会传给真正的命令
pub struct ShimArgs {
    pub rest: Vec<OsString>,
    /// `--nvm-use` 指定的版本
    pub override_spec: Option<String>,
    /// 是否输出解析过程
    pub which: bool,
    /// 第一个参数是否为 `--nvm-shim-version`
    pub print_version: bool,
}

/// 从命令行参数中取出包装程序专用的选项
pub fn parse_args(args: Vec<OsString>) -> ShimArgs {
    let mut out = ShimArgs {
        rest: Vec::new(),
        override_spec: None,
        which: false,
        print_version: false,
    };
    let mut override_spec: Option<String> = None;
    for (index, arg) in args.iter().enumerate() {
        let Some(text) = arg.to_str() else {
            out.rest.push(arg.clone());
            continue;
        };
        if index == 0 && text == "--nvm-shim-version" {
            out.print_version = true;
            continue;
        }
        if text == "--nvm-which" {
            out.which = true;
            continue;
        }
        if text == "--nvm-use" {
            // 版本号在下一个参数中，由下面的循环处理
            override_spec = Some(String::new());
            continue;
        }
        if let Some(spec) = text.strip_prefix("--nvm-use=") {
            out.override_spec = Some(spec.to_string());
            continue;
        }
        if let Some(spec) = override_spec.as_mut() {
            if spec.is_empty() && !text.starts_with("--nvm-") {
                *spec = text.to_string();
                out.override_spec = Some(text.to_string());
                continue;
            }
        }
        out.rest.push(arg.clone());
    }
    out
}

/// 版本选择的结果
pub struct Resolution {
    pub version: String,
    pub node_dir: PathBuf,
    /// 选择的来源：override、项目文件名或 system_default
    pub source: String,
    /// 来源中的原始写法
    pub requested: String,
    /// 解析别名后的写法
    pub effective: String,
    /// 版本尚未安装时给出安装提示
    pub install_hint: Option<String>,
}

/// 扫描安装根目录，返回已安装的版本
pub fn installed_versions(cfg: &Config, paths: &Paths) -> Vec<String> {
    let mut versions: Vec<NodeVersion> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(cfg.install_root(paths)) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(ver) = name.strip_prefix('v') else {
                continue;
            };
            if entry.path().join("node.exe").exists() {
                if let Some(v) = NodeVersion::parse(ver) {
                    versions.push(v);
                }
            }
        }
    }
    versions.sort();
    versions.reverse();
    versions.iter().map(|v| v.to_string()).collect()
}

fn cached_catalog(paths: &Paths) -> Option<catalog::Catalog> {
    std::fs::read(paths.catalog_cache())
        .ok()
        .and_then(|b| catalog::Catalog::parse_index_json(&b).ok())
}

fn resolve_spec(spec: &str, cfg: &Config, installed: &[String], catalog: Option<&catalog::Catalog>) -> Result<String, String> {
    let ctx = ResolveCtx {
        catalog,
        aliases: &cfg.aliases,
        active_version: Some(cfg.active_version.as_str()),
    };
    resolver::resolve_local(spec, installed, &ctx)
}

/// 根据配置、项目文件和一次性参数选择要运行的 Node 版本
pub fn resolve_version(cfg: &Config, paths: &Paths, override_spec: Option<&str>) -> Result<Resolution, String> {
    let installed = installed_versions(cfg, paths);
    let catalog = cached_catalog(paths);

    let mut source = "system_default".to_string();
    let mut requested = cfg.active_version.clone();
    let mut effective = requested.clone();
    let mut version = requested.clone();

    if let Some(spec) = override_spec {
        source = "override".to_string();
        requested = spec.to_string();
        effective = resolve_spec(spec, cfg, &installed, catalog.as_ref())?;
        version = effective.clone();
    } else if cfg.auto_use {
        if let Some(found) = detect::detect_in_dir(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")), cfg) {
            source = found.source.clone();
            requested = found.requested.clone();
            let is_range = constraint::parse_constraint(&found.requested).is_some()
                && !constraint::is_exact_constraint(&found.requested);
            if is_range || version::is_numeric_spec(&found.requested) {
                version = resolver::pick_for_constraint(
                    &found.requested,
                    &installed,
                    Some(cfg.active_version.as_str()),
                    catalog.as_ref(),
                )
                .unwrap_or_default();
                effective = version.clone();
            } else {
                effective = resolve_spec(&found.requested, cfg, &installed, catalog.as_ref())?;
                version = effective.clone();
            }
        }
    }

    if version.is_empty() {
        return Err("尚未设置默认版本，请先执行 nvm-rs install 和 nvm-rs use".to_string());
    }
    let version = version::canonical(&version);
    let node_dir = cfg.install_root(paths).join(format!("v{}", version::core_of(&version)));
    let installed_ok = installed.iter().any(|v| v.eq_ignore_ascii_case(&version));
    let mut install_hint = None;
    if !installed_ok || !node_dir.join("node.exe").exists() {
        install_hint = Some(format!("尚未安装 Node.js {version}，请执行 nvm-rs install {version}"));
    }
    Ok(Resolution {
        version,
        node_dir,
        source,
        requested,
        effective,
        install_hint,
    })
}

/// 为 node 命令添加安全相关的启动参数
pub fn security_args(cfg: &Config, version: &str) -> Vec<String> {
    let mut args = Vec::new();
    if cfg.enforce_permission_model {
        let flag = if let Some(v) = NodeVersion::parse(version) {
            if v.major >= 24 || (v.major == 22 && v.minor >= 13) {
                "--permission"
            } else {
                "--experimental-permission"
            }
        } else {
            "--experimental-permission"
        };
        args.push(flag.to_string());
        for grant in crate::config::normalize_list(&cfg.default_permission_grants) {
            args.push(grant);
        }
    }
    if cfg.freeze_v8_global_objects {
        args.push("--frozen-intrinsics".to_string());
    }
    if cfg.disable_eval_and_string_execution {
        args.push("--disallow-code-generation-from-strings".to_string());
    }
    args
}

/// 传给包管理器的生命周期脚本使用的 Node 选项
pub fn security_node_options(cfg: &Config, version: &str) -> String {
    security_args(cfg, version).join(" ")
}

/// 把命令行写法解析为参数列表
pub fn split_command_line(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    parts.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

/// 检查随版本安装的包管理器是否支持该 Node 版本，返回第一条不匹配的说明
pub fn check_mismatch(dir: &Path) -> Option<String> {
    let node_version = crate::trust::file_version(&dir.join("node.exe"))?;
    for manager in ["npm", "pnpm", "yarn", "vlt"] {
        let manifest = dir.join("node_modules").join(manager).join("package.json");
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let Some(node) = value
            .get("engines")
            .and_then(|e| e.get("node"))
            .and_then(|n| n.as_str())
        else {
            continue;
        };
        let Some(req) = constraint::parse_constraint(node) else {
            continue;
        };
        if !constraint::satisfies(&node_version, &req) {
            let manager_version = value.get("version").and_then(|v| v.as_str()).unwrap_or("?");
            return Some(format!(
                "{manager} {manager_version} 要求 Node {node}，当前版本为 {node_version}"
            ));
        }
    }
    None
}

/// 从 npm 生成的 .cmd 启动器中找出要执行的脚本路径
pub fn script_from_cmd(text: &str) -> Option<String> {
    let line = text
        .lines()
        .rev()
        .find(|l| l.contains("%*") && l.contains("node_modules"))?;
    let start = line.rfind("node_modules")?;
    let mut end = line[start..].find('"')? + start;
    if end <= start {
        end = line[start..].find(" %*")? + start;
    }
    Some(line[start..end].trim().to_string())
}

// ---------- 两个包装程序共用的运行步骤 ----------

/// 向控制台输出错误并退出
pub fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1)
}

/// 检查包装程序自身是否与原始文件一致，防止被替换
pub fn self_check(canonical: &Path) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let self_bytes = std::fs::read(&exe).unwrap_or_default();
    match std::fs::read(canonical) {
        Ok(original) if original == self_bytes => {}
        _ => fail("包装程序完整性检查失败，请执行 nvm-rs reshim 重建"),
    }
}

/// 校验 node.exe 的发布者，并确认版本目录不是链接
pub fn verify_node(cfg: &Config, paths: &Paths, resolution: &Resolution) -> Result<(), String> {
    let node_exe = resolution.node_dir.join("node.exe");
    let mut store = crate::trust::load_store(paths);
    crate::trust::check_node(cfg, &node_exe, &resolution.version, &mut store)?;
    let _ = crate::trust::save_store(paths, &store);
    if crate::link::is_link(&resolution.node_dir) {
        return Err("NVMRS4305：Node 版本目录不能是链接或重解析点".to_string());
    }
    Ok(())
}

/// 版本未安装时按配置自动安装，返回安装后的版本选择结果
pub fn auto_install(cfg: &Config, paths: &Paths, resolution: &Resolution) -> Result<Resolution, String> {
    let hint = resolution.install_hint.clone().unwrap_or_default();
    if !cfg.auto_install {
        return Err(hint);
    }
    let version = resolution.version.clone();
    if cfg.auto_install_prompt && !confirm(&format!("项目需要 Node.js {version}，是否现在安装？(Y/N)")) {
        return Err(hint);
    }
    let status = std::process::Command::new(paths.cli_exe())
        .args(["install", &version])
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => return Err(format!("自动安装 Node.js {version} 失败，请手动执行 nvm-rs install {version}")),
    }
    let mut fresh = resolve_version(cfg, paths, None)?;
    fresh.source = resolution.source.clone();
    fresh.requested = resolution.requested.clone();
    fresh.effective = resolution.effective.clone();
    if fresh.install_hint.is_some() {
        return Err(hint);
    }
    Ok(fresh)
}

/// 在控制台询问用户，非交互环境返回 false
pub fn confirm(question: &str) -> bool {
    eprintln!("{question}");
    let mut answer = String::new();
    match std::io::stdin().read_line(&mut answer) {
        Ok(n) if n > 0 => answer.trim().eq_ignore_ascii_case("y"),
        _ => false,
    }
}

/// 输出版本解析过程
pub fn print_which(resolution: &Resolution) {
    eprintln!(
        "NVM-RS 版本解析：来源={} 请求={} 实际={} 解析={} node={}",
        resolution.source,
        resolution.requested,
        resolution.effective,
        resolution.version,
        resolution.node_dir.join("node.exe").display()
    );
}

/// 把这次调用记录到事件日志
pub fn log_execution(message: &str) {
    use windows_sys::Win32::System::EventLog::{
        DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_INFORMATION_TYPE,
    };
    let source: Vec<u16> = "nvm-rs".encode_utf16().chain(std::iter::once(0)).collect();
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let strings = [text.as_ptr()];
    unsafe {
        let handle = RegisterEventSourceW(std::ptr::null(), source.as_ptr());
        if handle.is_null() {
            return;
        }
        ReportEventW(
            handle,
            EVENTLOG_INFORMATION_TYPE,
            0,
            120,
            std::ptr::null_mut(),
            1,
            0,
            strings.as_ptr(),
            std::ptr::null_mut(),
        );
        DeregisterEventSource(handle as *const _ as *mut _);
    }
}

/// 包装程序的通用准备步骤：读取配置、解析版本、按需安装、校验。
/// 返回配置、路径和版本选择结果
pub fn prepare(override_spec: Option<&str>) -> (Config, Paths, Resolution) {
    let paths = Paths::for_shim();
    let cfg = Config::load(&paths);
    if !cfg.enabled {
        fail("NVM-RS 已暂停管理 Node.js，请执行 nvm-rs on 重新启用");
    }
    let mut resolution = match resolve_version(&cfg, &paths, override_spec) {
        Ok(r) => r,
        Err(e) => fail(&e),
    };
    if resolution.install_hint.is_some() {
        match auto_install(&cfg, &paths, &resolution) {
            Ok(fresh) => resolution = fresh,
            Err(e) => fail(&e),
        }
    }
    if let Err(e) = verify_node(&cfg, &paths, &resolution) {
        fail(&e);
    }
    (cfg, paths, resolution)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn extracts_shim_flags() {
        let parsed = parse_args(os(&["--version", "--nvm-which"]));
        assert!(parsed.which);
        assert_eq!(parsed.rest, os(&["--version"]));

        let parsed = parse_args(os(&["--nvm-use", "22", "script.js"]));
        assert_eq!(parsed.override_spec.as_deref(), Some("22"));
        assert_eq!(parsed.rest, os(&["script.js"]));

        let parsed = parse_args(os(&["--nvm-use=22.1.0", "x"]));
        assert_eq!(parsed.override_spec.as_deref(), Some("22.1.0"));
        assert_eq!(parsed.rest, os(&["x"]));

        let parsed = parse_args(os(&["--nvm-shim-version"]));
        assert!(parsed.print_version);
    }

    #[test]
    fn splits_lines() {
        assert_eq!(split_command_line("a \"b c\" d"), vec!["a", "b c", "d"]);
    }
}
