//! 把 Node 版本写入项目文件（pin）。

use std::path::Path;

use nvm_rs_shared::config::Config;
use nvm_rs_shared::resolver::{resolve, ResolveCtx};
use nvm_rs_shared::version::canonical;

use crate::app::App;
use crate::install::InstallOptions;
use crate::Progress;

/// 把版本写入项目文件。`version` 为 None 时使用当前默认版本
pub fn pin(
    app: &App,
    cfg: &Config,
    dir: &Path,
    version: Option<&str>,
    file: &str,
    install: bool,
    progress: &dyn Progress,
) -> Result<String, String> {
    let file = if file.trim().is_empty() {
        cfg.default_detect_file.clone()
    } else {
        file.trim().to_string()
    };
    if !cfg
        .auto_detect
        .iter()
        .any(|f| f.trim().eq_ignore_ascii_case(&file))
    {
        return Err(format!(
            "{file} 不在 auto_detect 列表中，可用的文件：{}",
            cfg.auto_detect.join(", ")
        ));
    }
    let installed = app.installed_versions(cfg);
    let version = match version.map(str::trim).filter(|v| !v.is_empty()) {
        None => cfg.active_version.clone(),
        Some(spec) => {
            let cached = crate::catalog::read_cache(&app.paths);
            let local = ResolveCtx {
                catalog: cached.as_ref(),
                aliases: &cfg.aliases,
                active_version: Some(cfg.active_version.as_str()),
            };
            match nvm_rs_shared::resolver::resolve_local(spec, &installed, &local) {
                Ok(v) => v,
                Err(_) => {
                    let catalog = app.catalog(cfg, true)?;
                    let ctx = ResolveCtx {
                        catalog: Some(&catalog),
                        aliases: &cfg.aliases,
                        active_version: Some(cfg.active_version.as_str()),
                    };
                    resolve(spec, &ctx)?
                }
            }
        }
    };
    if version.is_empty() {
        return Err("尚未设置默认版本，请先执行 use 或指定版本号".to_string());
    }
    if install && !installed.iter().any(|i| i.eq_ignore_ascii_case(&version)) {
        let results = crate::install::install_many(
            app,
            cfg,
            &[version.clone()],
            &InstallOptions::default(),
            progress,
        );
        if let Some(failure) = results.iter().find(|r| !r.ok) {
            return Err(failure.message.clone());
        }
    }
    let version = canonical(&version);
    let target = dir.join(&file);
    let done = |note: &str| {
        Ok(format!(
            "已把 {} 的 Node.js 版本固定为 {version}{note}",
            target.display()
        ))
    };
    if file.eq_ignore_ascii_case("package.json") {
        if !target.is_file() {
            return Err(format!("当前目录中没有 {}", target.display()));
        }
        let text = std::fs::read_to_string(&target)
            .map_err(|e| format!("无法读取 {}：{e}", target.display()))?;
        let mut value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} 不是有效的 JSON：{e}", target.display()))?;
        let root = value
            .as_object_mut()
            .ok_or_else(|| format!("{} 的内容不是对象", target.display()))?;
        let engines = root
            .entry("engines")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(engines) = engines.as_object_mut() {
            engines.insert("node".to_string(), serde_json::json!(version));
            if let Some(npm) = npm_version(app, cfg, &version) {
                engines.insert("npm".to_string(), serde_json::json!(npm));
            }
        }
        let out = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
        std::fs::write(&target, out + "\n")
            .map_err(|e| format!("无法写入 {}：{e}", target.display()))?;
        return done("，并更新了 engines 字段");
    }
    std::fs::write(&target, format!("{version}\n"))
        .map_err(|e| format!("无法写入 {}：{e}", target.display()))?;
    done("")
}

/// 版本对应的 npm 版本：优先取版本目录中实际安装的 npm
fn npm_version(app: &App, cfg: &Config, version: &str) -> Option<String> {
    let manifest = app
        .version_dir(cfg, version)
        .join("node_modules")
        .join("npm")
        .join("package.json");
    let text = std::fs::read_to_string(manifest).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value.get("version")?.as_str().map(|s| s.to_string())
}

/// 在目录中检测项目要求的版本
pub fn detect(app: &App, cfg: &Config, dir: &Path) -> Option<nvm_rs_shared::detect::Detection> {
    let _ = app;
    nvm_rs_shared::detect::detect_in_dir(dir, cfg)
}
