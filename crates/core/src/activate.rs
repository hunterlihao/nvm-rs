//! 运行模式与激活：链接模式、shim 模式、PATH 注册、use/on/off 和状态查询。
//!
//! 激活入口是数据根目录下的 `.nodejs`，它始终在 PATH 中：
//! - shim 模式：`.nodejs` 指向 `.shim`，其中的包装程序按需选择 Node 版本
//! - link 模式：`.nodejs` 指向 `.link\nodejs`，后者指向当前默认版本

use std::path::PathBuf;

use nvm_rs_shared::config::{Config, MismatchAction, Mode, UntrustedAction};
use nvm_rs_shared::link::{is_link, link_dir, read_target, remove_link};
use nvm_rs_shared::registry::{
    add_path_entries, broadcast_change, read_path, remove_path_entries, write_path, Scope,
};
use nvm_rs_shared::resolver::{resolve, ResolveCtx};
use nvm_rs_shared::trust;
use nvm_rs_shared::{logger, paths, sysinfo, ENV_HOME};

use crate::app::App;
use crate::install::InstallOptions;
use crate::{NoProgress, Progress, TaskResult};

/// 程序的当前状态
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub version: String,
    pub mode: String,
    pub enabled: bool,
    pub active_version: Option<String>,
    pub last_version: Option<String>,
    pub data_root: String,
    pub install_root: String,
    pub cache_root: String,
    pub path_registered: bool,
    pub wizard_done: bool,
    pub elevated: bool,
    pub developer_mode: bool,
    pub windows_version: String,
    pub arch: String,
    pub installed_count: usize,
    pub installed_size_bytes: u64,
    pub cache_size_bytes: u64,
}

/// 切换版本或模式后的报告
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchReport {
    pub mode: String,
    pub message: String,
    pub warning: Option<String>,
}

/// 需要写入 PATH 的目录：程序所在目录和激活入口
pub fn path_dirs(app: &App) -> Vec<PathBuf> {
    vec![app.paths.data_root.clone(), app.paths.activation()]
}

pub fn path_registered(app: &App) -> bool {
    let entries = read_path(app.store.as_ref(), Scope::User);
    path_dirs(app)
        .iter()
        .all(|dir| nvm_rs_shared::registry::path_contains(&entries, dir))
}

/// 修改 PATH 前把原值保存到日志目录
fn backup_path(app: &App, entries: &[String]) {
    if !app.persistent {
        return;
    }
    if let Some(parent) = app.paths.logs().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::create_dir_all(app.paths.logs());
    let file = app
        .paths
        .logs()
        .join(format!("path-backup-{}.txt", logger::now_unix()));
    let _ = std::fs::write(&file, entries.join(";"));
}

/// 把程序目录和激活入口加入用户 PATH，并写入 NVM_RS_HOME
pub fn register_path(app: &App) -> Result<bool, String> {
    if !app.persistent {
        return Ok(true);
    }
    let mut entries = read_path(app.store.as_ref(), Scope::User);
    backup_path(app, &entries);
    let mut dirs = path_dirs(app);
    // 程序目录放在前面，这样 nvm-rs 命令可以直接使用
    dirs.reverse();
    add_path_entries(&mut entries, &dirs, true, false);
    write_path(app.store.as_ref(), Scope::User, &entries)?;
    app.store
        .set(Scope::User, ENV_HOME, &app.paths.data_root.to_string_lossy(), false)?;
    broadcast_change();
    app.update_config(|c| {
        c.path_registered = true;
        c.registered_home = app.paths.data_root.to_string_lossy().to_string();
        Ok(())
    })?;
    app.log("INFO", "已把程序目录和激活入口写入用户 PATH");
    Ok(true)
}

/// 从用户 PATH 中移除本程序相关的条目
pub fn unregister_path(app: &App) -> Result<(), String> {
    if !app.persistent {
        return Ok(());
    }
    let mut entries = read_path(app.store.as_ref(), Scope::User);
    backup_path(app, &entries);
    // 同时清理目录被移动之前登记的旧路径
    let registered = app.config().registered_home.clone();
    let mut dirs = path_dirs(app);
    if !registered.trim().is_empty() {
        dirs.push(PathBuf::from(&registered));
        dirs.push(PathBuf::from(&registered).join(".nodejs"));
    }
    remove_path_entries(&mut entries, &dirs);
    write_path(app.store.as_ref(), Scope::User, &entries)?;
    app.store.delete(Scope::User, ENV_HOME)?;
    broadcast_change();
    app.update_config(|c| {
        c.path_registered = false;
        c.registered_home.clear();
        Ok(())
    })?;
    Ok(())
}

