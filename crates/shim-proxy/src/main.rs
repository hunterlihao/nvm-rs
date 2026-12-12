//! proxy 包装程序：按被调用时的文件名，找到对应的包管理器或全局命令并启动。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use nvm_rs_shared::config::{Config, MismatchAction, UntrustedAction};
use nvm_rs_shared::paths::Paths;
use nvm_rs_shared::shim::{self};
use nvm_rs_shared::trust::{self};
use nvm_rs_shared::VERSION;

/// 要启动的目标
enum Target {
    /// 用 node.exe 运行一个脚本
    Script(PathBuf),
    /// 直接运行的可执行文件
    Exe(PathBuf),
    /// 通过 cmd.exe 运行的启动器
    Cmd(PathBuf),
}

fn invoked_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .unwrap_or_else(|| "proxy".to_string())
}

/// 随 Node 附带的包管理器及其脚本入口
fn bundled_script(name: &str) -> Option<&'static str> {
    match name {
        "npm" => Some("npm/bin/npm-cli.js"),
        "npx" => Some("npm/bin/npx-cli.js"),
        "corepack" => Some("corepack/dist/corepack.js"),
        _ => None,
    }
}

/// 在版本目录及其附加目录中查找命令
fn find_target(name: &str, dir: &Path) -> Option<(Target, Option<PathBuf>)> {
    if let Some(rel) = bundled_script(name) {
        let js = dir.join("node_modules").join(rel);
        if js.is_file() {
            return Some((Target::Script(js.clone()), Some(js)));
        }
        return None;
    }
    let exe = dir.join(format!("{name}.exe"));
    if exe.is_file() {
        return Some((Target::Exe(exe), None));
    }
    for ext in ["cmd", "bat"] {
        let launcher = dir.join(format!("{name}.{ext}"));
        if !launcher.is_file() {
            continue;
        }
        // npm 生成的 .cmd 会用 node 运行某个脚本，优先直接运行脚本而不是经过 cmd.exe
        if ext == "cmd" {
            if let Ok(text) = std::fs::read_to_string(&launcher) {
                if let Some(script) = shim::script_from_cmd(&text) {
                    let script = script.replace("%~dp0", "").replace("%dp0%", "");
                    let js = dir.join(script);
                    if js.is_file() {
                        return Some((Target::Script(js.clone()), Some(js)));
                    }
                }
            }
        }
        return Some((Target::Cmd(launcher), None));
    }

    // pnpm 和 Yarn Classic 把启动器放在单独的目录
    let mut extra = Vec::new();
    if let Ok(home) = std::env::var("PNPM_HOME") {
        extra.push(PathBuf::from(home).join("bin"));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        extra.push(PathBuf::from(local).join("Yarn").join("bin"));
    }
    for base in extra {
        for ext in ["exe", "cmd", "bat"] {
            let candidate = base.join(format!("{name}.{ext}"));
            if candidate.is_file() {
                return Some((
                    if ext == "exe" {
                        Target::Exe(candidate)
                    } else {
                        Target::Cmd(candidate)
                    },
                    None,
                ));
            }
        }
    }
    None
}

fn script_key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

/// 检查入口脚本是否可信。全局工具自更新后，按配置决定是否继续运行
fn script_trusted(cfg: &Config, paths: &Paths, name: &str, script: &Path) -> bool {
    let mut store = trust::load_store(paths);
    let known = store.scripts.contains_key(&script_key(script));
    if trust::script_unchanged(&store, script) {
        return true;
    }
    if !known {
        // 首次见到这个入口，记录下来并信任
        trust::remember_script(&mut store, script);
        let _ = trust::save_store(paths, &store);
        return true;
    }
    // 已记录但内容发生变化
    let bundled = Config::bundled_trusted_modules().contains(&name);
    if bundled {
        shim::fail(&format!(
            "NVMRS4306：{} 的入口脚本在安装后被修改，已拒绝运行。请重新安装该版本，或执行 nvm-rs reshim",
            name
        ));
    }
    let allowed = if cfg.is_module_trusted(name) {
        true
    } else {
        match cfg.untrusted_module_handler_action {
            UntrustedAction::Allow => true,
            UntrustedAction::Prompt => shim::confirm(&format!(
                "全局命令 {name} 的文件在安装后被修改，来源是 {}。是否信任并继续运行？(Y/N)",
                script.display()
            )),
            UntrustedAction::Deny => false,
        }
    };
    if allowed {
        trust::remember_script(&mut store, script);
        let _ = trust::save_store(paths, &store);
    }
    allowed
}

