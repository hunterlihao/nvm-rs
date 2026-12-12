//! 全局 npm 模块的安装、复制，以及包管理器与 Node 版本的匹配检查。

use std::path::{Path, PathBuf};

use nvm_rs_shared::config::Config;

use crate::app::App;
use crate::Progress;

/// 列出某个版本中安装的全局模块（不包括随 Node 附带的包）
pub fn list_global_modules(app: &App, cfg: &Config, version: &str) -> Vec<String> {
    let dir = app
        .version_dir(cfg, version)
        .join("node_modules");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| {
                    n != "npm"
                        && n != "corepack"
                        && !n.starts_with('.')
                        && n != "node_modules"
                        && n != "semver"
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// 把 `source` 版本的全局模块复制到 `target` 版本，返回复制的数量
pub fn copy_modules(app: &App, cfg: &Config, source: &str, target: &str) -> Result<usize, String> {
    let modules = list_global_modules(app, cfg, source);
    if modules.is_empty() {
        return Ok(0);
    }
    let from = app.version_dir(cfg, source);
    let to = app.version_dir(cfg, target);
    for name in &modules {
        let src = from.join("node_modules").join(name);
        let dst = to.join("node_modules").join(name);
        nvm_rs_shared::link::copy_dir(&src, &dst).map_err(|e| format!("复制 {name} 失败：{e}"))?;
        // 同时复制模块的启动器，例如 tsc.cmd
        if let Ok(entries) = std::fs::read_dir(&from) {
            for entry in entries.flatten() {
                let file = entry.file_name().to_string_lossy().to_string();
                if entry.path().is_file() && file.starts_with(name.as_str()) {
                    let _ = std::fs::copy(entry.path(), to.join(&file));
                }
            }
        }
    }
    Ok(modules.len())
}

/// 按 `source` 版本的全局模块列表，为 `target` 版本重新安装这些模块
pub fn install_modules_from(
    app: &App,
    cfg: &Config,
    source: &str,
    target: &str,
    progress: &dyn Progress,
    task_id: &str,
) -> Result<usize, String> {
    let modules = list_global_modules(app, cfg, source);
    install_modules(app, cfg, target, &modules, progress, task_id)
}

/// 用 npm 为 `version` 安装全局模块
pub fn install_modules(
    app: &App,
    cfg: &Config,
    version: &str,
    modules: &[String],
    progress: &dyn Progress,
    task_id: &str,
) -> Result<usize, String> {
    if modules.is_empty() {
        return Ok(0);
    }
    let dir = app.version_dir(cfg, version);
    let npm_cli = dir.join("node_modules").join("npm").join("bin").join("npm-cli.js");
    if !npm_cli.exists() {
        return Err("这个版本中没有找到 npm".to_string());
    }
    let mut failures = Vec::new();
    for (index, module) in modules.iter().enumerate() {
        progress.report(crate::ProgressEvent {
            id: task_id.to_string(),
            kind: "install".to_string(),
            version: version.to_string(),
            phase: "安装全局模块".to_string(),
            percent: index as f32 / modules.len() as f32 * 100.0,
            message: format!("正在安装 {module}"),
        });
        let output = std::process::Command::new(dir.join("node.exe"))
            .arg(&npm_cli)
            .args(["install", "-g", "--prefix"])
            .arg(&dir)
            .arg(module)
            .current_dir(&dir)
            .env("npm_config_prefix", &dir)
            .output();
        match output {
            Ok(out) if out.status.success() => {}
            Ok(out) => failures.push(format!(
                "{module}：{}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => failures.push(format!("{module}：{e}")),
        }
    }
    if failures.is_empty() {
        Ok(modules.len())
    } else {
        Err(format!("以下模块安装失败：{}", failures.join("；")))
    }
}

/// 检查随版本安装的包管理器是否支持当前的 Node 版本。
/// 返回第一条不匹配的说明
pub fn check_mismatch(dir: &Path) -> Option<String> {
    nvm_rs_shared::shim::check_mismatch(dir)
}

/// 读取 node.exe 的版本资源
pub fn node_version(dir: &Path) -> Option<String> {
    nvm_rs_shared::trust::file_version(&dir.join("node.exe"))
}

/// 可执行文件所在目录，用于查找随程序发布的包装程序
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(nvm_rs_shared::paths::strip_verbatim))
}
