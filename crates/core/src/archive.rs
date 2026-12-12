//! 解压 Node 安装包（7z 和 zip）。

use std::path::{Path, PathBuf};

/// 解压到 `dest`，返回包含 node.exe 的目录
pub fn extract(archive: &Path, dest: &Path) -> Result<PathBuf, String> {
    let ext = archive
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    std::fs::create_dir_all(dest).map_err(|e| format!("无法创建目录 {}：{e}", dest.display()))?;
    match ext.as_str() {
        "7z" => sevenz_rust2::decompress_file(archive, dest)
            .map_err(|e| format!("解压 7z 失败：{e}")),
        _ => {
            let file = std::fs::File::open(archive)
                .map_err(|e| format!("无法打开 {}：{e}", archive.display()))?;
            let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("读取 zip 失败：{e}"))?;
            zip.extract(dest).map_err(|e| format!("解压 zip 失败：{e}"))
        }
    }?;
    node_root(dest).ok_or_else(|| {
        format!(
            "安装包解压后没有找到 node.exe：{}",
            archive.display()
        )
    })
}

/// 安装包通常带有一层 `node-vX-win-x64` 目录，找到真正包含 node.exe 的目录
fn node_root(dest: &Path) -> Option<PathBuf> {
    if dest.join("node.exe").exists() {
        return Some(dest.to_path_buf());
    }
    let entries: Vec<_> = std::fs::read_dir(dest).ok()?.flatten().collect();
    if entries.len() == 1 && entries[0].path().is_dir() {
        let inner = entries[0].path();
        if inner.join("node.exe").exists() {
            return Some(inner);
        }
    }
    None
}
