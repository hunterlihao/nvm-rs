//! Node 版本的安装、卸载和下载缓存。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use nvm_rs_shared::catalog::Catalog;
use nvm_rs_shared::config::Config;
use nvm_rs_shared::paths::{dir_size, Paths};
use nvm_rs_shared::resolver::{resolve, ResolveCtx};
use nvm_rs_shared::trust;
use nvm_rs_shared::version::canonical;
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::http::{Http, HttpError};
use crate::{Progress, ProgressEvent, TaskResult};

/// 已安装版本的信息
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledInfo {
    pub version: String,
    pub lts: Option<String>,
    pub npm: Option<String>,
    pub date: String,
    pub size_bytes: u64,
    pub active: bool,
    pub path: String,
    pub cached: bool,
}

/// 缓存中的条目
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedItem {
    pub kind: String,
    pub version: Option<String>,
    pub file: String,
    pub size_bytes: u64,
}

/// 安装选项
#[derive(Clone, Debug, Default)]
pub struct InstallOptions {
    /// 已安装时重新安装
    pub force: bool,
    /// 是否使用并写入缓存。None 表示按配置处理
    pub use_cache: Option<bool>,
    /// 从该版本复制全局模块
    pub copy_from: Option<String>,
    /// 安装该版本拥有的全局模块
    pub from: Option<String>,
}

/// 优先使用 7z（体积更小），没有时使用 zip
pub const ARCHIVE_EXTS: [&str; 2] = ["7z", "zip"];

pub fn archive_name(version: &str, ext: &str) -> String {
    format!("node-v{version}-win-x64.{ext}")
}

fn cache_use(cfg: &Config, opts: &InstallOptions) -> (bool, bool) {
    match opts.use_cache {
        Some(true) => (true, true),
        Some(false) => (false, false),
        None => (true, cfg.cache_downloads),
    }
}

