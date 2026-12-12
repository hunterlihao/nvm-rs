//! 环境诊断：逐项检查并给出修复建议。

use std::time::Duration;

use nvm_rs_shared::config::Mode;

use crate::app::App;
use crate::Progress;

/// 一项检查的结果
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub label: String,
    /// ok、warn、fail、info
    pub status: String,
    pub message: String,
    pub fixable: bool,
}

/// 全部检查项的名称和显示名称
pub const CHECKS: &[(&str, &str)] = &[
    ("arch", "处理器架构"),
    ("data_root", "数据目录"),
    ("shims", "包装程序文件"),
    ("path", "用户 PATH"),
    ("env", "NVM_RS_HOME 环境变量"),
    ("activation", "激活入口"),
    ("default", "默认版本"),
    ("versions", "已安装版本"),
    ("staging", "残留的临时目录"),
    ("mirrors", "镜像连通性"),
    ("proxy", "代理"),
    ("catalog", "版本目录缓存"),
    ("conflicts", "其他版本管理工具"),
];

struct Outcome {
    status: &'static str,
    message: String,
    fixable: bool,
}

impl Outcome {
    fn ok(message: impl Into<String>) -> Outcome {
        Outcome { status: "ok", message: message.into(), fixable: false }
    }
    fn warn(message: impl Into<String>) -> Outcome {
        Outcome { status: "warn", message: message.into(), fixable: false }
    }
    fn warn_fix(message: impl Into<String>) -> Outcome {
        Outcome { status: "warn", message: message.into(), fixable: true }
    }
    fn fail(message: impl Into<String>, fixable: bool) -> Outcome {
        Outcome { status: "fail", message: message.into(), fixable }
    }
    fn info(message: impl Into<String>) -> Outcome {
        Outcome { status: "info", message: message.into(), fixable: false }
    }
}

fn to_check(name: &str, label: &str, outcome: Outcome) -> Check {
    Check {
        name: name.to_string(),
        label: label.to_string(),
        status: outcome.status.to_string(),
        message: outcome.message,
        fixable: outcome.fixable,
    }
}

fn check_arch() -> Outcome {
    let arch = nvm_rs_shared::sysinfo::process_arch();
    if arch == "x64" {
        Outcome::ok("x64")
    } else {
        Outcome::fail(format!("当前处理器架构为 {arch}，本程序只支持 x64"), false)
    }
}

fn check_data_root(app: &App) -> Outcome {
    match app.paths.ensure_dirs() {
        Ok(()) => Outcome::ok(app.paths.data_root.to_string_lossy().to_string()),
        Err(e) => Outcome::fail(format!("无法在数据目录中创建文件：{e}"), false),
    }
}

fn check_shims(app: &App) -> Outcome {
    match crate::reshim::ensure_canonical(app) {
        Ok(()) => Outcome::ok("node.exe 与 proxy.exe 均已就位"),
        Err(e) => Outcome::fail(e, false),
    }
}

fn check_path(app: &App) -> Outcome {
    if !app.persistent {
        return Outcome::info("当前为测试环境，不检查 PATH");
    }
    let entries = nvm_rs_shared::registry::read_path(app.store.as_ref(), nvm_rs_shared::registry::Scope::User);
    let dirs = crate::activate::path_dirs(app);
    let missing: Vec<String> = dirs
        .iter()
        .filter(|d| !nvm_rs_shared::registry::path_contains(&entries, d))
        .map(|d| d.to_string_lossy().to_string())
        .collect();
    if missing.is_empty() {
        Outcome::ok("程序目录和激活入口都已在 PATH 中")
    } else {
        Outcome::fail(format!("以下目录不在 PATH 中：{}", missing.join("、")), true)
    }
}

fn check_env(app: &App) -> Outcome {
    if !app.persistent {
        return Outcome::info("当前为测试环境，不检查环境变量");
    }
    match app
        .store
        .get(nvm_rs_shared::registry::Scope::User, nvm_rs_shared::ENV_HOME)
    {
        Some(value) if nvm_rs_shared::paths::same_path(std::path::Path::new(&value), &app.paths.data_root) => {
            Outcome::ok(value)
        }
        Some(value) => Outcome::fail(format!("NVM_RS_HOME 指向 {value}，与当前程序目录不一致"), true),
        None => Outcome::fail("尚未设置 NVM_RS_HOME", true),
    }
}

fn check_activation(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    if !cfg.enabled {
        return Outcome::info("版本管理处于暂停状态");
    }
    let activation = app.paths.activation();
    let expected: std::path::PathBuf = match cfg.mode {
        Mode::Shim => app.paths.shim_dir(),
        Mode::Link => app.paths.link_nodejs(),
    };
    match nvm_rs_shared::link::read_target(&activation) {
        Some(target) if nvm_rs_shared::paths::same_path(&target, &expected) => {
            Outcome::ok(format!("指向 {}", target.display()))
        }
        Some(target) => Outcome::fail(format!("指向 {}，与当前模式不符", target.display()), true),
        None => Outcome::fail("激活入口不存在或无法读取", true),
    }
}

fn check_default(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    if cfg.active_version.is_empty() {
        return Outcome::warn("尚未设置默认版本，请使用 use 命令或安装一个版本");
    }
    let dir = app.version_dir(cfg, &cfg.active_version);
    if dir.join("node.exe").exists() {
        Outcome::ok(cfg.active_version.clone())
    } else {
        Outcome::fail(format!("默认版本 {} 的文件不存在", cfg.active_version), false)
    }
}

