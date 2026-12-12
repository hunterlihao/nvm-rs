//! 配置项：保存在数据根目录的 `settings.json`，键名与 nvm-windows v2 保持一致。

use std::collections::BTreeMap;
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::paths::Paths;

pub const DEFAULT_NODE_MIRROR: &str = "https://nodejs.org/dist";
pub const DEFAULT_NPM_MIRROR: &str = "https://registry.npmjs.org";
/// Node 官方安装包的签名者
pub const DEFAULT_ALLOWED_SIGNERS: &[&str] = &["OpenJS Foundation", "Node.js Foundation"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Shim,
    Link,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Shim => "shim",
            Mode::Link => "link",
        }
    }

    pub fn parse(value: &str) -> Option<Mode> {
        match value.trim().to_lowercase().as_str() {
            "shim" => Some(Mode::Shim),
            "link" => Some(Mode::Link),
            _ => None,
        }
    }
}

/// 包管理器与 Node 版本不匹配时的处理方式
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MismatchAction {
    Ignore,
    Warn,
    #[default]
    Error,
}

impl MismatchAction {
    pub fn as_str(self) -> &'static str {
        match self {
            MismatchAction::Ignore => "ignore",
            MismatchAction::Warn => "warn",
            MismatchAction::Error => "error",
        }
    }
}

/// 未受信任的全局模块发生变化时的处理方式
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum UntrustedAction {
    Deny,
    #[default]
    Prompt,
    Allow,
}

impl UntrustedAction {
    pub fn as_str(self) -> &'static str {
        match self {
            UntrustedAction::Deny => "deny",
            UntrustedAction::Prompt => "prompt",
            UntrustedAction::Allow => "allow",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "snake_case")]
pub struct Config {
    pub mode: Mode,
    /// Node 版本的安装根目录；为空时使用 `<数据根目录>\installs`
    pub root: String,
    pub proxy: String,
    pub node_mirror: Vec<String>,
    pub npm_mirror: Vec<String>,
    pub cache_downloads: bool,
    pub active_version: String,
    pub last_version: String,
    pub auto_detect: Vec<String>,
    pub default_detect_file: String,
    pub auto_use: bool,
    pub auto_install: bool,
    pub auto_install_prompt: bool,
    pub disable_upgrade: bool,
    pub allow_insecure_downloads: bool,
    pub allow_download_cache_removal: bool,
    pub auto_installed_modules: Vec<String>,
    pub allow_root_dir_change: bool,
    pub local_dir: String,
    pub local_install_only: bool,
    pub aliases: BTreeMap<String, String>,
    pub allowed_signers: Vec<String>,
    pub allowed_thumbprints: Vec<String>,
    pub trusted_modules: Vec<String>,
    pub untrusted_module_handler_action: UntrustedAction,
    pub log_executions: bool,
    pub enforce_permission_model: bool,
    pub freeze_v8_global_objects: bool,
    pub disable_eval_and_string_execution: bool,
    /// 权限模式下默认放行的参数
    pub default_permission_grants: Vec<String>,
    pub enabled: bool,
    pub disable_announcements: bool,
    pub pm_mismatch_action: MismatchAction,
    pub timeout_catalog_ms: u64,
    pub timeout_catalog_mirror_ms: u64,
    pub timeout_reachability_ms: u64,
    pub timeout_download_ms: u64,
    // ---- 以下为 nvm-rs 自有的配置项 ----
    /// 自升级使用的发布源（GitHub 仓库，例如 owner/repo）；为空时不检查更新
    pub release_feed_url: String,
    pub last_update_check: String,
    /// 是否已完成首次运行向导
    pub wizard_done: bool,
    /// 是否已把数据根目录和激活入口写入用户 PATH
    pub path_registered: bool,
    /// 上次写入用户 PATH 时的数据根目录，用于检测目录被移动
    pub registered_home: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Shim,
            root: String::new(),
            proxy: String::new(),
            node_mirror: vec![DEFAULT_NODE_MIRROR.to_string()],
            npm_mirror: vec![DEFAULT_NPM_MIRROR.to_string()],
            cache_downloads: false,
            active_version: String::new(),
            last_version: String::new(),
            auto_detect: vec![
                ".nvmrc".to_string(),
                ".node-version".to_string(),
                "package.json".to_string(),
            ],
            default_detect_file: ".nvmrc".to_string(),
            auto_use: true,
            auto_install: false,
            auto_install_prompt: true,
            disable_upgrade: false,
            allow_insecure_downloads: false,
            allow_download_cache_removal: true,
            auto_installed_modules: Vec::new(),
            allow_root_dir_change: true,
            local_dir: String::new(),
            local_install_only: false,
            aliases: BTreeMap::new(),
            allowed_signers: Vec::new(),
            allowed_thumbprints: Vec::new(),
            trusted_modules: Vec::new(),
            untrusted_module_handler_action: UntrustedAction::Prompt,
            log_executions: false,
            enforce_permission_model: false,
            freeze_v8_global_objects: false,
            disable_eval_and_string_execution: false,
            default_permission_grants: Vec::new(),
            enabled: true,
            disable_announcements: false,
            pm_mismatch_action: MismatchAction::Error,
            timeout_catalog_ms: 3000,
            timeout_catalog_mirror_ms: 800,
            timeout_reachability_ms: 1500,
            timeout_download_ms: 30_000,
            release_feed_url: String::new(),
            last_update_check: String::new(),
            wizard_done: false,
            path_registered: false,
            registered_home: String::new(),
        }
    }
}