/// 在本地目录和缓存目录中查找已下载的安装包
pub fn find_cached_archive(cfg: &Config, paths: &Paths, version: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let local = cfg.local_dir.trim();
    if !local.is_empty() {
        dirs.push(PathBuf::from(nvm_rs_shared::config::expand_env(local)));
    }
    dirs.push(paths.cache_versions());
    for dir in dirs {
        for ext in ARCHIVE_EXTS {
            let candidate = dir.join(archive_name(version, ext));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("无法打开 {}：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1 << 16];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取 {} 失败：{e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(trust::hex(&hasher.finalize()))
}

/// 从 SHASUMS256.txt 的内容中找出某个文件的校验值
pub fn shasum_for(text: &str, file: &str) -> Option<String> {
    text.lines()
        .find(|l| {
            l.split_whitespace()
                .nth(1)
                .is_some_and(|f| f.eq_ignore_ascii_case(file))
        })
        .and_then(|l| l.split_whitespace().next())
        .map(|s| s.to_lowercase())
}

fn fetch_shasums(
    http: &Http,
    cfg: &Config,
    version: &str,
    file: &str,
) -> Result<String, String> {
    let mut errors = Vec::new();
    for mirror in cfg.mirrors() {
        let url = format!("{mirror}/v{version}/SHASUMS256.txt");
        let timeout = Duration::from_millis(cfg.timeout_catalog_ms.max(500));
        match http.get_text(&url, timeout) {
            Ok(text) => match shasum_for(&text, file) {
                Some(hash) => return Ok(hash),
                None => errors.push(format!("{mirror}：校验文件中没有 {file}")),
            },
            Err(e) => errors.push(format!("{mirror}：{e}")),
        }
    }
    Err(format!(
        "无法获取 {file} 的校验文件：{}",
        errors.join("；")
    ))
}

/// 校验安装包。拿不到校验值时，只有来自可信本地目录的安装包才放行
fn verify_archive(archive: &Path, expected: Option<&str>, trusted_local: bool) -> Result<(), String> {
    let file = archive
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let actual = sha256_file(archive)?;
    match expected {
        Some(expected) if expected.eq_ignore_ascii_case(&actual) => Ok(()),
        Some(_) => Err(format!("{file} 的校验值与官方不一致，操作已中止")),
        None if trusted_local => Ok(()),
        None => Err(format!("无法验证 {file} 的完整性，操作已中止")),
    }
}

fn report(
    progress: &dyn Progress,
    task_id: &str,
    kind: &str,
    version: &str,
    phase: &str,
    percent: f32,
    message: &str,
) {
    progress.report(ProgressEvent {
        id: task_id.to_string(),
        kind: kind.to_string(),
        version: version.to_string(),
        phase: phase.to_string(),
        percent,
        message: message.to_string(),
    });
}

pub fn bytes_text(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    }
}

/// 从镜像下载安装包并校验。返回安装包路径
fn download_archive(
    app: &App,
    cfg: &Config,
    http: &Http,
    version: &str,
    keep_in_cache: bool,
    progress: &dyn Progress,
    task_id: &str,
) -> Result<PathBuf, String> {
    let store = if keep_in_cache {
        std::fs::create_dir_all(app.paths.cache_versions())
            .map_err(|e| format!("无法创建缓存目录：{e}"))?;
        app.paths.cache_versions()
    } else {
        app.paths.cache().join("downloads")
    };
    std::fs::create_dir_all(&store).map_err(|e| format!("无法创建目录 {}：{e}", store.display()))?;
    let mut errors = Vec::new();
    for mirror in cfg.mirrors() {
        for ext in ARCHIVE_EXTS {
            let file = archive_name(version, ext);
            let url = format!("{mirror}/v{version}/{file}");
            let dest = store.join(&file);
            let last = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let progress: &dyn Progress = progress;
            let sink = {
                let last = last.clone();
                let task_id = task_id.to_string();
                let version = version.to_string();
                move |read: u64, total: Option<u64>| {
                    // 每下载 512 KB 上报一次，避免事件过于频繁
                    let prev = last.load(std::sync::atomic::Ordering::Relaxed);
                    if read.saturating_sub(prev) < 512 * 1024 && percent_of(read, total) < 100.0 {
                        return;
                    }
                    last.store(read, std::sync::atomic::Ordering::Relaxed);
                    progress.report(ProgressEvent {
                        id: task_id.clone(),
                        kind: "install".to_string(),
                        version: version.clone(),
                        phase: "下载".to_string(),
                        percent: percent_of(read, total),
                        message: format!(
                            "{} / {}",
                            bytes_text(read),
                            total.map(bytes_text).unwrap_or_else(|| "未知大小".to_string())
                        ),
                    });
                }
            };
            match http.download(&url, &dest, &sink) {
                Ok(()) => match fetch_shasums(http, cfg, version, &file) {
                    Ok(hash) => {
                        if let Err(e) = verify_archive(&dest, Some(&hash), false) {
                            let _ = std::fs::remove_file(&dest);
                            errors.push(format!("{mirror}：{e}"));
                            continue;
                        }
                        return Ok(dest);
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&dest);
                        errors.push(e);
                    }
                },
                Err(HttpError::NotFound) => {}
                Err(e) => errors.push(format!("{mirror}：{e}")),
            }
        }
    }
    Err(if errors.is_empty() {
        "所有镜像上都没有这个版本的安装包".to_string()
    } else {
        format!("下载失败：{}", errors.join("；"))
    })
}

fn percent_of(read: u64, total: Option<u64>) -> f32 {
    total
        .filter(|t| *t > 0)
        .map(|t| (read as f32 / t as f32 * 100.0).min(100.0))
        .unwrap_or(0.0)
}

/// 安装一个版本，成功时返回提示信息
fn install_one(
    app: &App,
    cfg: &Config,
    http: Option<&Http>,
    version: &str,
    opts: &InstallOptions,
    progress: &dyn Progress,
    task_id: &str,
) -> Result<String, String> {
    let (use_cache, write_cache) = cache_use(cfg, opts);
    let dir = app.version_dir(cfg, version);
    if dir.exists() {
        if !opts.force {
            return Err(format!("Node.js {version} 已经安装，使用 --force 可以重新安装"));
        }
        if cfg.active_version == version {
            return Err("不能重新安装正在使用的版本，请先切换到其他版本".to_string());
        }
    }

    // 一、取得安装包：优先使用本地已有的，否则联网下载
    let cached = if use_cache {
        find_cached_archive(cfg, &app.paths, version)
    } else {
        None
    };
    let archive = match (cached, http) {
        (Some(path), _) => {
            let file = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            // 下载缓存中的安装包仍需联网校验；本地目录中的视为可信来源
            let trusted_local = !path.starts_with(app.paths.cache_versions());
            let local = path
                .parent()
                .map(|p| p.join(format!("SHASUMS256-v{version}-win-x64.txt")))
                .and_then(|s| std::fs::read_to_string(s).ok())
                .and_then(|t| shasum_for(&t, &file));
            let expected = local.or_else(|| http.and_then(|h| fetch_shasums(h, cfg, version, &file).ok()));
            verify_archive(&path, expected.as_deref(), trusted_local)?;
            path
        }
        (None, Some(http)) => {
            if cfg.local_install_only {
                return Err("已设置为仅从本地安装，但本地没有这个版本的安装包".to_string());
            }
            download_archive(app, cfg, http, version, write_cache, progress, task_id)?
        }
        (None, None) => {
            return Err("无法联网下载，本地也没有这个版本的安装包".to_string());
        }
    };

    // 二、解压到临时目录，校验通过后再替换正式目录
    let root = cfg.install_root(&app.paths);
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("无法创建安装目录 {}：{e}", root.display()))?;
    let staging = root.join(format!("v{version}.staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let prepared = (|| -> Result<(), String> {
        report(progress, task_id, "install", version, "解压", 0.0, "正在解压安装包");
        let extracted = crate::archive::extract(&archive, &staging)?;
        let mut store = trust::load_store(&app.paths);
        trust::check_node(cfg, &extracted.join("node.exe"), version, &mut store)?;
        let _ = trust::save_store(&app.paths, &store);
        if dir.exists() {
            remove_version_dir(&dir, &root)?;
        }
        std::fs::rename(&extracted, &dir)
            .map_err(|e| format!("无法移动到安装目录 {}：{e}", dir.display()))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    if archive.starts_with(app.paths.cache().join("downloads")) {
        let _ = std::fs::remove_file(&archive);
    }
    prepared?;

    // 三、全局模块
    let mut notes = Vec::new();
    if let Some(source) = opts.copy_from.as_deref() {
        match crate::pm::copy_modules(app, cfg, source, version) {
            Ok(n) => notes.push(format!("，已从 {source} 复制 {n} 个全局模块")),
            Err(e) => notes.push(format!("，复制全局模块失败：{e}")),
        }
    }
    if let Some(source) = opts.from.as_deref() {
        match crate::pm::install_modules_from(app, cfg, source, version, progress, task_id) {
            Ok(n) => notes.push(format!("，已按 {source} 的列表安装 {n} 个全局模块")),
            Err(e) => notes.push(format!("，安装全局模块失败：{e}")),
        }
    }
    let modules = nvm_rs_shared::config::normalize_list(&cfg.auto_installed_modules);
    if !modules.is_empty() {
        match crate::pm::install_modules(app, cfg, version, &modules, progress, task_id) {
            Ok(n) => notes.push(format!("，已安装 {n} 个默认全局模块")),
            Err(e) => notes.push(format!("，安装默认全局模块失败：{e}")),
        }
    }

    // 四、登记到系统
    crate::apps::register_version(app, cfg, version);
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        &format!("已安装 Node.js {version}"),
    );
    crate::notify::show("NVM-RS", &format!("已安装 Node.js {version}"));
    Ok(format!("已安装 Node.js {version}{}", notes.join("")))
}

/// 安装一个或多个版本
pub fn install_many(
    app: &App,
    cfg: &Config,
    versions: &[String],
    opts: &InstallOptions,
    progress: &dyn Progress,
) -> Vec<TaskResult> {
    let http = app.http(cfg).ok();
    let catalog = load_catalog_for(app, cfg, http.is_some(), versions);
    let mut results = Vec::new();
    for (index, spec) in versions.iter().enumerate() {
        let task_id = format!("install-{index}");
        let ctx = ResolveCtx {
            catalog: catalog.as_ref(),
            aliases: &cfg.aliases,
            active_version: Some(cfg.active_version.as_str()),
        };
        let version = match resolve(spec, &ctx) {
            Ok(v) => v,
            Err(e) => {
                results.push(TaskResult::fail(spec, e));
                continue;
            }
        };
        if catalog
            .as_ref()
            .is_some_and(|c| !c.has_win_x64(&version))
        {
            results.push(TaskResult::fail(
                &version,
                "这个版本没有提供 x64 安装包",
            ));
            continue;
        }
        match install_one(app, cfg, http.as_ref(), &version, opts, progress, &task_id) {
            Ok(message) => results.push(TaskResult::ok(&version, message)),
            Err(e) => results.push(TaskResult::fail(&version, e)),
        }
    }
    results
}

/// 解析版本写法需要版本目录；缓存仍然新鲜时直接使用缓存
fn load_catalog_for(
    app: &App,
    cfg: &Config,
    online: bool,
    versions: &[String],
) -> Option<Catalog> {
    // 精确版本号不需要版本目录
    if versions
        .iter()
        .all(|v| nvm_rs_shared::version::is_exact(v.trim_start_matches('v')))
    {
        return None;
    }
    app.catalog(cfg, online).ok()
}

/// 已安装的版本列表
pub fn list_installed(
    app: &App,
    cfg: &Config,
    catalog: Option<&Catalog>,
) -> Vec<InstalledInfo> {
    app.installed_versions(cfg)
        .into_iter()
        .map(|version| {
            let dir = app.version_dir(cfg, &version);
            let release = catalog.and_then(|c| c.get(&version));
            InstalledInfo {
                lts: release.and_then(|r| r.lts.clone()),
                npm: release
                    .and_then(|r| r.npm.clone())
                    .or_else(|| read_npm_version(&dir)),
                date: release.map(|r| r.date.clone()).unwrap_or_default(),
                size_bytes: dir_size(&dir),
                active: cfg.active_version == version,
                cached: find_cached_archive(cfg, &app.paths, &version).is_some(),
                path: dir.to_string_lossy().to_string(),
                version,
            }
        })
        .collect()
}

/// 从版本的 npm 包中读取 npm 版本号
fn read_npm_version(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("node_modules").join("npm").join("package.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("version")?.as_str().map(|s| s.to_string())
}

/// 仅删除安装根目录下以 v 开头的普通目录，避免误删其他内容
fn remove_version_dir(dir: &Path, root: &Path) -> Result<(), String> {
    let is_version_dir = dir.starts_with(root)
        && dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('v'))
        && !nvm_rs_shared::link::is_link(dir);
    if !is_version_dir {
        return Err(format!("{} 不是版本目录，拒绝删除", dir.display()));
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("删除 {} 失败：{e}", dir.display()))
}

/// 卸载一个或多个版本
pub fn uninstall_many(
    app: &App,
    cfg: &Config,
    versions: &[String],
    purge: bool,
    progress: &dyn Progress,
) -> Vec<TaskResult> {
    let installed = app.installed_versions(cfg);
    let cached = crate::catalog::read_cache(&app.paths);
    let mut results = Vec::new();
    for (index, spec) in versions.iter().enumerate() {
        let task_id = format!("uninstall-{index}");
        let ctx = ResolveCtx {
            catalog: cached.as_ref(),
            aliases: &cfg.aliases,
            active_version: Some(cfg.active_version.as_str()),
        };
        let version = match nvm_rs_shared::resolver::resolve_local(spec, &installed, &ctx) {
            Ok(v) => canonical(&v),
            Err(e) => {
                results.push(TaskResult::fail(spec, e));
                continue;
            }
        };
        let dir = app.version_dir(cfg, &version);
        if !dir.exists() {
            results.push(TaskResult::fail(&version, "这个版本尚未安装"));
            continue;
        }
        if cfg.active_version == version {
            results.push(TaskResult::fail(
                &version,
                "不能卸载正在使用的版本，请先用 use 切换到其他版本",
            ));
            continue;
        }
        report(progress, &task_id, "uninstall", &version, "删除", 10.0, "正在删除文件");
        let removed = remove_version_dir(&dir, &cfg.install_root(&app.paths));
        if let Err(e) = removed {
            results.push(TaskResult::fail(&version, e));
            continue;
        }
        forget_version(app, &dir);
        crate::apps::unregister_version(&version);
        let mut note = String::new();
        if purge {
            for ext in ARCHIVE_EXTS {
                let _ = std::fs::remove_file(
                    app.paths
                        .cache_versions()
                        .join(archive_name(&version, ext)),
                );
            }
            note.push_str("，并已清除对应的下载缓存");
        }
        crate::eventlog::log(
            &app.paths,
            crate::eventlog::Level::Info,
            crate::eventlog::EVENT_ID,
            &format!("已移除 Node.js {version}"),
        );
        results.push(TaskResult::ok(&version, format!("已移除 Node.js {version}{note}")));
    }
    if cfg.mode == nvm_rs_shared::config::Mode::Shim {
        let _ = crate::reshim::run(app, cfg, progress);
    }
    results
}

/// 清除与某个版本相关的信任记录
fn forget_version(app: &App, dir: &Path) {
    let mut store = trust::load_store(&app.paths);
    let prefix = dir.to_string_lossy().to_lowercase();
    store.nodes.retain(|k, _| !k.starts_with(&prefix));
    store.scripts.retain(|k, _| !k.starts_with(&prefix));
    let _ = trust::save_store(&app.paths, &store);
}

/// 缓存中的全部条目
pub fn cache_list(app: &App, _cfg: &Config) -> Vec<CachedItem> {
    let mut items = Vec::new();
    if let Ok(entries) = std::fs::read_dir(app.paths.cache_versions()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(meta) = entry.metadata() else { continue };
            let version = name
                .strip_prefix("node-v")
                .and_then(|rest| rest.split_once("-win-x64."))
                .map(|(v, _)| v.to_string());
            items.push(CachedItem {
                kind: if version.is_some() { "version" } else { "file" }.to_string(),
                version,
                file: name,
                size_bytes: meta.len(),
            });
        }
    }
    if let Ok(meta) = std::fs::metadata(app.paths.catalog_cache()) {
        items.push(CachedItem {
            kind: "metadata".to_string(),
            version: None,
            file: "index.json".to_string(),
            size_bytes: meta.len(),
        });
    }
    items.sort_by(|a, b| b.version.cmp(&a.version));
    items
}

