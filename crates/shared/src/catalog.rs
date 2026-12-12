//! Node 发布目录（index.json / index.tab）的解析与查询。

use serde::{Deserialize, Serialize};
use std::str::FromStr;

use crate::version::{self, NodeVersion, PartialSpec};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub date: String,
    #[serde(default)]
    pub npm: Option<String>,
    /// LTS 代号；非 LTS 版本为 None
    #[serde(default)]
    pub lts: Option<String>,
    #[serde(default)]
    pub security: bool,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Catalog {
    /// 按发布顺序由新到旧
    pub releases: Vec<Release>,
}

fn opt_string(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

impl Catalog {
    pub fn parse_index_json(bytes: &[u8]) -> Result<Catalog, String> {
        let items: Vec<serde_json::Value> =
            serde_json::from_slice(bytes).map_err(|e| format!("版本目录格式不正确：{e}"))?;
        let mut releases = Vec::with_capacity(items.len());
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let Some(ver) = obj.get("version").and_then(|v| v.as_str()) else {
                continue;
            };
            let ver = version::normalize(ver);
            // 目录只包含有 x64 安装包的版本才有意义，但保留全部行以维持 LTS 顺序
            releases.push(Release {
                version: ver,
                date: obj
                    .get("date")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                npm: obj.get("npm").and_then(opt_string),
                lts: obj.get("lts").and_then(opt_string),
                security: obj
                    .get("security")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                files: obj
                    .get("files")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|f| f.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        }
        Ok(Catalog { releases })
    }

    pub fn parse_index_tab(text: &str) -> Result<Catalog, String> {
        // 目录中的 "-" 表示空
        fn tab_opt(v: &&str) -> Option<String> {
            match *v {
                "" | "-" => None,
                other => Some(other.to_string()),
            }
        }
        let mut releases = Vec::new();
        for (idx, line) in text.lines().enumerate() {
            if idx == 0 || line.trim().is_empty() {
                continue;
            }
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 2 {
                continue;
            }
            releases.push(Release {
                version: version::normalize(cols[0]),
                date: cols.get(1).unwrap_or(&"").to_string(),
                npm: cols.get(3).and_then(tab_opt),
                lts: cols.get(4).and_then(tab_opt),
                security: cols.get(5).map(|s| *s == "1").unwrap_or(false),
                files: cols
                    .get(2)
                    .map(|f| f.split(' ').map(|s| s.to_string()).collect())
                    .unwrap_or_default(),
            });
        }
        Ok(Catalog { releases })
    }

    pub fn get(&self, version: &str) -> Option<&Release> {
        let v = version::canonical(version);
        self.releases.iter().find(|r| r.version == v)
    }

    /// 仅保留提供 win-x64 包的版本
    pub fn has_win_x64(&self, version: &str) -> bool {
        match self.get(version) {
            Some(r) => {
                r.files.is_empty()
                    || r.files.iter().any(|f| f == "win-x64-zip" || f == "win-x64-7z")
            }
            None => true,
        }
    }

    /// `latest`：最新的稳定版本，跳过带预发布后缀的版本
    pub fn latest_stable(&self) -> Option<&Release> {
        self.releases.iter().find(|r| !version::is_unstable(&r.version))
    }

    /// `alpha`：最新的 `-alpha` 版本
    pub fn latest_alpha(&self) -> Option<&Release> {
        self.releases
            .iter()
            .find(|r| r.version.contains("-alpha"))
    }

    /// `lts`：最新的 LTS 版本
    pub fn latest_lts(&self) -> Option<&Release> {
        self.releases.iter().find(|r| r.lts.is_some())
    }

    /// LTS 版本线，由新到旧，每条线取最新版本
    pub fn lts_lines(&self) -> Vec<(String, String)> {
        let mut lines: Vec<(String, String)> = Vec::new();
        for r in &self.releases {
            if let Some(name) = &r.lts {
                if !lines.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                    lines.push((name.clone(), r.version.clone()));
                }
            }
        }
        lines
    }

    /// 数字版本写法的最佳匹配：优先稳定版本，没有时取最新的预发布版本
    pub fn best_partial_match(&self, spec: &PartialSpec) -> Option<&Release> {
        let mut fallback = None;
        for r in &self.releases {
            let Some(v) = NodeVersion::parse(&r.version) else {
                continue;
            };
            if v.major.to_string() != spec.major {
                continue;
            }
            if let Some(minor) = &spec.minor {
                if v.minor.to_string() != *minor {
                    continue;
                }
            }
            if let Some(patch) = &spec.patch {
                if v.patch.to_string() != *patch {
                    continue;
                }
            }
            if !v.is_prerelease() {
                return Some(r);
            }
            if fallback.is_none() {
                fallback = Some(r);
            }
        }
        fallback
    }
}

impl FromStr for Catalog {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Catalog::parse_index_json(s.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        {"version":"v27.0.0-alpha.0.0.0","date":"2026-10-01","files":["win-x64-7z"],"npm":"11.0.0","lts":false,"security":false},
        {"version":"v26.0.0","date":"2026-04-01","files":["win-x64-7z","win-x64-zip"],"npm":"11.0.0","lts":false,"security":false},
        {"version":"v25.5.0","date":"2026-06-01","files":["win-x64-7z"],"npm":"11.0.0","lts":"Iron","security":false},
        {"version":"v24.20.0","date":"2026-08-01","files":["win-x64-7z","win-x64-zip"],"npm":"11.9.0","lts":"Jod","security":true},
        {"version":"v24.19.0","date":"2026-07-01","files":["win-arm64-7z"],"npm":"11.9.0","lts":"Jod","security":false},
        {"version":"v20.19.2","date":"2026-02-01","files":["win-x64-7z"],"npm":"10.8.2","lts":"Iron","security":true}
    ]"#;

    fn catalog() -> Catalog {
        Catalog::parse_index_json(SAMPLE.as_bytes()).unwrap()
    }

    #[test]
    fn parses_json_catalog() {
        let c = catalog();
        assert_eq!(c.releases.len(), 6);
        assert_eq!(c.get("26.0.0").unwrap().version, "26.0.0");
        assert!(c.has_win_x64("24.20.0"));
        assert!(c.has_win_x64("26.0.0"));
        assert!(!c.has_win_x64("24.19.0"));
    }

    #[test]
    fn finds_latest_and_lts() {
        let c = catalog();
        assert_eq!(c.latest_stable().unwrap().version, "26.0.0");
        assert_eq!(c.latest_alpha().unwrap().version, "27.0.0-alpha.0.0.0");
        assert_eq!(c.latest_lts().unwrap().version, "25.5.0");
        let lines = c.lts_lines();
        assert_eq!(lines[0], ("Iron".to_string(), "25.5.0".to_string()));
        assert_eq!(lines[1], ("Jod".to_string(), "24.20.0".to_string()));
    }

    #[test]
    fn matches_partial_specs() {
        let c = catalog();
        let p = version::parse_partial("24").unwrap();
        assert_eq!(c.best_partial_match(&p).unwrap().version, "24.20.0");
        let p = version::parse_partial("24.19").unwrap();
        assert_eq!(c.best_partial_match(&p).unwrap().version, "24.19.0");
        let p = version::parse_partial("26").unwrap();
        assert_eq!(c.best_partial_match(&p).unwrap().version, "26.0.0");
    }

    #[test]
    fn parses_tab_catalog() {
        let tab = "version\tdate\tfiles\tnpm\tlts\tsecurity\nv24.20.0\t2026-08-01\twin-x64-7z win-x64-zip\t11.9.0\tJod\t1\nv26.0.0\t2026-04-01\twin-x64-7z\t11.0.0\t-\t0\n";
        let c = Catalog::parse_index_tab(tab).unwrap();
        assert_eq!(c.releases.len(), 2);
        assert_eq!(c.releases[0].lts.as_deref(), Some("Jod"));
        assert!(c.releases[0].security);
        assert!(c.releases[1].lts.is_none());
    }
}