/// 配置项说明，用于 `config docs` 和设置页
#[derive(Clone, Debug)]
pub struct ConfigMeta {
    pub key: &'static str,
    pub default: &'static str,
    pub description: &'static str,
    pub hidden: bool,
    pub values: &'static [&'static str],
}

pub fn config_docs() -> Vec<ConfigMeta> {
    use ConfigMeta as M;
    vec![
        M { key: "mode", default: "shim", description: "运行模式：shim 通过包装程序路由命令并支持按目录自动切换；link 通过目录联接直接指向当前版本。", hidden: false, values: &["shim", "link"] },
        M { key: "root", default: "<数据根目录>\\installs", description: "Node 版本的安装根目录。必须是专用文件夹；修改后不会移动已安装的版本。", hidden: false, values: &[] },
        M { key: "node_mirror", default: DEFAULT_NODE_MIRROR, description: "下载 Node 使用的镜像地址，多个地址用逗号分隔，按顺序尝试。", hidden: false, values: &[] },
        M { key: "npm_mirror", default: DEFAULT_NPM_MIRROR, description: "npm 注册表的备用地址，多个地址用逗号分隔。", hidden: false, values: &[] },
        M { key: "proxy", default: "", description: "下载使用的代理地址。为空时自动读取系统代理以及 HTTP_PROXY、HTTPS_PROXY 环境变量。", hidden: false, values: &[] },
        M { key: "cache_downloads", default: "false", description: "是否保留下载的安装包以便离线重复安装。", hidden: false, values: &["true", "false"] },
        M { key: "allow_download_cache_removal", default: "true", description: "是否允许删除已缓存的安装包。", hidden: false, values: &["true", "false"] },
        M { key: "allow_insecure_downloads", default: "false", description: "下载时是否接受无效或过期的 SSL 证书。", hidden: false, values: &["true", "false"] },
        M { key: "auto_installed_modules", default: "", description: "安装新版本时自动安装的全局 npm 模块，用逗号分隔。", hidden: false, values: &[] },
        M { key: "auto_detect", default: ".nvmrc,.node-version,package.json", description: "按目录自动切换时检查的项目文件，用逗号分隔。", hidden: false, values: &[] },
        M { key: "default_detect_file", default: ".nvmrc", description: "pin 命令默认写入的项目文件。", hidden: false, values: &[] },
        M { key: "auto_use", default: "true", description: "自动切换到项目文件要求的版本运行命令，不改变默认版本。", hidden: false, values: &["true", "false"] },
        M { key: "auto_install", default: "false", description: "项目要求的版本未安装时自动安装。", hidden: false, values: &["true", "false"] },
        M { key: "auto_install_prompt", default: "true", description: "自动安装前先询问。", hidden: false, values: &["true", "false"] },
        M { key: "pm_mismatch_action", default: "error", description: "检测到包管理器与 Node 版本不匹配时的处理方式。", hidden: false, values: &["ignore", "warn", "error"] },
        M { key: "log_executions", default: "false", description: "是否把每次 Node 调用记录到事件日志。", hidden: false, values: &["true", "false"] },
        M { key: "disable_announcements", default: "false", description: "是否关闭新版本和项目公告通知。", hidden: false, values: &["true", "false"] },
        M { key: "enforce_permission_model", default: "false", description: "让 node 以默认拒绝的权限模式启动。", hidden: false, values: &["true", "false"] },
        M { key: "freeze_v8_global_objects", default: "false", description: "冻结 JavaScript 内置对象的原型，会增加启动耗时。", hidden: false, values: &["true", "false"] },
        M { key: "disable_eval_and_string_execution", default: "false", description: "禁止 eval 和 new Function。", hidden: false, values: &["true", "false"] },
        M { key: "enabled", default: "true", description: "是否启用 Node 版本管理，由 on 和 off 命令维护。", hidden: true, values: &["true", "false"] },
        M { key: "active_version", default: "", description: "当前默认版本，由 use 命令维护。", hidden: true, values: &[] },
        M { key: "last_version", default: "", description: "上一个默认版本，供 use last 使用。", hidden: true, values: &[] },
        M { key: "aliases", default: "", description: "用户别名，格式为 名称=版本。", hidden: true, values: &[] },
        M { key: "disable_upgrade", default: "false", description: "禁止 nvm-rs 自升级。", hidden: true, values: &["true", "false"] },
        M { key: "allow_root_dir_change", default: "true", description: "是否允许修改安装根目录。", hidden: true, values: &["true", "false"] },
        M { key: "local_dir", default: "", description: "离线安装包目录。设置后安装时优先使用该目录中的安装包。", hidden: true, values: &[] },
        M { key: "local_install_only", default: "false", description: "只允许从本地目录安装，不联网下载。", hidden: true, values: &["true", "false"] },
        M { key: "allowed_signers", default: "OpenJS Foundation", description: "允许的 node.exe 签名者，用逗号分隔。", hidden: true, values: &[] },
        M { key: "allowed_thumbprints", default: "", description: "允许的签名证书 SHA-1 指纹，用逗号分隔。为空时不校验指纹。", hidden: true, values: &[] },
        M { key: "trusted_modules", default: "", description: "允许在自更新后自动重建包装程序的全局模块，用逗号分隔。", hidden: true, values: &[] },
        M { key: "untrusted_module_handler_action", default: "prompt", description: "未受信任的全局模块发生变化时的处理方式。", hidden: true, values: &["deny", "prompt", "allow"] },
        M { key: "timeout_catalog_ms", default: "3000", description: "获取版本目录的总时限，单位毫秒。", hidden: true, values: &[] },
        M { key: "timeout_catalog_mirror_ms", default: "800", description: "单个镜像返回版本目录的时限，单位毫秒。", hidden: true, values: &[] },
        M { key: "timeout_reachability_ms", default: "1500", description: "镜像连通性检查的时限，单位毫秒。", hidden: true, values: &[] },
        M { key: "timeout_download_ms", default: "30000", description: "下载文件的超时时间，单位毫秒。", hidden: true, values: &[] },
        M { key: "release_feed_url", default: "", description: "检查 nvm-rs 更新使用的 GitHub 仓库（owner/repo）。为空时不检查更新。", hidden: false, values: &[] },
    ]
}

