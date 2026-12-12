//! 项目文件中的版本约束：`^18`、`~20.1`、`>=16`、`>=18 <21`、`18.x`、`*`、精确版本。

use semver::{Version, VersionReq};

use crate::version;

/// 解析约束写法，无法识别时返回 None
pub fn parse_constraint(text: &str) -> Option<VersionReq> {
    let t = text.trim();
    let t = t.trim_start_matches(|c: char| c == 'v' || c == 'V');
    if t.is_empty() || t == "*" || t == "x" || t == "X" {
        return Some(VersionReq::STAR);
    }

    // 不带运算符的数字写法：完整版本号表示精确匹配，`18`、`18.12` 等价于通配
    if version::is_numeric_spec(t) && !t.contains(['<', '>', '=', '~', '^']) && !t.contains(char::is_whitespace) {
        if version::is_exact(t) {
            return VersionReq::parse(&format!("={t}")).ok();
        }
        let p = version::parse_partial(t)?;
        let pattern = match (&p.minor, &p.patch) {
            (None, _) => format!("{}.x", p.major),
            (Some(minor), None) => format!("{}.{}.x", p.major, minor),
            _ => format!("{}.{}.{}", p.major, p.minor?, p.patch?),
        };
        return VersionReq::parse(&pattern).ok();
    }

    // 统一分隔符：`>=18 <21`、`1.2 - 2.3.4`
    let tokens: Vec<&str> = t.split_whitespace().collect();
    let normalized = if tokens.len() == 3 && tokens[1] == "-" {
        let low = match tokens[0].split('.').count() {
            1 => format!("{}.0.0", tokens[0]),
            2 => format!("{}.0", tokens[0]),
            _ => tokens[0].to_string(),
        };
        format!(">={low}, <={}", tokens[2])
    } else {
        tokens.join(",")
    };
    VersionReq::parse(&normalized).ok()
}

/// 判断文本是否为完整版本号（而不是范围）
pub fn is_exact_constraint(text: &str) -> bool {
    version::is_exact(text.trim().trim_start_matches(|c: char| c == 'v' || c == 'V'))
}

pub fn satisfies(version: &str, req: &VersionReq) -> bool {
    match Version::parse(&version::canonical(version)) {
        Ok(v) => req.matches(&v),
        Err(_) => false,
    }
}

/// 判断约束是否为只有下限的开放范围，例如 `>=16`、`>20`
pub fn is_open_lower_bound(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with(">=") || t.starts_with('>')) && !t.contains('<') && !t.contains(' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str, v: &str) -> bool {
        satisfies(v, &parse_constraint(text).unwrap())
    }

    #[test]
    fn supports_documented_constraints() {
        assert!(ok("^18", "18.20.4"));
        assert!(!ok("^18", "19.0.0"));
        assert!(ok("~20.1", "20.1.5"));
        assert!(!ok("~20.1", "20.2.0"));
        assert!(ok(">=16", "22.0.0"));
        assert!(ok(">=18 <21", "20.19.1"));
        assert!(!ok(">=18 <21", "21.0.0"));
        assert!(ok("18.x", "18.12.0"));
        assert!(ok("*", "1.0.0"));
        assert!(ok("24.1.0", "24.1.0"));
        assert!(!ok("24.1.0", "24.1.1"));
        assert!(ok("18", "18.9.0"));
        assert!(ok("18.12", "18.12.3"));
        assert!(!ok("18.12", "18.13.0"));
        assert!(ok("v18.12", "18.12.0"));
        assert!(ok("1.2 - 2.3.4", "2.0.0"));
        assert!(!ok("1.2 - 2.3.4", "2.3.5"));
        assert!(parse_constraint("not-a-version").is_none());
    }

    #[test]
    fn detects_open_lower_bounds() {
        assert!(is_open_lower_bound(">=16"));
        assert!(is_open_lower_bound(">20"));
        assert!(!is_open_lower_bound(">=18 <21"));
        assert!(!is_open_lower_bound("^18"));
    }
}
