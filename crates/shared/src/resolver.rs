//! 版本写法解析：`latest`、`alpha`、`lts`、`lts/代号`、`lts/-N`、用户别名、`24`、`24.1`、精确版本。

use std::collections::BTreeMap;

use crate::catalog::Catalog;
use crate::constraint;
use crate::version::{self, NodeVersion};

pub struct ResolveCtx<'a> {
    pub catalog: Option<&'a Catalog>,
    pub aliases: &'a BTreeMap<String, String>,
    pub active_version: Option<&'a str>,
}

const NO_CATALOG: &str = "版本目录不可用，请联网获取版本列表后重试";

/// 把任意版本写法解析为具体版本号
pub fn resolve(spec: &str, ctx: &ResolveCtx) -> Result<String, String> {
    let raw = spec.trim();
    if raw.is_empty() {
        return Err("缺少版本号".to_string());
    }
    let lower = raw.to_lowercase();
    let named = !version::is_numeric_spec(raw);
    let mut v = version::normalize(raw);
    let mut preserved = String::new();

    if named {
        let resolved = alias(&lower, ctx)?;
        v = resolved.clone();
        // alpha 等别名已经给出完整的预发布版本号
        if version::is_unstable(&resolved) {
            return Ok(version::canonical(&resolved));
        }
    } else if version::is_unstable(&v) {
        // 用户直接输入的预发布版本号，保留完整后缀
        preserved = version::canonical(&v);
    }

    let mut core = version::core_of(&v);
    if !preserved.is_empty() {
        // 精确的预发布版本号无需查询版本目录，离线也可安装
        if version::is_exact(&core) {
            return Ok(preserved);
        }
        core = version::normalize(&preserved);
    }

    // 精确的 x.y.z 无需查询版本目录，离线也可安装
    if version::is_exact(&core) && preserved.is_empty() {
        return Ok(version::normalize(&core));
    }

    let partial = version::parse_partial(&core)
        .ok_or_else(|| format!("无法识别的版本号：{raw}"))?;
    let catalog = ctx.catalog.ok_or_else(|| NO_CATALOG.to_string())?;
    let found = catalog
        .best_partial_match(&partial)
        .ok_or_else(|| format!("未找到版本 {raw}"))?;
    if !preserved.is_empty() && !found.version.eq_ignore_ascii_case(&preserved) {
        return Err(format!("未找到版本 {raw}"));
    }
    Ok(found.version.clone())
}

fn alias(lower: &str, ctx: &ResolveCtx) -> Result<String, String> {
    if lower == "default" || lower == "current" {
        return ctx
            .active_version
            .map(|s| s.to_string())
            .ok_or_else(|| "尚未设置默认版本，请先执行 use".to_string());
    }

    if lower == "latest" {
        return ctx
            .catalog
            .ok_or_else(|| NO_CATALOG.to_string())?
            .latest_stable()
            .map(|r| r.version.clone())
            .ok_or_else(|| "版本目录中没有稳定版本".to_string());
    }
    if lower == "alpha" {
        return ctx
            .catalog
            .ok_or_else(|| NO_CATALOG.to_string())?
            .latest_alpha()
            .map(|r| r.version.clone())
            .ok_or_else(|| "版本目录中没有 alpha 版本".to_string());
    }
    if lower == "lts" {
        return ctx
            .catalog
            .ok_or_else(|| NO_CATALOG.to_string())?
            .latest_lts()
            .map(|r| r.version.clone())
            .ok_or_else(|| "版本目录中没有 LTS 版本".to_string());
    }
    if let Some(name) = lower.strip_prefix("lts/") {
        let catalog = ctx.catalog.ok_or_else(|| NO_CATALOG.to_string())?;
        if let Some(rest) = name.strip_prefix('-') {
            // lts/-N：相对当前最新 LTS 的第 N 条更早的版本线
            let n: usize = rest
                .parse()
                .map_err(|_| format!("lts/{name} 不是有效的 LTS 偏移，请使用 lts/-N（N 为正整数）"))?;
            if n == 0 {
                return Err("lts/-0 不是有效的 LTS 偏移，请使用 lts/-N（N 为正整数）".to_string());
            }
            let lines = catalog.lts_lines();
            if lines.is_empty() {
                return Err("版本目录中没有 LTS 版本".to_string());
            }
            let count = lines.len();
            return lines
                .get(n)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| format!("LTS 偏移 -{n} 超出范围，共有 {count} 条 LTS 版本线"));
        }
        return catalog
            .releases
            .iter()
            .find(|r| r.lts.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(name)))
            .map(|r| r.version.clone())
            .ok_or_else(|| format!("版本目录中没有名为 {name} 的 LTS 版本"));
    }

    // 用户自定义别名（名称不区分大小写）
    for (name, target) in ctx.aliases {
        if name.eq_ignore_ascii_case(lower) {
            return Ok(target.clone());
        }
    }
    Err(format!("未知的版本别名：{lower}"))
}

