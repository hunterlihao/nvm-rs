//! 图形界面后端：把界面调用的命令接到核心库，并把长任务进度以事件形式推送给界面。

use std::path::PathBuf;

use nvm_rs_core::install::InstallOptions;
use nvm_rs_core::{App, Progress, ProgressEvent, TaskResult};
use nvm_rs_shared::config::Config;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// 把进度事件转发给界面
struct EmitterProgress {
    app: AppHandle,
}

impl Progress for EmitterProgress {
    fn report(&self, event: ProgressEvent) {
        let _ = self.app.emit("task-progress", event);
    }
}

/// 通知界面状态已变化
fn touch(app: &AppHandle) {
    let _ = app.emit("state-changed", ());
}

fn core() -> App {
    App::new()
}

/// 版本目录（联网失败时使用缓存）
fn cached_catalog(app: &App, cfg: &Config) -> Option<nvm_rs_shared::catalog::Catalog> {
    nvm_rs_core::catalog::read_cache(&app.paths).or_else(|| app.catalog(cfg, false).ok())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseInfo {
    version: String,
    lts: Option<String>,
    npm: Option<String>,
    date: String,
    security: bool,
    prerelease: bool,
    installed: bool,
    cached: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AliasItem {
    name: String,
    version: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigEntry {
    key: String,
    value: String,
    default_value: String,
    description: String,
    hidden: bool,
    values: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PinDetection {
    source: String,
    requested: String,
}

fn config_entries(cfg: &Config, app: &App) -> Vec<ConfigEntry> {
    nvm_rs_shared::config::config_docs()
        .into_iter()
        .map(|meta| ConfigEntry {
            key: meta.key.to_string(),
            value: cfg.get_str(meta.key, &app.paths).unwrap_or_default(),
            default_value: meta.default.to_string(),
            description: meta.description.to_string(),
            hidden: meta.hidden,
            values: meta.values.iter().map(|v| v.to_string()).collect(),
        })
        .collect()
}

#[tauri::command]
fn get_status() -> Result<nvm_rs_core::activate::Status, String> {
    let app = core();
    Ok(nvm_rs_core::activate::status(&app))
}

#[tauri::command]
fn list_installed() -> Result<Vec<nvm_rs_core::install::InstalledInfo>, String> {
    let app = core();
    let cfg = app.config();
    Ok(nvm_rs_core::install::list_installed(
        &app,
        &cfg,
        cached_catalog(&app, &cfg).as_ref(),
    ))
}

#[tauri::command]
fn list_releases() -> Result<Vec<ReleaseInfo>, String> {
    let app = core();
    let cfg = app.config();
    let catalog = app.catalog(&cfg, true)?;
    let installed = app.installed_versions(&cfg);
    Ok(catalog
        .releases
        .iter()
        .map(|r| ReleaseInfo {
            version: r.version.clone(),
            lts: r.lts.clone(),
            npm: r.npm.clone(),
            date: r.date.clone(),
            security: r.security,
            prerelease: nvm_rs_shared::version::is_unstable(&r.version),
            installed: installed.iter().any(|v| v.eq_ignore_ascii_case(&r.version)),
            cached: nvm_rs_core::install::find_cached_archive(&cfg, &app.paths, &r.version).is_some(),
        })
        .collect())
}

#[tauri::command]
async fn install_versions(
    app: AppHandle,
    versions: Vec<String>,
    force: bool,
    use_cache: bool,
) -> Result<Vec<TaskResult>, String> {
    let handle = app.clone();
    let results = run_blocking(move || {
        let core = core();
        let cfg = core.config();
        let opts = InstallOptions {
            force,
            use_cache: Some(use_cache),
            ..Default::default()
        };
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::install::install_many(&core, &cfg, &versions, &opts, &progress)
    })
    .await?;
    touch(&app);
    Ok(results)
}

#[tauri::command]
async fn uninstall_versions(
    app: AppHandle,
    versions: Vec<String>,
    purge: bool,
) -> Result<Vec<TaskResult>, String> {
    let handle = app.clone();
    let results = run_blocking(move || {
        let core = core();
        let cfg = core.config();
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::install::uninstall_many(&core, &cfg, &versions, purge, &progress)
    })
    .await?;
    touch(&app);
    Ok(results)
}

#[tauri::command]
async fn use_version(
    app: AppHandle,
    spec: String,
    install: bool,
) -> Result<nvm_rs_core::activate::SwitchReport, String> {
    let handle = app.clone();
    let report = run_blocking(move || {
        let core = core();
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::activate::use_version(&core, &spec, install, &progress)
    })
    .await??;
    touch(&app);
    Ok(report)
}

#[tauri::command]
fn set_mode(app: AppHandle, mode: String) -> Result<nvm_rs_core::activate::SwitchReport, String> {
    let parsed = nvm_rs_shared::config::Mode::parse(&mode)
        .ok_or_else(|| format!("未知的运行模式：{mode}"))?;
    let report = nvm_rs_core::activate::set_mode(&core(), parsed)?;
    touch(&app);
    Ok(report)
}

#[tauri::command]
fn set_enabled(app: AppHandle, enabled: bool) -> Result<nvm_rs_core::activate::SwitchReport, String> {
    let report = nvm_rs_core::activate::set_enabled(&core(), enabled)?;
    touch(&app);
    Ok(report)
}

/// 彻底解除接管：清理 PATH、NVM_RS_HOME 和应用列表登记
#[tauri::command]
fn detach(app: AppHandle) -> Result<nvm_rs_core::activate::DetachReport, String> {
    let report = nvm_rs_core::activate::detach(&core())?;
    touch(&app);
    Ok(report)
}

#[tauri::command]
fn list_aliases() -> Result<Vec<AliasItem>, String> {
    let cfg = core().config();
    Ok(cfg
        .aliases
        .iter()
        .map(|(name, version)| AliasItem {
            name: name.clone(),
            version: version.clone(),
        })
        .collect())
}

#[tauri::command]
fn add_alias(name: String, version: String) -> Result<AliasItem, String> {
    let app = core();
    let cfg = app.config();
    nvm_rs_core::alias::add(&app, &cfg, &name, &version)?;
    let updated = app.config();
    let key = name.trim().to_lowercase();
    Ok(AliasItem {
        version: updated.aliases.get(&key).cloned().unwrap_or_default(),
        name: key,
    })
}

#[tauri::command]
fn remove_aliases(names: Vec<String>) -> Result<usize, String> {
    nvm_rs_core::alias::remove(&core(), &names)
}

#[tauri::command]
fn get_config() -> Result<Vec<ConfigEntry>, String> {
    let app = core();
    Ok(config_entries(&app.config(), &app))
}

#[tauri::command]
fn set_config(key: String, value: String) -> Result<Vec<ConfigEntry>, String> {
    let app = core();
    let updated = app.update_config(|c| {
        c.set_str(&key, &value)?;
        Ok(c.clone())
    })?;
    Ok(config_entries(&updated, &app))
}

#[tauri::command]
fn reset_config(key: Option<String>) -> Result<Vec<ConfigEntry>, String> {
    let app = core();
    let updated = app.update_config(|c| match key.as_deref() {
        None => {
            let enabled = c.enabled;
            let active = c.active_version.clone();
            let last = c.last_version.clone();
            let wizard = c.wizard_done;
            let root = c.root.clone();
            *c = Config::default();
            // 恢复默认值不应丢失当前运行状态
            c.enabled = enabled;
            c.active_version = active;
            c.last_version = last;
            c.wizard_done = wizard;
            c.root = root;
            Ok(c.clone())
        }
        Some(key) => {
            c.reset(key)?;
            Ok(c.clone())
        }
    })?;
    Ok(config_entries(&updated, &app))
}

#[tauri::command]
fn config_docs() -> Result<Vec<ConfigEntry>, String> {
    let app = core();
    Ok(config_entries(&app.config(), &app))
}

#[tauri::command]
fn cache_list() -> Result<Vec<nvm_rs_core::install::CachedItem>, String> {
    let app = core();
    Ok(nvm_rs_core::install::cache_list(&app, &app.config()))
}

#[tauri::command]
fn cache_remove(target: String) -> Result<String, String> {
    let app = core();
    nvm_rs_core::install::cache_remove(&app, &app.config(), &target)
}

#[tauri::command]
async fn cache_add(app: AppHandle, versions: Vec<String>) -> Result<Vec<TaskResult>, String> {
    let handle = app.clone();
    let results = run_blocking(move || {
        let core = core();
        let cfg = core.config();
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::install::cache_add(&core, &cfg, &versions, &progress)
    })
    .await?;
    touch(&app);
    Ok(results)
}

#[tauri::command]
async fn run_doctor(app: AppHandle, autofix: bool) -> Result<Vec<nvm_rs_core::doctor::Check>, String> {
    let handle = app.clone();
    let results = run_blocking(move || {
        let core = core();
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::doctor::run(&core, &[], autofix, &progress)
    })
    .await?;
    touch(&app);
    Ok(results)
}

#[tauri::command]
fn get_env_report() -> Result<nvm_rs_core::env_report::EnvReport, String> {
    let app = core();
    Ok(nvm_rs_core::env_report::build(&app, &app.config(), false))
}

#[tauri::command]
fn detect_project(dir: String) -> Result<Option<PinDetection>, String> {
    let app = core();
    Ok(nvm_rs_core::pin::detect(&app, &app.config(), &PathBuf::from(dir)).map(|d| {
        PinDetection {
            source: d.source,
            requested: d.requested,
        }
    }))
}

#[tauri::command]
async fn pin_version(
    app: AppHandle,
    dir: String,
    version: Option<String>,
    file: String,
) -> Result<String, String> {
    let handle = app.clone();
    let message = run_blocking(move || {
        let core = core();
        let cfg = core.config();
        let progress = EmitterProgress { app: handle };
        nvm_rs_core::pin::pin(
            &core,
            &cfg,
            &PathBuf::from(dir),
            version.as_deref(),
            &file,
            false,
            &progress,
        )
    })
    .await??;
    touch(&app);
    Ok(message)
}

/// 弹出系统的文件夹选择框。取消时返回 None
#[tauri::command]
fn pick_directory() -> Result<Option<String>, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BROWSEINFOW};

    let title: Vec<u16> = std::ffi::OsStr::new("选择文件夹")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut display = vec![0u16; 260];
    let mut info = BROWSEINFOW {
        hwndOwner: std::ptr::null_mut(),
        pidlRoot: std::ptr::null_mut(),
        pszDisplayName: display.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        // 只允许选择文件夹，并使用可调整大小的新式对话框
        ulFlags: 0x0001 | 0x0040,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    unsafe {
        let pidl = SHBrowseForFolderW(&mut info);
        if pidl.is_null() {
            return Ok(None);
        }
        let mut path = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
        CoTaskMemFree(pidl as *mut _);
        if ok == 0 {
            return Ok(None);
        }
        let len = path.iter().position(|c| *c == 0).unwrap_or(path.len());
        Ok(Some(String::from_utf16_lossy(&path[..len])))
    }
}

/// 在资源管理器中打开路径
#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err(format!("路径不存在：{path}"));
    }
    std::process::Command::new("explorer.exe")
        .arg(&target)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开 {path}：{e}"))
}

#[tauri::command]
fn repair_environment(app: AppHandle) -> Result<nvm_rs_core::activate::Status, String> {
    let status = nvm_rs_core::activate::repair(&core())?;
    touch(&app);
    Ok(status)
}

#[tauri::command]
fn reshim(app: AppHandle) -> Result<String, String> {
    let core = core();
    let cfg = core.config();
    let count = nvm_rs_core::reshim::run(&core, &cfg, &nvm_rs_core::NoProgress)?;
    touch(&app);
    Ok(format!("已生成 {count} 个命令入口"))
}

#[tauri::command]
async fn check_upgrade() -> Result<Option<nvm_rs_core::upgrade::UpgradeInfo>, String> {
    run_blocking(move || {
        let core = core();
        nvm_rs_core::upgrade::check_and_record(&core)
    })
    .await?
}

#[tauri::command]
fn get_log_tail() -> Result<String, String> {
    let app = core();
    let text = std::fs::read_to_string(app.paths.log_file()).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(400);
    Ok(lines[start..].join("\n"))
}

#[tauri::command]
fn first_run_check() -> Result<nvm_rs_core::official::FirstRunInfo, String> {
    Ok(nvm_rs_core::official::first_run_check(&core()))
}

#[tauri::command]
fn apply_first_run(
    app: AppHandle,
    mode: String,
    root: String,
) -> Result<nvm_rs_core::activate::Status, String> {
    let status = nvm_rs_core::activate::apply_first_run(&core(), &mode, &root)?;
    touch(&app);
    Ok(status)
}

/// 在后台线程执行会阻塞的操作，避免卡住界面
async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|e| format!("后台任务失败：{e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // 首次启动时清理安装中断留下的临时目录
                let core = App::new();
                nvm_rs_core::install::cleanup_staging(&core, &core.config());
                let _ = &handle;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            list_installed,
            list_releases,
            install_versions,
            uninstall_versions,
            use_version,
            set_mode,
            set_enabled,
            detach,
            list_aliases,
            add_alias,
            remove_aliases,
            get_config,
            set_config,
            reset_config,
            config_docs,
            cache_list,
            cache_remove,
            cache_add,
            run_doctor,
            get_env_report,
            detect_project,
            pin_version,
            pick_directory,
            open_path,
            repair_environment,
            reshim,
            check_upgrade,
            get_log_tail,
            first_run_check,
            apply_first_run,
        ])
        .run(tauri::generate_context!())
        .expect("图形界面启动失败");
}
