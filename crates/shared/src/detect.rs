//! 按目录自动切换：读取项目文件里声明的 Node 版本。

use std::path::Path;

use crate::config::Config;

/// 从项目文件中读到的版本要求
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Detection {
    /// 来源文件名，例如 `.nvmrc`、`package.json`
    pub source: String,
    /// 文件中的原始内容
    pub requested: String,
}

/// 从 `dir` 开始逐级向上查找项目文件，返回第一个有效的版本要求
pub fn detect_in_dir(dir: &Path, cfg: &Config) -> Option<Detection> {
    let dir = dir.to_path_buf();
    let mut current = Some(dir.as_path());
    while let Some(d) = current {
        for name in &cfg.auto_detect {
            let file = d.join(name);
            if let Some(found) = read_detect_file(&file, name) {
                return Some(found);
            }
        }
        current = d.parent();
    }
    None
}

fn read_detect_file(file: &Path, name: &str) -> Option<Detection> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return None;
    };
    let requested = if name.eq_ignore_ascii_case("package.json") {
        let value: serde_json::Value = serde_json::from_str(&text).ok()?;
        value
            .get("engines")?
            .get("node")?
            .as_str()?
            .trim()
            .to_string()
    } else {
        text.lines()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())?
            .to_string()
    };
    if requested.is_empty() {
        return None;
    }
    Some(Detection {
        source: name.to_string(),
        requested,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nvm-rs-detect-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_detect_files_upward() {
        let root = temp_dir("upward");
        let sub = root.join("a").join("b");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join(".nvmrc"), "\n  v20.11.1 \n").unwrap();
        let cfg = Config::default();
        let found = detect_in_dir(&sub, &cfg).unwrap();
        assert_eq!(found.source, ".nvmrc");
        assert_eq!(found.requested, "v20.11.1");

        std::fs::write(sub.join("package.json"), r#"{"engines":{"node":">=18"}}"#).unwrap();
        // 同一目录内按 auto_detect 的顺序检查，.nvmrc 不存在时才读取 package.json
        let found = detect_in_dir(&sub, &cfg).unwrap();
        assert_eq!(found.source, "package.json");
        assert_eq!(found.requested, ">=18");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignores_invalid_files() {
        let dir = temp_dir("invalid");
        std::fs::write(dir.join(".nvmrc"), "   \n").unwrap();
        assert!(detect_in_dir(&dir, &Config::default()).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