/// 在已安装版本和可选的版本目录之间解析版本写法，不需要联网。
/// 返回具体版本号，调用方再判断该版本是否已安装。
pub fn resolve_local(spec: &str, installed: &[String], ctx: &ResolveCtx) -> Result<String, String> {
    let raw = spec.trim();
    let lower = raw.to_lowercase();

    // 版本目录可用时直接按完整规则解析
    if ctx.catalog.is_some() && !matches!(lower.as_str(), "latest" | "alpha" | "lts") {
        if let Ok(v) = resolve(raw, ctx) {
            return Ok(v);
        }
    }

    if lower == "default" || lower == "current" {
        return ctx
            .active_version
            .map(|s| s.to_string())
            .ok_or_else(|| "尚未设置默认版本，请先执行 use".to_string());
    }

    if version::is_numeric_spec(raw) {
        let v = version::normalize(raw);
        if version::is_exact(&v) {
            return Ok(version::canonical(&v));
        }
        let partial = version::parse_partial(&v)
            .ok_or_else(|| format!("无法识别的版本号：{raw}"))?;
        if let Some(c) = ctx.catalog.and_then(|c| c.best_partial_match(&partial)) {
            return Ok(c.version.clone());
        }
        return newest_matching(installed, |n| {
            n.major.to_string() == partial.major
                && partial
                    .minor
                    .as_ref()
                    .map(|m| n.minor.to_string() == *m)
                    .unwrap_or(true)
                && partial
                    .patch
                    .as_ref()
                    .map(|p| n.patch.to_string() == *p)
                    .unwrap_or(true)
        })
        .map(|n| n.to_string())
        .ok_or_else(|| format!("没有已安装的版本与 {raw} 匹配"));
    }

    if let Some(target) = ctx.aliases.iter().find(|(k, _)| k.eq_ignore_ascii_case(&lower)) {
        return Ok(target.1.clone());
    }

    let lts_name: Option<String> = if lower == "lts" {
        Some(String::new())
    } else {
        lower.strip_prefix("lts/").map(|s| s.to_string())
    };
    if let Some(name) = lts_name {
        let codename = if let Some(rest) = name.strip_prefix('-') {
            ctx.catalog
                .ok_or_else(|| NO_CATALOG.to_string())?
                .lts_lines()
                .get(rest.parse::<usize>().map_err(|_| "无效的 LTS 偏移".to_string())?)
                .map(|(n, _)| n.clone())
                .ok_or_else(|| "LTS 偏移超出范围".to_string())?
        } else {
            name
        };
        return newest_matching(installed, |n| {
            ctx.catalog
                .and_then(|c| c.get(&n.to_string()))
                .map(|r| r.lts.is_some() && (codename.is_empty() || r.lts.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&codename))))
                .unwrap_or(false)
        })
        .map(|n| n.to_string())
        .ok_or_else(|| "没有已安装的 LTS 版本满足要求".to_string());
    }

    if lower == "latest" {
        return newest_matching(installed, |n| !n.is_prerelease())
            .map(|n| n.to_string())
            .ok_or_else(|| "没有已安装的稳定版本".to_string());
    }
    if lower == "alpha" {
        return ctx
            .catalog
            .and_then(|c| c.latest_alpha())
            .map(|r| r.version.clone())
            .or_else(|| {
                newest_matching(installed, |n| n.to_string().contains("-alpha"))
                    .map(|n| n.to_string())
            })
            .ok_or_else(|| "没有可用的 alpha 版本".to_string());
    }

    Err(format!("未知的版本别名：{lower}"))
}