fn check_versions(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    let installed = app.installed_versions(cfg);
    if installed.is_empty() {
        return Outcome::warn("尚未安装任何 Node.js 版本");
    }
    let root = cfg.install_root(&app.paths);
    let mut broken = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('v') && entry.path().is_dir() && !entry.path().join("node.exe").exists() && !nvm_rs_shared::link::is_link(&entry.path()) {
                broken.push(name);
            }
        }
    }
    if broken.is_empty() {
        Outcome::ok(format!("共 {} 个版本", installed.len()))
    } else {
        Outcome::fail(format!("以下目录缺少 node.exe：{}", broken.join("、")), false)
    }
}

fn check_staging(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    let root = cfg.install_root(&app.paths);
    let count = std::fs::read_dir(&root)
        .map(|entries| entries.flatten().filter(|e| e.file_name().to_string_lossy().contains(".staging-")).count())
        .unwrap_or(0);
    if count == 0 {
        Outcome::ok("没有残留的临时目录")
    } else {
        Outcome::warn_fix(format!("有 {count} 个安装中断遗留的临时目录"))
    }
}

fn check_mirrors(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    let http = match app.http(cfg) {
        Ok(h) => h,
        Err(e) => return Outcome::warn(e),
    };
    let mut lines = Vec::new();
    let mut any_ok = false;
    for mirror in cfg.mirrors() {
        let url = format!("{mirror}/index.json");
        let timeout = Duration::from_millis(cfg.timeout_reachability_ms.max(500));
        match http.probe(&url, timeout) {
            Ok(ms) => {
                any_ok = true;
                lines.push(format!("{mirror} 正常（{ms} 毫秒）"));
            }
            Err(e) => lines.push(format!("{mirror} 无法访问：{e}")),
        }
    }
    if any_ok {
        Outcome::ok(lines.join("；"))
    } else {
        Outcome::fail(lines.join("；"), false)
    }
}

fn check_proxy(app: &App, cfg: &nvm_rs_shared::config::Config) -> Outcome {
    let _ = app;
    match crate::http::resolve_proxy(cfg) {
        Some(proxy) => Outcome::info(format!("使用代理 {proxy}")),
        None => Outcome::ok("未使用代理"),
    }
}

fn check_catalog(app: &App) -> Outcome {
    match crate::catalog::cache_age(&app.paths) {
        Some(age) if age > crate::catalog::MAX_AGE => Outcome::warn(format!(
            "缓存的版本目录已存在 {} 天，建议联网刷新",
            age.as_secs() / 86_400
        )),
        Some(_) => Outcome::ok("版本目录缓存是新鲜的"),
        None => Outcome::warn("还没有缓存的版本目录"),
    }
}

fn check_conflicts() -> Outcome {
    let conflicts = crate::official::detect_conflicts();
    if conflicts.is_empty() {
        Outcome::ok("没有发现冲突的工具")
    } else {
        Outcome::warn(conflicts.join("；"))
    }
}

fn run_one(app: &App, cfg: &nvm_rs_shared::config::Config, name: &str) -> Outcome {
    match name {
        "arch" => check_arch(),
        "data_root" => check_data_root(app),
        "shims" => check_shims(app),
        "path" => check_path(app),
        "env" => check_env(app),
        "activation" => check_activation(app, cfg),
        "default" => check_default(app, cfg),
        "versions" => check_versions(app, cfg),
        "staging" => check_staging(app, cfg),
        "mirrors" => check_mirrors(app, cfg),
        "proxy" => check_proxy(app, cfg),
        "catalog" => check_catalog(app),
        "conflicts" => check_conflicts(),
        _ => Outcome::info("未知的检查项"),
    }
}

/// 仅列出检查项
pub fn list() -> Vec<Check> {
    CHECKS
        .iter()
        .map(|(name, label)| to_check(name, label, Outcome::info("尚未运行")))
        .collect()
}

/// 运行检查。`autofix` 为 true 时对可修复的问题自动修复并重新检查
pub fn run(
    app: &App,
    selected: &[String],
    autofix: bool,
    progress: &dyn Progress,
) -> Vec<Check> {
    let cfg = app.config();
    let names: Vec<(&str, &str)> = if selected.is_empty() {
        CHECKS.to_vec()
    } else {
        CHECKS
            .iter()
            .filter(|(name, _)| selected.iter().any(|s| s == name))
            .copied()
            .collect()
    };
    let total = names.len();
    let mut results = Vec::new();
    for (index, (name, label)) in names.iter().enumerate() {
        progress.report(crate::ProgressEvent {
            id: "doctor".to_string(),
            kind: "doctor".to_string(),
            version: String::new(),
            phase: label.to_string(),
            percent: index as f32 / total.max(1) as f32 * 100.0,
            message: format!("正在检查{label}"),
        });
        let mut outcome = run_one(app, &cfg, name);
        if autofix && outcome.status != "ok" && outcome.fixable {
            let fixed = match *name {
                "path" | "env" => crate::activate::register_path(app).is_ok(),
                "activation" => crate::activate::rebuild(app, &cfg).is_ok(),
                "staging" => {
                    crate::install::cleanup_staging(app, &cfg);
                    true
                }
                _ => false,
            };
            outcome = if fixed {
                run_one(app, &cfg, name)
            } else {
                Outcome::fail(format!("{}（自动修复失败）", outcome.message), false)
            };
        }
        results.push(to_check(name, label, outcome));
    }
    results
}