/// 按当前模式和默认版本重建激活入口
pub fn rebuild(app: &App, cfg: &Config) -> Result<(), String> {
    if let Err(e) = std::fs::create_dir_all(app.paths.link_dir()) {
        return Err(format!("无法创建 {}：{e}", app.paths.link_dir().display()));
    }
    if cfg.mode == Mode::Shim {
        crate::reshim::run(app, cfg, &NoProgress)?;
    }
    let activation = app.paths.activation();
    if !cfg.enabled {
        if is_link(&activation) {
            remove_link(&activation).map_err(|e| format!("无法移除激活入口：{e}"))?;
        }
        return Ok(());
    }
    let outcome = match cfg.mode {
        Mode::Shim => link_dir(&app.paths.shim_dir(), &activation),
        Mode::Link => {
            if cfg.active_version.is_empty() {
                if is_link(&activation) {
                    remove_link(&activation)
                        .map_err(|e| format!("无法移除激活入口：{e}"))?;
                }
                return Ok(());
            }
            let target = app.version_dir(cfg, &cfg.active_version);
            if !target.join("node.exe").exists() {
                return Err(format!(
                    "默认版本 {} 的文件不存在，请重新安装",
                    cfg.active_version
                ));
            }
            let inner = app.paths.link_nodejs();
            link_dir(&target, &inner)?;
            link_dir(&inner, &activation)
        }
    };
    outcome.map_err(|e| {
        if e.contains("另一个程序正在使用") {
            format!("{e}。请关闭正在运行的 Node 程序后重试")
        } else {
            e
        }
    })
}

/// 判断默认版本的包管理器是否与 Node 版本匹配，按配置给出错误或警告
fn mismatch_note(app: &App, cfg: &Config, action: MismatchAction) -> Result<Option<String>, String> {
    if action == MismatchAction::Ignore || cfg.active_version.is_empty() {
        return Ok(None);
    }
    let dir = app.version_dir(cfg, &cfg.active_version);
    match crate::pm::check_mismatch(&dir) {
        None => Ok(None),
        Some(message) => match action {
            MismatchAction::Error => Err(format!("包管理器与 Node 版本不匹配：{message}")),
            _ => Ok(Some(message)),
        },
    }
}

/// 切换默认版本。`install` 为 true 时，目标版本未安装会自动安装
pub fn use_version(
    app: &App,
    spec: &str,
    install: bool,
    progress: &dyn Progress,
) -> Result<SwitchReport, String> {
    let _guard = app.lock()?;
    use_version_locked(app, spec, install, progress)
}

fn use_version_locked(
    app: &App,
    spec: &str,
    install: bool,
    progress: &dyn Progress,
) -> Result<SwitchReport, String> {
    let cfg = app.config();
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("缺少版本号".to_string());
    }
    if let Some(mode) = Mode::parse(spec) {
        return set_mode_locked(app, mode);
    }
    if spec.eq_ignore_ascii_case("last") {
        if cfg.last_version.is_empty() {
            return Err("没有上一个版本".to_string());
        }
        return use_version_locked(app, &cfg.last_version.clone(), install, progress);
    }

    let installed = app.installed_versions(&cfg);
    let cached = crate::catalog::read_cache(&app.paths);
    let local_ctx = ResolveCtx {
        catalog: cached.as_ref(),
        aliases: &cfg.aliases,
        active_version: Some(cfg.active_version.as_str()),
    };
    let version = match nvm_rs_shared::resolver::resolve_local(spec, &installed, &local_ctx) {
        Ok(v) if installed.iter().any(|i| i.eq_ignore_ascii_case(&v)) => v,
        local => {
            // 本地没有可用的已安装版本：联网解析。精确版本号不需要联网
            let resolved = if nvm_rs_shared::version::is_exact(spec) {
                Ok(nvm_rs_shared::version::canonical(spec))
            } else {
                match app.catalog(&cfg, true) {
                    Ok(catalog) => {
                        let ctx = ResolveCtx {
                            catalog: Some(&catalog),
                            aliases: &cfg.aliases,
                            active_version: Some(cfg.active_version.as_str()),
                        };
                        resolve(spec, &ctx)
                    }
                    Err(e) => match local {
                        Ok(v) if !v.is_empty() => Ok(v),
                        _ => Err(e),
                    },
                }
            };
            let version = resolved?;
            if !install {
                return Err(format!(
                    "尚未安装 Node.js {version}，使用 use {version} --install 可以自动安装"
                ));
            }
            let opts = InstallOptions::default();
            let results = crate::install::install_many(
                app,
                &cfg,
                &[version.clone()],
                &opts,
                progress,
            );
            if let Some(failure) = results.iter().find(|r| !r.ok) {
                return Err(failure.message.clone());
            }
            version
        }
    };

    let mut cfg = app.config();
    cfg.active_version = version.clone();
    let mismatch = mismatch_note(app, &cfg, cfg.pm_mismatch_action);
    if let Err(e) = mismatch {
        return Err(e);
    }
    let warning = mismatch.ok().flatten();

    let mut store = trust::load_store(&app.paths);
    let node_exe = app.version_dir(&cfg, &version).join("node.exe");
    trust::check_node(&cfg, &node_exe, &version, &mut store)?;
    let _ = trust::save_store(&app.paths, &store);

    app.update_config(|c| {
        if !c.active_version.is_empty() && c.active_version != version {
            c.last_version = c.active_version.clone();
        }
        c.active_version = version.clone();
        Ok(())
    })?;
    rebuild(app, &cfg)?;
    if !path_registered(app) {
        register_path(app)?;
    }
    crate::apps::mark_as_application(&version);
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        &format!("默认版本已切换为 Node.js {version}"),
    );
    crate::notify::show("NVM-RS", &format!("现在默认使用 Node.js {version}"));
    Ok(SwitchReport {
        mode: cfg.mode.as_str().to_string(),
        message: format!("现在默认使用 Node.js {version}"),
        warning,
    })
}

