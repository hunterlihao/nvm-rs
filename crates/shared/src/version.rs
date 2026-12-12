//! Node 版本号的解析与比较。

use std::cmp::Ordering;
use std::fmt;

/// 预发布标识：数字标识按数值比较，字母标识按字典序比较，数字小于字母。
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PreId {
    Num(u64),
    Alpha(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeVersion {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreId>,
}

impl NodeVersion {
    /// 解析完整版本号，例如 `v24.1.0`、`22.14.0`、`27.0.0-alpha.0.0.0`
    pub fn parse(input: &str) -> Option<NodeVersion> {
        let s = normalize(input);
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p),
            None => (s.as_str(), ""),
        };
        let core = core.split('+').next().unwrap_or(core);
        let mut it = core.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next()?.parse().ok()?;
        let patch = it.next()?.parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        let pre = if pre.is_empty() {
            Vec::new()
        } else {
            pre.split('.')
                .map(|p| match p.parse::<u64>() {
                    Ok(n) => PreId::Num(n),
                    Err(_) => PreId::Alpha(p.to_string()),
                })
                .collect()
        };
        Some(NodeVersion {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl PartialOrd for NodeVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NodeVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        return self
            .major
            .cmp(&other.major)
            .then(self.minor.cmp(&other.minor))
            .then(self.patch.cmp(&other.patch))
            .then_with(|| {
                match (self.is_prerelease(), other.is_prerelease()) {
                    (false, false) => Ordering::Equal,
                    (false, true) => Ordering::Greater,
                    (true, false) => Ordering::Less,
                    (true, true) => self.pre.cmp(&other.pre),
                }
            });
    }
}

impl fmt::Display for NodeVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            let parts: Vec<String> = self
                .pre
                .iter()
                .map(|p| match p {
                    PreId::Num(n) => n.to_string(),
                    PreId::Alpha(s) => s.clone(),
                })
                .collect();
            write!(f, "-{}", parts.join("."))?;
        }
        Ok(())
    }
}

/// 去掉开头的 `v` 并裁剪空白
pub fn normalize(input: &str) -> String {
    let s = input.trim();
    match s.strip_prefix('v').or_else(|| s.strip_prefix('V')) {
        Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => rest.to_string(),
        _ => s.to_string(),
    }
}

/// 规范化版本写法：`v24.1.0` -> `24.1.0`
pub fn canonical(input: &str) -> String {
    match NodeVersion::parse(input) {
        Some(v) => v.to_string(),
        None => normalize(input),
    }
}

/// 是否为预发布版本（版本号中带 `-`）
pub fn is_unstable(input: &str) -> bool {
    normalize(input).contains('-')
}

/// 是否为完整的 `x.y.z` 数字版本
pub fn is_exact(input: &str) -> bool {
    let s = normalize(input);
    let core = s.split('-').next().unwrap_or(&s);
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// 是否以数字开头（否则按别名处理）
pub fn is_numeric_spec(input: &str) -> bool {
    let s = normalize(input);
    s.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartialSpec {
    pub major: String,
    pub minor: Option<String>,
    pub patch: Option<String>,
}

/// 解析 `24`、`24.1`、`24.1.0` 这类数字版本写法
pub fn parse_partial(input: &str) -> Option<PartialSpec> {
    let s = normalize(input);
    let core = s.split('-').next().unwrap_or(&s);
    let mut parts = core.split('.');
    let major = parts.next()?.trim().to_string();
    if major.is_empty() || !major.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut next = || -> Option<String> {
        let p = parts.next()?.trim().to_string();
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            None
        } else {
            Some(p)
        }
    };
    let minor = next();
    let patch = if minor.is_some() { next() } else { None };
    if parts.next().is_some() {
        return None;
    }
    Some(PartialSpec {
        major,
        minor,
        patch,
    })
}

/// 版本号中的数字部分（不含预发布后缀）
pub fn core_of(input: &str) -> String {
    let s = normalize(input);
    s.split('-').next().unwrap_or(&s).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_versions() {
        assert_eq!(NodeVersion::parse("v24.1.0").unwrap().to_string(), "24.1.0");
        assert_eq!(
            NodeVersion::parse("27.0.0-alpha.0.0.0").unwrap().to_string(),
            "27.0.0-alpha.0.0.0"
        );
        assert!(NodeVersion::parse("24.1").is_none());
        assert!(NodeVersion::parse("lts").is_none());
    }

    #[test]
    fn orders_versions() {
        let a = NodeVersion::parse("24.20.0").unwrap();
        let b = NodeVersion::parse("25.0.0").unwrap();
        let pre = NodeVersion::parse("27.0.0-alpha.1").unwrap();
        let pre0 = NodeVersion::parse("27.0.0-alpha.0").unwrap();
        assert!(a < b);
        assert!(pre0 < pre);
        assert!(pre < NodeVersion::parse("27.0.0").unwrap());
    }

    #[test]
    fn detects_exact_and_partial() {
        assert!(is_exact("v24.1.0"));
        assert!(!is_exact("24.1"));
        assert!(!is_exact("lts"));
        let p = parse_partial("24.1").unwrap();
        assert_eq!(p.major, "24");
        assert_eq!(p.minor.as_deref(), Some("1"));
        assert!(p.patch.is_none());
    }
}
