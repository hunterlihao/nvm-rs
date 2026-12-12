//! 包装程序目录（.shim）的重建：为 node、包管理器和全局命令行工具生成入口。

use std::path::{Path, PathBuf};

use nvm_rs_shared::config::Mode;
use nvm_rs_shared::link::link_or_copy;
use nvm_rs_shared::trust::{self};

use crate::app::App;
use nvm_rs_shared::config::Config;
use crate::{Progress, TaskResult};

/// 始终提供入口的包管理器
pub const ALWAYS_ON: &[&str] = &["npm", "npx", "yarn", "yarnpkg", "pnpm"];

/// 找到随程序发布的包装程序文件。发布包中位于 `.bin`，开发构建中与可执行文件同目录
fn canonical_shim(app: &App, name: &str) -> Option<PathBuf> {
    let in_bin = app.paths.bin().join(name);
    if in_bin.is_file() {
        return Some(in_bin);
    }
    let sibling = crate::pm::exe_dir().map(|d| d.join(name))?;
    if sibling.is_file() && sibling != in_bin {
        let _ = std::fs::create_dir_all(app.paths.bin());
        let _ = std::fs::copy(&sibling, &in_bin);
        return Some(in_bin);
    }
    None
}

/// 确保两个包装程序的原始文件就位
pub fn ensure_canonical(app: &App) -> Result<(), String> {
    std::fs::create_dir_all(app.paths.bin()).map_err(|e| format!("无法创建 {}：{e}", app.paths.bin().display()))?;
    for name in ["node.exe", "proxy.exe"] {
        if canonical_shim(app, name).is_none() {
            return Err(format!(
                "找不到包装程序文件 {name}。请确认它位于 {} 或与 nvm-rs.exe 同一目录",
                app.paths.bin().display()
            ));
        }
    }
    Ok(())
}

/// 把 `name.exe` 指向对应的包装程序
fn link_shim(app: &App, name: &str, canonical: &Path) -> Result<(), String> {
    let dest = app.paths.shim_dir().join(format!("{name}.exe"));
    link_or_copy(canonical, &dest).map_err(|e| format!("创建 {} 失败：{e}", dest.display()))
}

/// 扫描目录中的启动器，返回命令名称
fn launchers_in(dir: &Path, result: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let Some((stem, ext)) = name.rsplit_once('.') else {
            continue;
        };
        if matches!(ext.to_lowercase().as_str(), "cmd" | "bat" | "exe")
            && !stem.is_empty()
            && !stem.eq_ignore_ascii_case("node")
            && !stem.eq_ignore_ascii_case("npm")
            && !stem.eq_ignore_ascii_case("npx")
            && !stem.eq_ignore_ascii_case("corepack")
        {
            result.push(stem.to_string());
        }
    }
}

/// 当前默认版本目录中已安装的全局命令
pub fn global_commands(app: &App, cfg: &Config) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if cfg.active_version.is_empty() {
        return names;
    }
    let dir = app.version_dir(cfg, &cfg.active_version);
    launchers_in(&dir, &mut names);
    for var in ["PNPM_HOME"] {
        if let Ok(home) = std::env::var(var) {
            let bin = PathBuf::from(&home).join("bin");
            launchers_in(&bin, &mut names);
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        launchers_in(&PathBuf::from(local).join("Yarn").join("bin"), &mut names);
    }
    names.sort();
    names.dedup();
    names
}

/// 重建包装程序目录。返回生成的入口数量
pub fn run(app: &App, cfg: &Config, progress: &dyn Progress) -> Result<usize, String> {
    ensure_canonical(app)?;
    std::fs::create_dir_all(app.paths.shim_dir())
        .map_err(|e| format!("无法创建 {}：{e}", app.paths.shim_dir().display()))?;
    let node = app.paths.node_shim();
    let proxy = app.paths.proxy_shim();

    // 清掉旧入口。它们都是 .bin 中两个文件的硬链接或副本
    let stale: Vec<PathBuf> = std::fs::read_dir(app.paths.shim_dir())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    for path in stale {
        let _ = std::fs::remove_file(path);
    }

    let mut names: Vec<String> = ALWAYS_ON.iter().map(|s| s.to_string()).collect();
    names.push("corepack".to_string());
    if !cfg.active_version.is_empty() {
        let dir = app.version_dir(cfg, &cfg.active_version);
        let mut present = Vec::new();
        launchers_in(&dir, &mut present);
        // vlt 等只有在版本目录中存在启动器时才提供入口
        for candidate in ["vlt", "bun", "bunx"] {
            if present.iter().any(|n| n.eq_ignore_ascii_case(candidate)) {
                names.push(candidate.to_string());
            }
        }
        for name in global_commands(app, cfg) {
            names.push(name);
        }
        names.extend(present);
    }
    names.sort();
    names.dedup();

    let mut count = 0;
    for name in &names {
        link_shim(app, name, &proxy)?;
        count += 1;
    }
    link_shim(app, "node", &node)?;
    count += 1;
    progress.report(crate::ProgressEvent {
        id: "reshim".to_string(),
        kind: "reshim".to_string(),
        version: cfg.active_version.clone(),
        phase: "重建入口".to_string(),
        percent: 100.0,
        message: format!("已生成 {count} 个命令入口"),
    });

    // 记录包管理器入口脚本的哈希，运行时据此发现被篡改的脚本
    if !cfg.active_version.is_empty() {
        let dir = app.version_dir(cfg, &cfg.active_version);
        let mut store = trust::load_store(&app.paths);
        let npm = dir.join("node_modules").join("npm").join("bin");
        let corepack = dir.join("node_modules").join("corepack").join("dist");
        for script in [
            dir.join("npm.cmd"),
            dir.join("npx.cmd"),
            dir.join("corepack.cmd"),
            npm.join("npm-cli.js"),
            npm.join("npx-cli.js"),
            corepack.join("corepack.js"),
        ] {
            if script.is_file() {
                trust::remember_script(&mut store, &script);
            }
        }
        let _ = trust::save_store(&app.paths, &store);
    }
    Ok(count)
}

/// 判断包装程序目录是否与当前状态一致
pub fn is_current(app: &App, cfg: &Config) -> bool {
    let node = app.paths.shim_dir().join("node.exe");
    if !node.is_file() {
        return false;
    }
    if cfg.mode == Mode::Link {
        return true;
    }
    let mut names: Vec<String> = ALWAYS_ON.iter().map(|s| s.to_string()).collect();
    names.extend(global_commands(app, cfg));
    names.dedup();
    names
        .iter()
        .all(|n| app.paths.shim_dir().join(format!("{n}.exe")).is_file())
}

/// 对应命令行的 `reshim` 子命令
pub fn reshim_command(app: &App, progress: &dyn Progress) -> TaskResult {
    let cfg = app.config();
    match run(app, &cfg, progress) {
        Ok(n) => TaskResult::ok("reshim", format!("已生成 {n} 个命令入口")),
        Err(e) => TaskResult::fail("reshim", e),
    }
}

/// 重建入口并返回结果文本
pub fn describe(app: &App) -> String {
    let cfg = app.config();
    match run(app, &cfg, &crate::NoProgress) {
        Ok(n) => format!("已生成 {n} 个命令入口"),
        Err(e) => e,
    }
}
