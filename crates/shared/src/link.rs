//! 目录联接、符号链接和硬链接的操作。

use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;

use crate::paths::strip_verbatim;

const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// 创建目录联接（junction）。不需要管理员权限
fn create_junction(link: &Path, target: &Path) -> io::Result<()> {
    let _ = std::fs::create_dir(link);
    let target_text = strip_verbatim(target).to_string_lossy().replace('/', "\\");
    let target_text = target_text.trim_end_matches('\\').to_string();
    let (substitute, print) = match target_text.strip_prefix(r"\\") {
        Some(rest) => (format!(r"\??\UNC\{rest}\"), format!(r"\\{rest}\")),
        None => (format!(r"\??\{target_text}\"), format!("{target_text}\\")),
    };
    let sub: Vec<u16> = substitute.encode_utf16().collect();
    let pr: Vec<u16> = print.encode_utf16().collect();
    let sub_len = (sub.len() * 2) as u16;
    let print_len = (pr.len() * 2) as u16;
    let data_len = 8 + sub_len + 2 + print_len + 2;

    let mut buf: Vec<u8> = Vec::with_capacity(8 + data_len as usize);
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend_from_slice(&data_len.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes()); // SubstituteNameOffset
    buf.extend_from_slice(&sub_len.to_le_bytes());
    buf.extend_from_slice(&(sub_len + 2).to_le_bytes()); // PrintNameOffset
    buf.extend_from_slice(&print_len.to_le_bytes());
    for unit in sub {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
    for unit in pr {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());

    let path = wide(link);
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let mut returned = 0u32;
    let result = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_SET_REPARSE_POINT,
            buf.as_ptr() as *const _,
            buf.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if result == 0 {
        let err = io::Error::last_os_error();
        let _ = std::fs::remove_dir(link);
        return Err(err);
    }
    Ok(())
}

/// 读取联接或符号链接指向的目标
pub fn read_target(link: &Path) -> Option<PathBuf> {
    std::fs::read_link(link).ok().map(|p| strip_verbatim(&p))
}

/// 判断路径是否为目录联接或符号链接
pub fn is_link(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            use std::os::windows::fs::MetadataExt;
            meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        }
        Err(_) => false,
    }
}

/// 删除联接或符号链接本身，不会影响目标目录
pub fn remove_link(path: &Path) -> io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "目标不是链接，拒绝删除",
                ));
            }
            if meta.file_attributes() & 0x10 != 0 {
                // 只能使用 remove_dir：remove_dir_all 会进入并删除目标目录的内容
                std::fs::remove_dir(path)
            } else {
                std::fs::remove_file(path)
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// 创建指向 `target` 的激活入口：优先目录联接，失败时尝试符号链接
pub fn link_dir(target: &Path, link: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(link).is_ok() {
        remove_link(link).map_err(|e| format!("无法替换链接 {}：{e}", link.display()))?;
    }
    match create_junction(link, target) {
        Ok(()) => Ok(()),
        Err(e) => {
            // UNC 路径等场景不支持目录联接，改用符号链接（需要开发者模式）
            std::os::windows::fs::symlink_dir(target, link).map_err(|_| {
                format!(
                    "创建链接 {} 失败：{e}。符号链接需要开启 Windows 开发者模式",
                    link.display()
                )
            })
        }
    }
}

/// 创建硬链接；跨卷等情况下改为复制文件
pub fn link_or_copy(source: &Path, dest: &Path) -> io::Result<()> {
    let _ = std::fs::remove_file(dest);
    let hard = unsafe { CreateHardLinkW(wide(dest).as_ptr(), wide(source).as_ptr(), std::ptr::null()) };
    if hard != 0 {
        return Ok(());
    }
    std::fs::copy(source, dest).map(|_| ())
}

use windows_sys::Win32::Storage::FileSystem::CreateHardLinkW;

/// 递归复制目录
pub fn copy_dir(source: &Path, dest: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let target = dest.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nvm-rs-link-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_and_replaces_junctions() {
        let root = temp("junction");
        let (a, b) = (root.join("a"), root.join("b"));
        std::fs::create_dir_all(a.join("bin")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("bin").join("marker.txt"), "a").unwrap();
        std::fs::write(b.join("marker.txt"), "b").unwrap();

        let link = root.join("link");
        link_dir(&a, &link).unwrap();
        assert!(is_link(&link));
        assert!(link.join("bin").join("marker.txt").exists());

        link_dir(&b, &link).unwrap();
        assert!(link.join("marker.txt").exists());
        assert!(!link.join("bin").exists());

        // 删除联接不会删除目标内容
        remove_link(&link).unwrap();
        assert!(b.join("marker.txt").exists());

        // 普通目录不能被当作链接删除
        assert!(remove_link(&b).is_err());
        assert!(b.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn creates_hard_links() {
        let root = temp("hardlink");
        let (src, dst) = (root.join("src.exe"), root.join("dst.exe"));
        std::fs::write(&src, b"binary").unwrap();
        link_or_copy(&src, &dst).unwrap();
        assert_eq!(std::fs::read(&dst).unwrap(), b"binary");
        let _ = std::fs::remove_dir_all(root);
    }
}
