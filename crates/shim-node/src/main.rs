//! node 包装程序：按配置选择 Node 版本，校验后启动真正的 node.exe。

use std::ffi::OsString;
use std::process::Command;

use nvm_rs_shared::shim;
use nvm_rs_shared::VERSION;

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let parsed = shim::parse_args(args);
    if parsed.print_version {
        println!("nvm-rs node 包装程序 {VERSION}");
        return;
    }
    let (cfg, paths, resolution) = shim::prepare(parsed.override_spec.as_deref());
    shim::self_check(&paths.node_shim());

    if parsed.which {
        shim::print_which(&resolution);
    }
    if cfg.log_executions {
        shim::log_execution(&format!("执行 node，版本 {}", resolution.version));
    }

    let mut command = Command::new(resolution.node_dir.join("node.exe"));
    command
        .args(shim::security_args(&cfg, &resolution.version))
        .args(&parsed.rest);
    match command.status() {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(e) => shim::fail(&format!("无法启动 node.exe：{e}")),
    }
}
