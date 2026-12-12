//! 数据根目录与各类文件位置。

use std::path::{Path, PathBuf};

use crate::ENV_HOME;

#[derive(Clone, Debug)]
pub struct Paths {
    pub data_root: PathBuf,
}

impl Paths {
    pub fn new(root: impl Into<PathBuf>) -> Paths {
        Paths {
            data_root: root.into(),
        }
    }

    /// 命令行和图形界面使用：优先环境变量，否则取程序所在目录
    pub fn discover() -> Paths {
        if let Some(root) = from_env() {
            return Paths::new(root);
        }
        Paths::new(exe_dir().unwrap_or_else(|| PathBuf::from(".")))
    }

    /// 包装程序使用：位于 `.shim`/`.bin`/`.nodejs` 目录时取上一级，否则取程序所在目录
    pub fn for_shim() -> Paths {
        if let Some(root) = from_env() {
            return Paths::new(root);
        }
        let dir = exe_dir().unwrap_or_else(|| PathBuf::from("."));
        let is_shim_dir = dir
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n == ".shim" || n == ".bin" || n == ".nodejs")
            .unwrap_or(false);
        match (is_shim_dir, dir.parent()) {
            (true, Some(parent)) => Paths::new(parent),
            _ => Paths::new(dir),
        }
    }

    fn join(&self, rel: &str) -> PathBuf {
        self.data_root.join(rel)
    }

    pub fn settings(&self) -> PathBuf {
        self.join("settings.json")
    }

    /// 包装程序的原始文件所在目录
    pub fn bin(&self) -> PathBuf {
        self.join(".bin")
    }

    /// PATH 指向的包装程序目录
    pub fn shim_dir(&self) -> PathBuf {
        self.join(".shim")
    }

    /// 激活入口（PATH 中的固定路径）
    pub fn activation(&self) -> PathBuf {
        self.join(".nodejs")
    }

    pub fn link_dir(&self) -> PathBuf {
        self.join(".link")
    }

    pub fn link_nodejs(&self) -> PathBuf {
        self.join(".link").join("nodejs")
    }

    pub fn cache(&self) -> PathBuf {
        self.join(".cache")
    }

    pub fn cache_versions(&self) -> PathBuf {
        self.join(".cache").join("versions")
    }

    pub fn catalog_cache(&self) -> PathBuf {
        self.join(".cache").join("index.json")
    }

    pub fn verify(&self) -> PathBuf {
        self.join(".verify")
    }

    pub fn logs(&self) -> PathBuf {
        self.join("logs")
    }

    pub fn log_file(&self) -> PathBuf {
        self.join("logs").join("nvm-rs.log")
    }

    pub fn cli_exe(&self) -> PathBuf {
        self.join("nvm-rs.exe")
    }

    pub fn gui_exe(&self) -> PathBuf {
        self.join("nvm-rs-gui.exe")
    }

    pub fn node_shim(&self) -> PathBuf {
        self.join(".bin").join("node.exe")
    }

    pub fn proxy_shim(&self) -> PathBuf {
        self.join(".bin").join("proxy.exe")
    }

    /// 创建运行所需的目录
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            self.bin(),
            self.shim_dir(),
            self.cache_versions(),
            self.verify(),
            self.logs(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

pub fn from_env() -> Option<PathBuf> {
    std::env::var_os(ENV_HOME)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

pub fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent().map(|p| strip_verbatim(p))
}

/// 去掉 `\\?\` 前缀
pub fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => PathBuf::from(s.as_ref()),
    }
}

/// 统一路径写法用于比较：解析真实路径并转为小写
pub fn normalize(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => {
            let s = strip_verbatim(&c).to_string_lossy().to_lowercase();
            PathBuf::from(s.trim_end_matches('\\'))
        }
        Err(_) => {
            let s = strip_verbatim(p).to_string_lossy().to_lowercase();
            PathBuf::from(s.trim_end_matches('\\'))
        }
    }
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    normalize(a) == normalize(b)
}

/// 目录大小（字节）
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if let Ok(meta) = entry.metadata() {
                total += meta.len();
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_verbatim_prefix() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\C:\tools\node")),
            PathBuf::from(r"C:\tools\node")
        );
    }
}