/// 切换运行模式
pub fn set_mode(app: &App, mode: Mode) -> Result<SwitchReport, String> {
    let _guard = app.lock()?;
    set_mode_locked(app, mode)
}

fn set_mode_locked(app: &App, mode: Mode) -> Result<SwitchReport, String> {
    app.update_config(|c| {
        c.mode = mode;
        Ok(())
    })?;
    let cfg = app.config();
    rebuild(app, &cfg)?;
    if !path_registered(app) {
        register_path(app)?;
    }
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        &format!("运行模式已切换为 {}", mode.as_str()),
    );
    Ok(SwitchReport {
        mode: mode.as_str().to_string(),
        message: format!("运行模式已切换为 {}", mode_name(mode)),
        warning: None,
    })
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Shim => "shim",
        Mode::Link => "link",
    }
}

/// 启用或暂停 Node 版本管理
pub fn set_enabled(app: &App, enabled: bool) -> Result<SwitchReport, String> {
    let _guard = app.lock()?;
    app.update_config(|c| {
        c.enabled = enabled;
        Ok(())
    })?;
    let cfg = app.config();
    rebuild(app, &cfg)?;
    if enabled && !path_registered(app) {
        register_path(app)?;
    }
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        if enabled {
            "已启用 Node 版本管理"
        } else {
            "已暂停 Node 版本管理"
        },
    );
    Ok(SwitchReport {
        mode: cfg.mode.as_str().to_string(),
        message: if enabled {
            "NVM-RS 已开始管理 Node.js".to_string()
        } else {
            "NVM-RS 已停止管理 Node.js".to_string()
        },
        warning: None,
    })
}

/// 解除接管的结果
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetachReport {
    pub message: String,
    pub removed_versions: usize,
}

/// 彻底解除 nvm-rs 对系统的接管：停止管理、移除激活入口、清理用户 PATH 和 NVM_RS_HOME，
/// 并删除“应用和功能”中的登记。已安装的 Node 版本和程序目录会保留，之后可直接删除目录。
pub fn detach(app: &App) -> Result<DetachReport, String> {
    let _guard = app.lock()?;
    // 1. 停止管理并移除 .nodejs 激活入口
    app.update_config(|c| {
        c.enabled = false;
        Ok(())
    })?;
    let cfg = app.config();
    rebuild(app, &cfg)?;
    // 2. 从用户 PATH 移除本程序条目，并删除 NVM_RS_HOME
    unregister_path(app)?;
    // 3. 删除“应用和功能”里登记的 Node 版本（测试模式不碰真实注册表）
    let mut removed_versions = 0;
    if app.persistent {
        let versions = crate::apps::registered_versions();
        for v in &versions {
            crate::apps::unregister_version(v);
        }
        removed_versions = versions.len();
    }
    crate::eventlog::log(
        &app.paths,
        crate::eventlog::Level::Info,
        crate::eventlog::EVENT_ID,
        "已解除 nvm-rs 对系统的接管",
    );
    Ok(DetachReport {
        message: format!(
            "已解除接管：已从用户 PATH 移除本程序条目、删除 NVM_RS_HOME 环境变量，并清理 {} 个应用列表登记。已安装的 Node 版本保留，现在可以直接删除程序目录。",
            removed_versions
        ),
        removed_versions,
    })
}

/// 修复运行环境：补齐目录、PATH 和激活入口
pub fn repair(app: &App) -> Result<Status, String> {
    app.paths.ensure_dirs().map_err(|e| format!("无法创建数据目录：{e}"))?;
    register_path(app)?;
    let cfg = app.config();
    rebuild(app, &cfg)?;
    Ok(status(app))
}

