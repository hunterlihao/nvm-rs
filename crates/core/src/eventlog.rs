//! Windows 事件日志。事件来源需要管理员权限才能注册；注册失败时事件仍会写入应用程序日志。

use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_ERROR_TYPE,
    EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
};

/// 事件来源名称
pub const SOURCE: &str = "nvm-rs";

/// 事件编号
pub const EVENT_ID: u32 = 100;

#[derive(Clone, Copy, Debug)]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    fn kind(self) -> u16 {
        match self {
            Level::Info => EVENTLOG_INFORMATION_TYPE,
            Level::Warning => EVENTLOG_WARNING_TYPE,
            Level::Error => EVENTLOG_ERROR_TYPE,
        }
    }
}

/// 尝试把事件来源注册到应用程序日志。需要管理员权限，失败时静默返回
pub fn try_register_source() -> bool {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let path = format!(
        r"SYSTEM\CurrentControlSet\Services\EventLog\Application\{SOURCE}"
    );
    let key = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(path);
    let Ok((key, _)) = key else {
        return false;
    };
    key.set_value("EventMessageFile", &"%SystemRoot%\\System32\\EventCreate.exe")
        .is_ok()
            && key.set_value("TypesSupported", &7u32).is_ok()
}

/// 写入一条事件。失败时返回 false，由调用方退回到文件日志
pub fn write(level: Level, id: u32, message: &str) -> bool {
    let source: Vec<u16> = SOURCE.encode_utf16().chain(std::iter::once(0)).collect();
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let strings = [text.as_ptr()];
    unsafe {
        let handle = RegisterEventSourceW(std::ptr::null(), source.as_ptr());
        if handle.is_null() {
            return false;
        }
        let ok = ReportEventW(
            handle,
            level.kind(),
            0,
            id,
            std::ptr::null_mut(),
            1,
            0,
            strings.as_ptr(),
            std::ptr::null_mut(),
        );
        DeregisterEventSource(handle as *const _ as *mut _);
        ok != 0
    }
}

/// 既写事件日志，也写文件日志
pub fn log(paths: &nvm_rs_shared::paths::Paths, level: Level, id: u32, message: &str) {
    let tag = match level {
        Level::Info => "INFO",
        Level::Warning => "WARN",
        Level::Error => "ERROR",
    };
    nvm_rs_shared::logger::log(paths, tag, message);
    let _ = write(level, id, message);
}
