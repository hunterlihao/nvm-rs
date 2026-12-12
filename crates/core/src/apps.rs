//! 让已安装的 Node 版本出现在“应用和功能”列表中，并支持从那里卸载。

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

use nvm_rs_shared::config::Config;

use crate::app::App;

fn key_name(version: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\nvm-rs-node-v{version}")
}

/// 登记一个版本
pub fn register_version(app: &App, cfg: &Config, version: &str) {
    if !app.persistent {
        return;
    }
    let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(key_name(version)) else {
        return;
    };
    let dir = app.version_dir(cfg, version);
    let size_kb = (nvm_rs_shared::paths::dir_size(&dir) / 1024) as u32;
    let uninstall = format!(
        "\"{}\" uninstall {version}",
        app.paths.cli_exe().display()
    );
    let _ = key.set_value("DisplayName", &format!("Node.js {version}"));
    let _ = key.set_value("DisplayVersion", &version);
    let _ = key.set_value("Publisher", &"nvm-rs");
    let _ = key.set_value("InstallLocation", &dir.to_string_lossy().to_string());
    let _ = key.set_value("UninstallString", &uninstall);
    let _ = key.set_value(
        "DisplayIcon",
        &dir.join("node.exe").to_string_lossy().to_string(),
    );
    let _ = key.set_value("EstimatedSize", &size_kb);
    let _ = key.set_value("NoModify", &1u32);
    let _ = key.set_value("NoRepair", &1u32);
    let _ = key.set_value("HelpLink", &"https://nodejs.org");
}

/// 取消登记一个版本
pub fn unregister_version(version: &str) {
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey(key_name(version));
}

/// 已登记的版本
pub fn registered_versions() -> Vec<String> {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        KEY_READ,
    ) else {
        return Vec::new();
    };
    let mut versions = Vec::new();
    for name in key.enum_keys().flatten() {
        if let Some(version) = name.strip_prefix("nvm-rs-node-v") {
            versions.push(version.to_string());
        }
    }
    versions
}

/// 让“应用和功能”列表识别这是一个普通应用而不是安装包组件
pub fn mark_as_application(version: &str) {
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        key_name(version),
        KEY_SET_VALUE,
    ) {
        let _ = key.set_value("SystemComponent", &0u32);
        let _ = key.set_value("WindowsInstaller", &0u32);
    }
}
