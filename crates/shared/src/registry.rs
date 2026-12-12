//! 用户和系统环境变量（注册表）的读写，以及 PATH 的增删。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};
use winreg::{RegKey, RegValue};

use crate::config::expand_env;
use crate::paths;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    User,
    Machine,
}

/// 环境变量存储。正式环境写注册表，测试时使用内存实现，不触碰真实环境。
pub trait EnvStore: Send + Sync {
    fn get(&self, scope: Scope, name: &str) -> Option<String>;
    fn set(&self, scope: Scope, name: &str, value: &str, expand: bool) -> Result<(), String>;
    fn delete(&self, scope: Scope, name: &str) -> Result<(), String>;
}

pub struct RegistryStore;

pub struct MemoryStore {
    inner: Mutex<HashMap<(u8, String), (String, bool)>>,
}

impl MemoryStore {
    pub fn new() -> MemoryStore {
        MemoryStore {
            inner: Mutex::new(HashMap::new()),
        }
    }

    /// 导出为 JSON，便于备份
    pub fn snapshot(&self) -> serde_json::Value {
        let map = self.inner.lock().unwrap().clone();
        serde_json::json!(map)
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        MemoryStore::new()
    }
}

fn open_key(scope: Scope, write: bool) -> std::io::Result<RegKey> {
    let flags = if write { KEY_READ | KEY_WRITE } else { KEY_READ };
    match scope {
        Scope::User => RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags("Environment", flags),
        Scope::Machine => RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
            r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
            flags,
        ),
    }
}

fn write_value(key: &RegKey, name: &str, value: &str, expand: bool) -> Result<(), String> {
    if expand {
        // PATH 等含 %变量% 的值必须写成 REG_EXPAND_SZ，否则不会被展开
        let mut bytes: Vec<u8> = Vec::with_capacity(value.len() * 2 + 2);
        for unit in value.encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        key.set_raw_value(
            name,
            &RegValue {
                bytes,
                vtype: winreg::enums::RegType::REG_EXPAND_SZ,
            },
        )
        .map_err(|e| format!("写入环境变量 {name} 失败：{e}"))
    } else {
        key.set_value(name, &value)
            .map_err(|e| format!("写入环境变量 {name} 失败：{e}"))
    }
}

impl EnvStore for RegistryStore {
    fn get(&self, scope: Scope, name: &str) -> Option<String> {
        let key = open_key(scope, false).ok()?;
        key.get_value::<String, _>(name)
            .ok()
            .filter(|v| !v.trim().is_empty())
    }

    fn set(&self, scope: Scope, name: &str, value: &str, expand: bool) -> Result<(), String> {
        let key = open_key(scope, true).map_err(|e| match scope {
            Scope::Machine => format!("修改系统环境变量需要管理员权限：{e}"),
            Scope::User => format!("打开用户环境变量失败：{e}"),
        })?;
        write_value(&key, name, value, expand)
    }

    fn delete(&self, scope: Scope, name: &str) -> Result<(), String> {
        let key = open_key(scope, true).map_err(|e| format!("打开环境变量失败：{e}"))?;
        match key.delete_value(name) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("删除环境变量 {name} 失败：{e}")),
        }
    }
}

impl EnvStore for MemoryStore {
    fn get(&self, scope: Scope, name: &str) -> Option<String> {
        self.inner
            .lock()
            .unwrap()
            .get(&(scope_tag(scope), name.to_string()))
            .map(|(v, _)| v.clone())
            .filter(|v| !v.trim().is_empty())
    }

    fn set(&self, scope: Scope, name: &str, value: &str, expand: bool) -> Result<(), String> {
        self.inner
            .lock()
            .unwrap()
            .insert((scope_tag(scope), name.to_string()), (value.to_string(), expand));
        Ok(())
    }

    fn delete(&self, scope: Scope, name: &str) -> Result<(), String> {
        self.inner
            .lock()
            .unwrap()
            .remove(&(scope_tag(scope), name.to_string()));
        Ok(())
    }
}

fn scope_tag(scope: Scope) -> u8 {
    match scope {
        Scope::User => 0,
        Scope::Machine => 1,
    }
}

/// 读取 PATH 并拆分为条目（保留未展开的原始写法）
pub fn read_path(store: &dyn EnvStore, scope: Scope) -> Vec<String> {
    store
        .get(scope, "Path")
        .map(|v| {
            v.split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn write_path(store: &dyn EnvStore, scope: Scope, entries: &[String]) -> Result<(), String> {
    store.set(scope, "Path", &entries.join(";"), true)
}

fn same_entry(entry: &str, dir: &Path) -> bool {
    let expanded = expand_env(entry.trim().trim_matches('"'));
    paths::same_path(Path::new(&expanded), dir)
}

/// 判断 PATH 中是否已包含某个目录
pub fn path_contains(entries: &[String], dir: &Path) -> bool {
    entries.iter().any(|e| same_entry(e, dir))
}

/// 把目录加入 PATH；已存在时可选移到最前。返回是否发生了变化
pub fn add_path_entries(
    entries: &mut Vec<String>,
    dirs: &[PathBuf],
    front: bool,
    move_to_front: bool,
) -> bool {
    let mut changed = false;
    for dir in dirs {
        let existing = entries.iter().position(|e| same_entry(e, dir));
        match existing {
            Some(idx) if !move_to_front || idx == 0 => {}
            Some(idx) => {
                let e = entries.remove(idx);
                entries.insert(0, e);
                changed = true;
            }
            None => {
                let text = dir.to_string_lossy().to_string();
                if front {
                    entries.insert(0, text);
                } else {
                    entries.push(text);
                }
                changed = true;
            }
        }
    }
    changed
}

/// 从 PATH 中移除目录。返回是否发生了变化
pub fn remove_path_entries(entries: &mut Vec<String>, dirs: &[PathBuf]) -> bool {
    let before = entries.len();
    entries.retain(|e| !dirs.iter().any(|d| same_entry(e, d)));
    before != entries.len()
}

/// 通知所有程序环境变量已改变（新开的窗口才会生效）
pub fn broadcast_change() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let param: Vec<u16> = "Environment"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut result: usize = 0;
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut result,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(s: &str) -> PathBuf {
        std::path::PathBuf::from(s)
    }

    #[test]
    fn adds_and_removes_path_entries() {
        let mut entries = vec![r"C:\Windows".to_string()];
        assert!(add_path_entries(&mut entries, &[dir(r"D:\tools\nvm-rs")], true, false));
        assert_eq!(entries[0], r"D:\tools\nvm-rs");
        assert!(!add_path_entries(&mut entries, &[dir(r"d:\TOOLS\nvm-rs")], true, false));
        // 已经在最前面时不产生变化
        assert!(!add_path_entries(&mut entries, &[dir(r"D:\tools\nvm-rs")], true, true));
        assert_eq!(entries.len(), 2);
        assert!(remove_path_entries(&mut entries, &[dir(r"D:\tools\nvm-rs")]));
        assert_eq!(entries, vec![r"C:\Windows".to_string()]);
    }

    #[test]
    fn memory_store_round_trips() {
        let store = MemoryStore::new();
        assert!(store.get(Scope::User, "Path").is_none());
        store.set(Scope::User, "Path", r"%USERPROFILE%\bin", true).unwrap();
        assert_eq!(store.get(Scope::User, "Path").as_deref(), Some(r"%USERPROFILE%\bin"));
        store.delete(Scope::User, "Path").unwrap();
        assert!(store.get(Scope::User, "Path").is_none());
    }
}