impl Config {
    /// 读取配置；文件不存在或损坏时返回默认值
    pub fn load(paths: &Paths) -> Config {
        match std::fs::read(paths.settings()) {
            Ok(bytes) => match serde_json::from_slice::<Config>(&bytes) {
                Ok(cfg) => cfg,
                Err(_) => {
                    let _ = std::fs::rename(paths.settings(), paths.settings().with_extension("json.bak"));
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        }
    }

    /// 写入配置（先写临时文件再替换）
    pub fn save(&self, paths: &Paths) -> Result<(), String> {
        if let Some(parent) = paths.settings().parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建数据目录：{e}"))?;
        }
        let data = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let tmp = paths.settings().with_extension("json.tmp");
        let mut file = std::fs::File::create(&tmp).map_err(|e| format!("无法写入配置：{e}"))?;
        file.write_all(data.as_bytes())
            .and_then(|_| file.flush())
            .map_err(|e| format!("无法写入配置：{e}"))?;
        std::fs::rename(&tmp, paths.settings()).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("无法保存配置：{e}")
        })
    }

    /// 在排他锁保护下读取、修改并保存配置，避免命令行和图形界面同时写入时丢失数据
    pub fn update<T>(
        paths: &Paths,
        change: impl FnOnce(&mut Config) -> Result<T, String>,
    ) -> Result<T, String> {
        let _lock = lock_settings(paths)?;
        let mut cfg = Config::load(paths);
        let result = change(&mut cfg)?;
        cfg.save(paths)?;
        Ok(result)
    }

    /// Node 版本的实际安装根目录
    pub fn install_root(&self, paths: &Paths) -> PathBuf {
        let root = expand_env(&self.root);
        if root.trim().is_empty() {
            paths.data_root.join("installs")
        } else {
            PathBuf::from(root.trim())
        }
    }

    /// Node 镜像列表
    pub fn mirrors(&self) -> Vec<String> {
        normalize_list(&self.node_mirror)
            .into_iter()
            .map(|m| m.trim_end_matches('/').to_string())
            .collect()
    }

    /// 当前允许的签名者
    pub fn signers(&self) -> Vec<String> {
        let list: Vec<String> = self
            .allowed_signers
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if list.is_empty() {
            DEFAULT_ALLOWED_SIGNERS.iter().map(|s| s.to_string()).collect()
        } else {
            list
        }
    }

    /// 内置信任的包管理器
    pub fn bundled_trusted_modules() -> &'static [&'static str] {
        &[
            "npm",
            "npx",
            "yarn",
            "yarnpkg",
            "corepack",
            "pnpm",
            "vlt",
        ]
    }

    /// 判断全局模块是否受信任。未配置规则时只信任内置包管理器
    pub fn is_module_trusted(&self, name: &str) -> bool {
        let rules = normalize_list(&self.trusted_modules);
        if rules.is_empty() {
            return Config::bundled_trusted_modules()
                .iter()
                .any(|m| m.eq_ignore_ascii_case(name));
        }
        let name = name.trim();
        let mut decision = false;
        for rule in &rules {
            let (negated, pattern) = match rule
                .strip_prefix("NOT ")
                .or_else(|| rule.strip_prefix("not "))
                .or_else(|| rule.strip_prefix('!'))
            {
                Some(p) => (true, p.trim()),
                None => (false, rule.as_str()),
            };
            if pattern.eq_ignore_ascii_case("ALL") || glob_match(pattern, name) {
                decision = !negated;
            }
        }
        decision
    }

    /// 按键名读取配置值的文本形式
    pub fn get_str(&self, key: &str, paths: &Paths) -> Option<String> {
        let value = serde_json::to_value(self).ok()?;
        if key == "root" {
            return Some(self.install_root(paths).to_string_lossy().to_string());
        }
        let v = value.get(key)?;
        Some(match v {
            serde_json::Value::Array(a) => a
                .iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(","),
            serde_json::Value::Object(_) => self
                .aliases
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(","),
            serde_json::Value::String(s) => s.clone(),
            other => other.to_string(),
        })
    }

    /// 按键名设置配置值；类型按默认值推断
    pub fn set_str(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut object = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let defaults = serde_json::to_value(Config::default()).map_err(|e| e.to_string())?;
        let Some(default) = defaults.get(key) else {
            return Err(format!("未知的配置项：{key}"));
        };
        if key == "aliases" {
            return Err("请使用 alias add 或 alias remove 管理别名".to_string());
        }
        let parsed = match default {
            serde_json::Value::Bool(_) => match value.trim().to_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => serde_json::Value::Bool(true),
                "false" | "0" | "no" | "off" => serde_json::Value::Bool(false),
                _ => return Err(format!("配置项 {key} 的值只能是 true 或 false")),
            },
            serde_json::Value::Number(_) => value
                .trim()
                .parse::<u64>()
                .map(|n| serde_json::json!(n))
                .map_err(|_| format!("配置项 {key} 的值必须是非负整数"))?,
            serde_json::Value::Array(_) => serde_json::Value::Array(
                normalize_list(&[value.to_string()])
                    .into_iter()
                    .map(|s| serde_json::Value::String(s))
                    .collect(),
            ),
            _ => serde_json::Value::String(value.trim().to_string()),
        };
        if let Some(obj) = object.get_mut(key) {
            *obj = parsed;
        } else {
            return Err(format!("未知的配置项：{key}"));
        }
        let cfg: Config = serde_json::from_value(object).map_err(|_| {
            format!("配置项 {key} 的值无效：{}", value.trim())
        })?;
        *self = cfg;
        Ok(())
    }

    /// 把一个配置项恢复为默认值
    pub fn reset(&mut self, key: &str) -> Result<(), String> {
        if key == "root" && !self.allow_root_dir_change {
            return Err("当前策略不允许修改安装根目录".to_string());
        }
        let defaults = Config::default();
        let mut object = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let default_value = serde_json::to_value(&defaults).map_err(|e| e.to_string())?;
        let Some(v) = default_value.get(key) else {
            return Err(format!("未知的配置项：{key}"));
        };
        if object.get(key).is_none() {
            return Err(format!("未知的配置项：{key}"));
        }
        object
            .as_object_mut()
            .unwrap()
            .insert(key.to_string(), v.clone());
        *self = serde_json::from_value(object).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// 拆分逗号分隔的列表，去掉空白项
pub fn normalize_list(items: &[String]) -> Vec<String> {
    items
        .iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 展开 `%变量名%` 写法
pub fn expand_env(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..].iter().position(|c| *c == '%') {
                let name: String = chars[i + 1..i + 1 + end].iter().collect();
                if let Ok(v) = std::env::var(&name) {
                    out.push_str(&v);
                    i += end + 2;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// 极简通配符匹配：`*` 匹配任意内容，不区分大小写
pub fn glob_match(pattern: &str, text: &str) -> bool {
    fn inner(p: &[char], t: &[char]) -> bool {
        match p.split_first() {
            None => t.is_empty(),
            Some(('*', rest)) => (0..=t.len()).any(|n| inner(rest, &t[n..])),
            Some((c, rest)) => t.first().map(|f| f.eq_ignore_ascii_case(c)).unwrap_or(false) && inner(rest, &t[1..]),
        }
    }
    inner(&pattern.chars().collect::<Vec<_>>(), &text.chars().collect::<Vec<_>>())
}

fn lock_settings(paths: &Paths) -> Result<std::fs::File, String> {
    let lock_path = paths.settings().with_extension("lock");
    let start = Instant::now();
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .share_mode(0)
            .open(&lock_path)
        {
            Ok(f) => return Ok(f),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir_all(paths.data_root.clone()).map_err(|e2| e2.to_string())?;
                if start.elapsed() > Duration::from_secs(5) {
                    return Err(format!("无法锁定配置文件：{e}"));
                }
            }
            Err(_) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => return Err(format!("无法锁定配置文件：{e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_values_by_key() {
        let mut cfg = Config::default();
        cfg.set_str("cache_downloads", "true").unwrap();
        assert!(cfg.cache_downloads);
        cfg.set_str("node_mirror", "https://a, https://b").unwrap();
        assert_eq!(cfg.node_mirror, vec!["https://a", "https://b"]);
        cfg.set_str("timeout_download_ms", "12000").unwrap();
        assert_eq!(cfg.timeout_download_ms, 12000);
        cfg.set_str("mode", "link").unwrap();
        assert_eq!(cfg.mode, Mode::Link);
        assert!(cfg.set_str("cache_downloads", "maybe").is_err());
        assert!(cfg.set_str("timeout_download_ms", "abc").is_err());
        assert!(cfg.set_str("nope", "1").is_err());
        cfg.reset("mode").unwrap();
        assert_eq!(cfg.mode, Mode::Shim);
    }

    #[test]
    fn applies_module_trust_rules() {
        let mut cfg = Config::default();
        assert!(cfg.is_module_trusted("npm"));
        assert!(!cfg.is_module_trusted("opencode"));
        cfg.trusted_modules = vec!["opencode".to_string(), "NOT npm".to_string()];
        assert!(cfg.is_module_trusted("opencode"));
        assert!(!cfg.is_module_trusted("npm"));
        assert!(!cfg.is_module_trusted("eslint"));
        cfg.trusted_modules = vec!["@scope/*".to_string()];
        assert!(cfg.is_module_trusted("@scope/cli"));
    }

    #[test]
    fn expands_environment_variables() {
        std::env::set_var("NVM_RS_TEST_VAR", "tools");
        assert_eq!(expand_env(r"D:\%NVM_RS_TEST_VAR%\nvm"), r"D:\tools\nvm");
        assert_eq!(expand_env(r"%MISSING_VAR%\x"), r"%MISSING_VAR%\x");
    }
}