/// 用户或项目是否已经配置了 npm 镜像
fn registry_configured() -> bool {
    let mut files = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        files.push(PathBuf::from(profile).join(".npmrc"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        files.push(cwd.join(".npmrc"));
    }
    files.iter().any(|file| {
        std::fs::read_to_string(file)
            .map(|text| text.lines().any(|l| l.trim_start().starts_with("registry")))
            .unwrap_or(false)
    })
}

/// 为 cmd.exe 准备单个参数
fn cmd_quote(arg: &OsString) -> String {
    let text = arg.to_string_lossy();
    if text.is_empty() || text.contains([' ', '\t', '"', '&', '|', '<', '>']) {
        format!("\"{}\"", text.replace('"', "\\\""))
    } else {
        text.to_string()
    }
}

fn main() {
    let name = invoked_name();
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let parsed = shim::parse_args(args);
    if parsed.print_version {
        println!("nvm-rs proxy 包装程序 {VERSION}");
        return;
    }
    let (cfg, paths, resolution) = shim::prepare(parsed.override_spec.as_deref());
    shim::self_check(&paths.proxy_shim());

    if parsed.which {
        shim::print_which(&resolution);
    }
    let dir = resolution.node_dir.clone();
    if cfg.pm_mismatch_action != MismatchAction::Ignore {
        if let Some(message) = shim::check_mismatch(&dir) {
            if cfg.pm_mismatch_action == MismatchAction::Error {
                shim::fail(&format!("包管理器与 Node 版本不匹配：{message}"));
            }
            eprintln!("警告：包管理器与 Node 版本不匹配：{message}");
        }
    }

    let Some((target, script)) = find_target(&name, &dir) else {
        let hint = if name == "corepack" {
            "当前 Node.js 版本中没有 corepack"
        } else {
            "请确认它已经通过 npm install -g 安装"
        };
        shim::fail(&format!("没有找到命令 {name}，{hint}"));
    };
    if let Some(script) = &script {
        if !script_trusted(&cfg, &paths, &name, script) {
            shim::fail(&format!(
                "NVMRS4406：全局命令 {name} 的文件在安装后被修改，且未获得信任。可以执行 nvm-rs reshim 重新记录"
            ));
        }
    }
    if cfg.log_executions {
        shim::log_execution(&format!("执行 {name}，版本 {}", resolution.version));
    }

    let mut command = match &target {
        Target::Script(script) => {
            let mut c = Command::new(dir.join("node.exe"));
            c.arg(script);
            c
        }
        Target::Exe(exe) => Command::new(exe),
        Target::Cmd(launcher) => {
            // cmd.exe /s /c 后面必须是一整条命令行
            let mut line = format!("\"{}\"", launcher.display());
            for arg in &parsed.rest {
                line.push(' ');
                line.push_str(&cmd_quote(arg));
            }
            let mut c = Command::new("cmd.exe");
            c.arg("/d").arg("/s").arg("/c").arg(line);
            c
        }
    };
    if !matches!(target, Target::Cmd(_)) {
        command.args(&parsed.rest);
    }

    // 全局模块安装到各自的版本目录；镜像只作为未配置时的后备
    if matches!(name.as_str(), "npm" | "npx") && std::env::var_os("npm_config_prefix").is_none() {
        command.env("npm_config_prefix", &dir);
    }
    if matches!(name.as_str(), "npm" | "npx" | "yarn" | "yarnpkg" | "pnpm")
        && std::env::var_os("npm_config_registry").is_none()
        && !registry_configured()
    {
        if let Some(mirror) = cfg.npm_mirror.first() {
            command.env("npm_config_registry", mirror);
        }
    }
    let options = shim::security_node_options(&cfg, &resolution.version);
    if !options.is_empty()
        && matches!(name.as_str(), "npm" | "npx" | "pnpm")
        && std::env::var_os("npm_config_node_options").is_none()
    {
        command.env("npm_config_node_options", options);
    }

    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => shim::fail(&format!("无法启动 {name}：{e}")),
    }
}
