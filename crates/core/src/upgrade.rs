//! nvm-rs 自身的更新检查。发布源由配置项 `release_feed_url` 指定（GitHub 仓库 owner/repo）。

use nvm_rs_shared::config::Config;
use std::time::Duration;

use crate::app::App;
use crate::http::Http;

/// 可用的更新
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeInfo {
    pub current: String,
    pub latest: String,
    pub url: String,
    pub notes: String,
}

/// 比较两个由点分隔的版本号，`a` 更新时返回 true
pub fn is_newer(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u64> {
        v.trim_start_matches('v')
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap_or(0))
            .collect()
    };
    let (a, b) = (parse(a), parse(b));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// 检查是否有新版本。没有配置发布源或已是最新时返回 None
pub fn check(cfg: &Config) -> Result<Option<UpgradeInfo>, String> {
    if cfg.disable_upgrade {
        return Ok(None);
    }
    let repo = cfg.release_feed_url.trim().trim_end_matches('/');
    let repo = repo
        .strip_prefix("https://github.com/")
        .or_else(|| repo.strip_prefix("http://github.com/"))
        .unwrap_or(repo);
    if repo.is_empty() {
        return Ok(None);
    }
    let http = Http::new(cfg)?;
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let timeout = Duration::from_millis(cfg.timeout_download_ms.max(3000));
    let text = match http.get_text(&url, timeout) {
        Ok(t) => t,
        Err(e) => return Err(format!("检查更新失败：{e}")),
    };
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|_| "发布源返回的内容无法识别".to_string())?;
    let latest = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_start_matches('v')
        .to_string();
    if latest.is_empty() {
        return Ok(None);
    }
    let current = nvm_rs_shared::VERSION;
    if !is_newer(&latest, current) {
        return Ok(None);
    }
    Ok(Some(UpgradeInfo {
        current: current.to_string(),
        url: value
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        notes: value
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .chars()
            .take(2000)
            .collect(),
        latest,
    }))
}

/// 执行检查并把结果写入配置中的时间戳
pub fn check_and_record(app: &App) -> Result<Option<UpgradeInfo>, String> {
    let cfg = app.config();
    let result = check(&cfg);
    let _ = app.update_config(|c| {
        c.last_update_check = nvm_rs_shared::logger::format_rfc3339_utc(nvm_rs_shared::logger::now_unix());
        Ok(())
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("2.1.0", "2.0.0"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("1.9.9", "2.0.0"));
        assert!(is_newer("v2.0.1", "2.0.0"));
    }
}