fn newest_matching(installed: &[String], pred: impl Fn(&NodeVersion) -> bool) -> Option<NodeVersion> {
    installed
        .iter()
        .filter_map(|s| NodeVersion::parse(s))
        .filter(|n| pred(n) && !n.is_prerelease())
        .max()
        .or_else(|| {
            installed
                .iter()
                .filter_map(|s| NodeVersion::parse(s))
                .filter(|n| pred(n))
                .max()
        })
}

/// 约束如何选择要运行的版本：
/// 1. 默认版本满足约束时使用默认版本
/// 2. 否则使用已安装版本中最新的满足项
/// 3. 都不满足时在版本目录中查找（调用方决定是否自动安装）
pub fn pick_for_constraint(
    text: &str,
    installed: &[String],
    default_version: Option<&str>,
    catalog: Option<&Catalog>,
) -> Option<String> {
    let req = constraint::parse_constraint(text)?;
    if constraint::is_exact_constraint(text) {
        let exact = version::canonical(text);
        return Some(exact);
    }
    let installed_ok = || {
        installed
            .iter()
            .filter(|v| constraint::satisfies(v, &req))
            .filter_map(|v| NodeVersion::parse(v))
            .max()
            .map(|n| n.to_string())
    };
    if let Some(d) = default_version {
        if constraint::satisfies(d, &req) {
            return Some(version::canonical(d));
        }
    }
    if let Some(v) = installed_ok() {
        return Some(v);
    }
    let catalog = catalog?;
    let prefer_oldest = constraint::is_open_lower_bound(text);
    catalog
        .releases
        .iter()
        .filter(|r| constraint::satisfies(&r.version, &req) && !version::is_unstable(&r.version))
        .find(|_| !prefer_oldest)
        .or_else(|| {
            catalog
                .releases
                .iter()
                .rev()
                .find(|r| constraint::satisfies(&r.version, &req) && !version::is_unstable(&r.version))
        })
        .map(|r| r.version.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        {"version":"v27.0.0-alpha.0.0.0","date":"2026-10-01","files":["win-x64-7z"],"lts":false},
        {"version":"v26.0.0","date":"2026-04-01","files":["win-x64-7z"],"lts":false},
        {"version":"v25.5.0","date":"2026-06-01","files":["win-x64-7z"],"lts":"Iron"},
        {"version":"v25.4.0","date":"2026-05-01","files":["win-x64-7z"],"lts":"Iron"},
        {"version":"v24.20.0","date":"2026-08-01","files":["win-x64-7z"],"lts":"Jod"},
        {"version":"v24.19.0","date":"2026-07-01","files":["win-x64-7z"],"lts":"Jod"},
        {"version":"v22.20.0","date":"2026-01-01","files":["win-x64-7z"],"lts":"Hydrogen"}
    ]"#;

    fn ctx<'a>(catalog: Option<&'a Catalog>, active: Option<&'a str>) -> ResolveCtx<'a> {
        let mut aliases = BTreeMap::new();
        aliases.insert("legacy".to_string(), "22.20.0".to_string());
        let aliases: &'static BTreeMap<String, String> = Box::leak(Box::new(aliases));
        ResolveCtx {
            catalog,
            aliases: &aliases,
            active_version: active,
        }
    }

    #[test]
    fn resolves_reserved_aliases() {
        let c: Catalog = SAMPLE.parse().unwrap();
        let x = ctx(Some(&c), Some("24.19.0"));
        assert_eq!(resolve("latest", &x).unwrap(), "26.0.0");
        assert_eq!(resolve("alpha", &x).unwrap(), "27.0.0-alpha.0.0.0");
        assert_eq!(resolve("lts", &x).unwrap(), "25.5.0");
        assert_eq!(resolve("lts/iron", &x).unwrap(), "25.5.0");
        assert_eq!(resolve("lts/Jod", &x).unwrap(), "24.20.0");
        assert_eq!(resolve("lts/-1", &x).unwrap(), "24.20.0");
        assert_eq!(resolve("lts/-2", &x).unwrap(), "22.20.0");
        assert_eq!(resolve("default", &x).unwrap(), "24.19.0");
        assert_eq!(resolve("current", &x).unwrap(), "24.19.0");
        assert!(resolve("lts/-3", &x).is_err());
        assert!(resolve("lts/-0", &x).is_err());
        assert!(resolve("lts/-x", &x).is_err());
        assert!(resolve("lts/nope", &x).is_err());
        assert!(resolve("nope", &x).is_err());
    }

    #[test]
    fn resolves_user_aliases_and_versions() {
        let c: Catalog = SAMPLE.parse().unwrap();
        let x = ctx(Some(&c), None);
        assert_eq!(resolve("legacy", &x).unwrap(), "22.20.0");
        assert_eq!(resolve("v24", &x).unwrap(), "24.20.0");
        assert_eq!(resolve("24.19", &x).unwrap(), "24.19.0");
        assert_eq!(resolve("24.19.0", &x).unwrap(), "24.19.0");
        assert_eq!(resolve("27.0.0-alpha.0.0.0", &x).unwrap(), "27.0.0-alpha.0.0.0");
    }

    #[test]
    fn exact_versions_do_not_need_catalog() {
        let x = ctx(None, None);
        assert_eq!(resolve("24.19.0", &x).unwrap(), "24.19.0");
        assert_eq!(resolve("27.0.0-alpha.0.0.0", &x).unwrap(), "27.0.0-alpha.0.0.0");
        assert!(resolve("24", &x).is_err());
        assert!(resolve("latest", &x).is_err());
    }

    #[test]
    fn resolves_against_installed_versions() {
        let installed = vec!["20.19.1".to_string(), "22.14.0".to_string(), "24.1.0".to_string()];
        let x = ctx(None, Some("22.14.0"));
        assert_eq!(resolve_local("24", &installed, &x).unwrap(), "24.1.0");
        assert_eq!(resolve_local("default", &installed, &x).unwrap(), "22.14.0");
        assert_eq!(resolve_local("latest", &installed, &x).unwrap(), "24.1.0");
        assert!(resolve_local("18", &installed, &x).is_err());
    }

    #[test]
    fn picks_versions_for_constraints() {
        let installed = vec!["13.14.0".to_string(), "20.19.1".to_string(), "22.14.0".to_string()];
        // 默认版本满足约束时使用默认版本
        assert_eq!(
            pick_for_constraint(">=8.9", &installed, Some("13.14.0"), None),
            Some("13.14.0".to_string())
        );
        // 默认版本不满足时使用已安装版本中最新的满足项
        assert_eq!(
            pick_for_constraint(">=20", &installed, Some("13.14.0"), None),
            Some("22.14.0".to_string())
        );
        let c: Catalog = SAMPLE.parse().unwrap();
        // 开放下限在目录中取最旧的满足项
        assert_eq!(
            pick_for_constraint(">=22", &[], None, Some(&c)),
            Some("22.20.0".to_string())
        );
        assert_eq!(
            pick_for_constraint("^25", &[], None, Some(&c)),
            Some("25.5.0".to_string())
        );
        assert_eq!(
            pick_for_constraint("24.1.0", &[], None, Some(&c)),
            Some("24.1.0".to_string())
        );
    }
}
