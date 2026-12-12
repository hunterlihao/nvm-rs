//! 检测机器上已有的 Node 安装和其他版本管理工具。

use std::path::PathBuf;

use nvm_rs_shared::config::{expand_env, Config};
use nvm_rs_shared::registry::{read_path, RegistryStore, Scope};
use nvm_rs_shared::{link, trust};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

use crate::app::App;
use crate::Progress;

/// 首次运行时需要展示的信息
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirstRunInfo {
    pub wizard_done: bool,
    pub path_registered: bool,
    pub official_node: Option<String>,
    pub conflicts: Vec<String>,
}

/// 读取官方安装包登记的 Node 版本和安装目录
pub fn official_node() -> Option<(String, String)> {
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        for path in [
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Node.js",
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Node.js",
        ] {
            if let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ) {
                let version: String = key.get_value("DisplayVersion").unwrap_or_default();
                let location: String = key.get_value("InstallLocation").unwrap_or_default();
                if !version.is_empty() {
                    return Some((version, location));
                }
            }
        }
    }
    None
}

/// 官方 Node 的安装目录
pub fn official_location() -> Option<PathBuf> {
    let location = official_node()
        .map(|(_, location)| location)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\nodejs"));
    if location.join("node.exe").exists() {
        Some(location)
    } else {
        None
    }
}

/// 查找会与本程序冲突的工具和环境变量
pub fn detect_conflicts() -> Vec<String> {
    let mut conflicts = Vec::new();
    for name in ["NVM_HOME", "NVM_SYMLINK"] {
        if let Ok(value) = std::env::var(name) {
            if !value.trim().is_empty() {
                conflicts.push(format!(
                    "检测到 nvm-windows 设置的环境变量 {name}={value}。两个版本管理器同时启用时，PATH 中靠前的那个生效"
                ));
            }
        }
    }
    let store = RegistryStore;
    let mut entries = read_path(&store, Scope::Machine);
    entries.extend(read_path(&store, Scope::User));
    let mut seen = Vec::new();
    for entry in entries {
        let expanded = expand_env(entry.trim().trim_matches('"'));
        let lower = expanded.to_lowercase().trim_end_matches('\\').to_string();
        if lower.contains("nvm-rs") || seen.contains(&lower) {
            continue;
        }
        let reason = if lower.contains("fnm") || lower.contains("volta") {
            Some("PATH 中存在其他版本管理器的目录")
        } else if lower.contains("nvm") {
            Some("PATH 中存在 nvm-windows 的目录")
        } else if lower.ends_with("nodejs") {
            Some("PATH 中存在 Node 的安装目录，它的优先级可能高于本程序")
        } else {
            None
        };
        if let Some(reason) = reason {
            seen.push(lower);
            conflicts.push(format!("{reason}：{expanded}"));
        }
    }
    conflicts
}

/// 首次运行时的环境检查
pub fn first_run_check(app: &App) -> FirstRunInfo {
    let cfg = app.config();
    FirstRunInfo {
        wizard_done: cfg.wizard_done,
        path_registered: crate::activate::path_registered(app),
        official_node: official_node().map(|(version, _)| version),
        conflicts: detect_conflicts(),
    }
}

/// 把官方安装的 Node.js 复制为一个受管理的版本，同时带入它的全局模块。
/// 官方安装本身不会被卸载
pub fn adopt_official(
    app: &App,
    cfg: &Config,
    progress: &dyn Progress,
) -> Result<String, String> {
    let (version, _) = official_node()
        .ok_or_else(|| "没有检测到官方安装的 Node.js".to_string())?;
    let source = official_location()
        .ok_or_else(|| "找不到官方安装的 Node.js 目录".to_string())?;
    let target = app.version_dir(cfg, &version);
    if target.exists() {
        return Err(format!("Node.js {version} 已经安装"));
    }
    progress.report(crate::ProgressEvent {
        id: "adopt".to_string(),
        kind: "install".to_string(),
        version: version.clone(),
        phase: "接管官方版本".to_string(),
        percent: 10.0,
        message: format!("正在复制 {}", source.display()),
    });
    link::copy_dir(&source, &target)
        .map_err(|e| format!("复制 {} 失败：{e}", source.display()))?;
    let mut store = trust::load_store(&app.paths);
    if let Err(e) = trust::check_node(cfg, &target.join("node.exe"), &version, &mut store) {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    let _ = trust::save_store(&app.paths, &store);

    // 官方安装的全局模块位于 %APPDATA%\npm
    if let Ok(appdata) = std::env::var("APPDATA") {
        let npm_dir = PathBuf::from(&appdata).join("npm");
        let modules = npm_dir.join("node_modules");
        if modules.is_dir() {
            let _ = std::fs::create_dir_all(target.join("node_modules"));
            if let Ok(entries) = std::fs::read_dir(&modules) {
                for entry in entries.flatten() {
                    if entry.path().is_dir() {
                        let name = entry.file_name();
                        let _ = link::copy_dir(&entry.path(), &target.join("node_modules").join(&name));
                    }
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(&npm_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if entry.path().is_file()
                    && (name.ends_with(".cmd") || name.ends_with(".ps1") || name.ends_with(".bat"))
                {
                    let _ = std::fs::copy(entry.path(), target.join(&name));
                }
            }
        }
    }
    crate::apps::register_version(app, cfg, &version);
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        &format!("已接管官方安装的 Node.js {version}"),
    );
    Ok(format!("已把官方安装的 Node.js {version} 接管为受管理的版本"))
}