/// 预先下载安装包到缓存
pub fn cache_add(
    app: &App,
    cfg: &Config,
    versions: &[String],
    progress: &dyn Progress,
) -> Vec<TaskResult> {
    let http = match app.http(cfg) {
        Ok(h) => h,
        Err(e) => return vec![TaskResult::fail("", e)],
    };
    let catalog = load_catalog_for(app, cfg, true, versions);
    let mut results = Vec::new();
    for (index, spec) in versions.iter().enumerate() {
        let task_id = format!("cache-{index}");
        let ctx = ResolveCtx {
            catalog: catalog.as_ref(),
            aliases: &cfg.aliases,
            active_version: Some(cfg.active_version.as_str()),
        };
        let version = match resolve(spec, &ctx) {
            Ok(v) => v,
            Err(e) => {
                results.push(TaskResult::fail(spec, e));
                continue;
            }
        };
        if let Some(existing) = find_cached_archive(cfg, &app.paths, &version) {
            results.push(TaskResult::ok(
                &version,
                format!("{} 已存在于缓存中", existing.display()),
            ));
            continue;
        }
        match download_archive(app, cfg, &http, &version, true, progress, &task_id) {
            Ok(path) => results.push(TaskResult::ok(
                &version,
                format!("已缓存 {}", path.file_name().unwrap_or_default().to_string_lossy()),
            )),
            Err(e) => results.push(TaskResult::fail(&version, e)),
        }
    }
    results
}