/// 汇总当前状态
pub fn status(app: &App) -> Status {
    let cfg = app.config();
    let installed = app.installed_versions(&cfg);
    let installed_size: u64 = installed
        .iter()
        .map(|v| paths::dir_size(&app.version_dir(&cfg, v)))
        .sum();
    let windows = sysinfo::windows_version();
    Status {
        version: nvm_rs_shared::VERSION.to_string(),
        mode: cfg.mode.as_str().to_string(),
        enabled: cfg.enabled,
        active_version: non_empty(cfg.active_version.clone()),
        last_version: non_empty(cfg.last_version.clone()),
        data_root: app.paths.data_root.to_string_lossy().to_string(),
        install_root: cfg.install_root(&app.paths).to_string_lossy().to_string(),
        cache_root: app.paths.cache().to_string_lossy().to_string(),
        path_registered: path_registered(app),
        wizard_done: cfg.wizard_done,
        elevated: sysinfo::is_elevated(),
        developer_mode: sysinfo::developer_mode(),
        windows_version: if windows.build.is_empty() {
            windows.display
        } else {
            format!("{} (内部版本 {})", windows.display, windows.build)
        },
        arch: sysinfo::process_arch(),
        installed_count: installed.len(),
        installed_size_bytes: installed_size,
        cache_size_bytes: paths::dir_size(&app.paths.cache()),
    }
}

fn non_empty(value: String) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

/// 激活入口当前指向的目标
pub fn activation_target(app: &App) -> Option<PathBuf> {
    read_target(&app.paths.activation())
}

/// 未受信任的全局模块发生变化时的处理方式
pub fn untrusted_action(cfg: &Config) -> UntrustedAction {
    cfg.untrusted_module_handler_action
}

/// 首次运行向导完成后应用的设置
pub fn apply_first_run(app: &App, mode: &str, root: &str) -> Result<Status, String> {
    let mode = Mode::parse(mode).ok_or_else(|| format!("未知的运行模式：{mode}"))?;
    let root = root.trim().to_string();
    app.update_config(|c| {
        c.mode = mode;
        if !root.is_empty() {
            c.root = root.clone();
        }
        c.wizard_done = true;
        Ok(())
    })?;
    repair(app)
}

/// 列出当前激活入口下可用的命令
pub fn list_commands(app: &App) -> Vec<String> {
    let cfg = app.config();
    let mut commands: Vec<String> = vec!["node".to_string()];
    commands.extend(crate::reshim::global_commands(app, &cfg));
    commands.extend(crate::reshim::ALWAYS_ON.iter().map(|s| s.to_string()));
    commands.sort();
    commands.dedup();
    commands
}

/// 诊断用的简单自检
pub fn quick_check(app: &App) -> Vec<String> {
    let mut problems = Vec::new();
    let cfg = app.config();
    if cfg.active_version.is_empty() {
        problems.push("尚未设置默认版本".to_string());
    } else if !app.version_dir(&cfg, &cfg.active_version).exists() {
        problems.push(format!("默认版本 {} 的目录不存在", cfg.active_version));
    }
    if app.persistent && !path_registered(app) {
        problems.push("程序目录还没有加入 PATH".to_string());
    }
    return problems;
}

/// 向界面报告一次状态变化
pub fn touch(app: &App) {
    logger::log(&app.paths, "INFO", "状态已更新");
}

/// 便捷入口：不带进度地使用某个版本
pub fn use_quiet(app: &App, spec: &str, install: bool) -> Result<SwitchReport, String> {
    use_version(app, spec, install, &NoProgress)
}

/// 把任务结果转换为一行文本
pub fn summarize(results: &[TaskResult]) -> String {
    results
        .iter()
        .map(|r| r.message.clone())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> App {
        let root = std::env::temp_dir().join(format!("nvm-rs-activate-{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        App::sandbox(root)
    }

    #[test]
    fn registers_path_in_memory() {
        let app = temp("path");
        // 沙箱环境不写注册表，仅验证状态判断不会崩溃
        assert!(!path_registered(&app));
        let _ = unregister_path(&app);
    }

    #[test]
    fn toggles_mode_without_registry() {
        let app = temp("mode");
        assert!(set_mode(&app, Mode::Link).is_ok());
        assert_eq!(app.config().mode, Mode::Link);
    }

    #[test]
    fn refuses_to_use_missing_version() {
        let app = temp("missing");
        app.update_config(|c| {
            c.mode = Mode::Link;
            Ok(())
        })
        .unwrap();
        let err = use_quiet(&app, "24.1.0", false).unwrap_err();
        assert!(err.contains("尚未安装"), "{err}");
    }
}
