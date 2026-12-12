//! 系统环境信息：权限、开发者模式、系统版本、架构。

use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// 当前进程是否具有管理员权限
pub fn is_elevated() -> bool {
    // 能写系统环境变量即视为已提权
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            winreg::enums::KEY_READ | winreg::enums::KEY_WRITE,
        )
        .is_ok()
}

/// 是否开启 Windows 开发者模式（决定能否创建符号链接）
pub fn developer_mode() -> bool {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock",
            winreg::enums::KEY_READ,
        )
        .ok()
        .and_then(|k| k.get_value::<u32, _>("AllowDevelopmentWithoutDevLicense").ok())
        .map(|v| v != 0)
        .unwrap_or(false)
}

#[derive(Debug, Clone)]
pub struct WindowsVersion {
    pub display: String,
    pub build: String,
}

pub fn windows_version() -> WindowsVersion {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            winreg::enums::KEY_READ,
        );
    let (display, build) = match key {
        Ok(k) => (
            k.get_value::<String, _>("DisplayVersion").unwrap_or_default(),
            k.get_value::<String, _>("CurrentBuildNumber").unwrap_or_default(),
        ),
        Err(_) => (String::new(), String::new()),
    };
    WindowsVersion { display, build }
}

/// 当前进程运行的架构
pub fn process_arch() -> String {
    // 只支持 x64：先看 ARM64 相关变量，避免在 ARM64 设备上误判
    for name in ["PROCESSOR_ARCHITEW6432", "PROCESSOR_ARCHITECTURE"] {
        if let Ok(v) = std::env::var(name) {
            if v.eq_ignore_ascii_case("ARM64") {
                return "arm64".to_string();
            }
        }
    }
    "x64".to_string()
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

pub fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

pub fn current_shell() -> String {
    std::env::var("SHELL_NAME").unwrap_or_else(|_| "PowerShell".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_arch_on_x64() {
        assert_eq!(process_arch(), "x64");
        assert!(!windows_version().build.is_empty());
    }
}
