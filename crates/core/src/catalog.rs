//! 版本目录的获取与缓存。

use std::time::{Duration, SystemTime};

use nvm_rs_shared::catalog::Catalog;
use nvm_rs_shared::config::Config;
use nvm_rs_shared::paths::Paths;

use crate::app::App;
use crate::http::Http;

/// 缓存超过这个时长视为过期
pub const MAX_AGE: Duration = Duration::from_secs(24 * 3600);

pub fn read_cache(paths: &Paths) -> Option<Catalog> {
    let bytes = std::fs::read(paths.catalog_cache()).ok()?;
    Catalog::parse_index_json(&bytes).ok()
}

pub fn cache_age(paths: &Paths) -> Option<Duration> {
    let meta = std::fs::metadata(paths.catalog_cache()).ok()?;
    let modified = meta.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

pub fn save_cache(paths: &Paths, text: &str) {
    if std::fs::create_dir_all(paths.cache()).is_err() {
        return;
    }
    if let Ok(parsed) = Catalog::parse_index_json(text.as_bytes()) {
        if let Ok(json) = serde_json::to_string(&parsed.releases) {
            let _ = std::fs::write(paths.catalog_cache(), json);
            return;
        }
    }
    let _ = std::fs::write(paths.catalog_cache(), text);
}

/// 依次尝试每个镜像，成功后写入缓存
pub fn fetch(app: &App, cfg: &Config, http: &Http) -> Result<Catalog, String> {
    let mut errors = Vec::new();
    for mirror in cfg.mirrors() {
        let url = format!("{mirror}/index.json");
        let timeout = Duration::from_millis(cfg.timeout_catalog_mirror_ms.max(200));
        match http.get_text(&url, timeout) {
            Ok(text) => match Catalog::parse_index_json(text.as_bytes()) {
                Ok(catalog) => {
                    save_cache(&app.paths, &text);
                    app.log("INFO", &format!("已从 {mirror} 获取版本目录"));
                    return Ok(catalog);
                }
                Err(e) => errors.push(format!("{mirror}：{e}")),
            },
            Err(e) => errors.push(format!("{mirror}：{e}")),
        }
    }
    Err(format!(
        "无法获取版本列表：{}",
        errors.join("；")
    ))
}

/// 获取版本目录。`online` 为 true 时先联网，失败后退回缓存
pub fn load(app: &App, cfg: &Config, online: bool) -> Result<Catalog, String> {
    if online && !cfg.local_install_only {
        let offline_notice = |e: String| {
            app.log("WARN", &e);
        };
        if let Ok(http) = app.http(cfg) {
            match fetch(app, cfg, &http) {
                Ok(c) => return Ok(c),
                Err(e) => offline_notice(e),
            }
        }
    }
    match read_cache(&app.paths) {
        Some(c) if !c.releases.is_empty() => Ok(c),
        _ => Err("无法联网获取版本列表，本地也没有缓存的版本目录".to_string()),
    }
}