/// 删除缓存。`target` 为 `all`、`metadata` 或版本号
pub fn cache_remove(app: &App, cfg: &Config, target: &str) -> Result<String, String> {
    if !cfg.allow_download_cache_removal {
        return Err("当前配置禁止删除下载缓存".to_string());
    }
    let removed = |n: usize| Ok(format!("已删除 {n} 个缓存文件"));
    if target == "all" {
        let n = cache_list(app, cfg).len();
        let _ = std::fs::remove_dir_all(app.paths.cache_versions());
        let _ = std::fs::remove_file(app.paths.catalog_cache());
        return removed(n);
    }
    if target == "metadata" {
        std::fs::remove_file(app.paths.catalog_cache())
            .map_err(|_| "没有缓存的版本目录".to_string())?;
        return Ok("已删除缓存的版本目录".to_string());
    }
    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(app.paths.cache_versions()) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == format!("node-v{target}-win-x64.7z")
                || name == format!("node-v{target}-win-x64.zip")
            {
                std::fs::remove_file(entry.path()).map_err(|e| format!("删除失败：{e}"))?;
                count += 1;
            }
        }
    }
    if count == 0 {
        return Err(format!("缓存中没有 {target} 的安装包"));
    }
    removed(count)
}

/// 清理安装过程中遗留的临时目录
pub fn cleanup_staging(app: &App, cfg: &Config) {
    let root = cfg.install_root(&app.paths);
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.contains(".staging-") {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let _ = std::fs::remove_dir_all(app.paths.cache().join("downloads"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shasums() {
        let text = "abc123  node-v24.20.0-win-x64.7z\ndef456  node-v24.20.0-win-x64.zip\n";
        assert_eq!(
            shasum_for(text, "node-v24.20.0-win-x64.zip").as_deref(),
            Some("def456")
        );
        assert_eq!(shasum_for(text, "node-v24.20.0-win-x64.exe"), None);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(bytes_text(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(bytes_text(512 * 1024), "512 KB");
    }

    #[test]
    fn names_archives() {
        assert_eq!(
            archive_name("24.20.0", "7z"),
            "node-v24.20.0-win-x64.7z"
        );
    }
}
