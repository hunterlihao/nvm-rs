//! nvm-rs 命令行。所有输出使用简体中文。

use std::io::Write;

use clap::{Parser, Subcommand};
use nvm_rs_core::install::{InstallOptions, InstalledInfo};
use nvm_rs_core::{App, Progress, ProgressEvent, TaskResult};
use nvm_rs_shared::config::Config;

#[derive(Parser)]
#[command(
    name = "nvm-rs",
    version,
    about = "NVM-RS：Node.js 版本管理器",
    disable_help_subcommand = true,
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 安装一个或多个 Node.js 版本。不带参数时安装最新稳定版
    Install {
        /// 版本写法，例如 24、24.1、24.1.0、latest、lts、lts/iron、lts/-1
        #[arg(value_name = "版本")]
        versions: Vec<String>,
        /// 已安装时重新安装
        #[arg(long)]
        force: bool,
        /// 把下载的安装包保留到缓存
        #[arg(long)]
        cache: bool,
        /// 不使用也不写入缓存
        #[arg(long)]
        no_cache: bool,
        /// 从该版本复制全局模块
        #[arg(long, value_name = "版本")]
        copy_from: Option<String>,
        /// 按该版本的全局模块列表安装
        #[arg(long, value_name = "版本")]
        from: Option<String>,
        /// 放宽网络时限（设为默认值的三倍）
        #[arg(long)]
        relax_deadlines: bool,
        /// 获取版本目录的时限，单位毫秒
        #[arg(long, value_name = "毫秒")]
        timeout_catalog_ms: Option<u64>,
        /// 单个镜像的时限，单位毫秒
        #[arg(long, value_name = "毫秒")]
        timeout_catalog_mirror_ms: Option<u64>,
        /// 下载的时限，单位毫秒
        #[arg(long, value_name = "毫秒")]
        timeout_download_ms: Option<u64>,
    },
    /// 卸载一个或多个 Node.js 版本
    Uninstall {
        #[arg(value_name = "版本", required = true)]
        versions: Vec<String>,
        /// 同时删除对应的下载缓存
        #[arg(long)]
        purge: bool,
    },
    /// 切换默认版本，或切换运行模式（use shim、use link）
    Use {
        /// 版本写法，或 lts、latest、last、shim、link
        #[arg(value_name = "版本")]
        version: String,
        /// 版本未安装时自动安装
        #[arg(long, short)]
        install: bool,
        /// 版本未安装时报错而不是安装
        #[arg(long, short)]
        no_install: bool,
        /// 只在已安装的版本中选择
        #[arg(long, short)]
        local: bool,
    },
    /// 把 Node 版本写入项目文件
    Pin {
        /// 版本写法，省略时使用当前默认版本
        #[arg(value_name = "版本")]
        version: Option<String>,
        /// 写入的文件，默认为 .nvmrc
        #[arg(long, short, value_name = "文件", default_value_t = String::new())]
        file: String,
        /// 版本未安装时自动安装
        #[arg(long, short)]
        install: bool,
        /// 不自动安装
        #[arg(long, short)]
        no_install: bool,
    },
    /// 列出已安装、可下载或已缓存的版本
    List {
        #[command(subcommand)]
        kind: Option<ListKind>,
        /// 以 JSON 格式输出
        #[arg(long, global = true)]
        json: bool,
        /// 最多显示多少条
        #[arg(long, default_value_t = 400, global = true)]
        limit: usize,
    },
    /// 管理版本别名
    Alias {
        #[command(subcommand)]
        action: AliasAction,
    },
    /// 显示当前默认版本
    Default {
        #[arg(long)]
        json: bool,
    },
    /// 显示当前默认版本
    #[command(hide = true)]
    Current {
        #[arg(long)]
        json: bool,
    },
    /// 显示环境信息
    Env {
        #[arg(long)]
        json: bool,
        /// 是否联网测试镜像
        #[arg(long)]
        online: bool,
    },
    /// 管理下载缓存
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// 查看和修改配置
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    /// 启用 Node 版本管理
    On,
    /// 暂停 Node 版本管理
    Off,
    /// 彻底解除 nvm-rs 对系统的接管（移除 PATH 和环境变量），之后可直接删除程序目录
    #[command(alias = "unmanage")]
    Detach,
    /// 检查并修复常见问题
    Doctor {
        /// 只运行指定的检查项
        #[arg(value_name = "检查项")]
        checks: Vec<String>,
        /// 自动修复可以修复的问题
        #[arg(long)]
        autofix: bool,
        /// 列出全部检查项
        #[arg(long)]
        list: bool,
        /// 以 JSON 格式输出
        #[arg(long)]
        json: bool,
    },
    /// 重建命令入口
    Reshim,
    /// 检查 nvm-rs 更新
    Upgrade {
        /// 只检查，不升级
        #[arg(long)]
        check: bool,
    },
    /// 列出可下载的版本
    #[command(hide = true)]
    ListRemote,
    /// 打开图形界面
    Gui,
}

#[derive(Subcommand)]
enum ListKind {
    /// 已安装的版本（默认）
    #[command(alias = "ls")]
    Installed,
    /// 可下载的版本
    #[command(alias = "available")]
    Releases,
    /// 缓存中的版本
    Cached,
}

#[derive(Subcommand)]
enum AliasAction {
    /// 添加或更新别名
    Add {
        #[arg(value_name = "名称")]
        name: String,
        #[arg(value_name = "版本")]
        version: String,
    },
    /// 列出全部别名
    #[command(alias = "ls")]
    List,
    /// 删除别名
    #[command(alias = "rm")]
    Remove {
        #[arg(value_name = "名称", required = true)]
        names: Vec<String>,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// 预先下载安装包到缓存
    Add {
        #[arg(value_name = "版本", required = true)]
        versions: Vec<String>,
    },
    /// 列出缓存内容
    #[command(alias = "ls")]
    List,
    /// 删除缓存。目标为 all、metadata 或版本号
    #[command(alias = "rm")]
    Remove {
        #[arg(value_name = "目标")]
        target: String,
    },
}

#[derive(Subcommand)]
enum ConfigAction {
    /// 列出全部配置
    #[command(alias = "ls")]
    List,
    /// 读取配置值
    Get {
        #[arg(value_name = "配置项", required = true)]
        names: Vec<String>,
    },
    /// 设置配置值，格式为 配置项=值
    Set {
        #[arg(value_name = "配置项=值", required = true)]
        pairs: Vec<String>,
    },
    /// 恢复默认值。不带参数时恢复全部
    #[command(alias = "rm")]
    Reset {
        #[arg(value_name = "配置项")]
        target: Option<String>,
    },
    /// 查看全部配置项的说明
    Docs,
}

/// 在终端显示进度
struct TerminalProgress;

impl Progress for TerminalProgress {
    fn report(&self, event: ProgressEvent) {
        if event.kind == "install" && event.phase == "下载" {
            let _ = write!(std::io::stderr(), "\r  {}：{} {:>5.1}%   ", event.version, event.phase, event.percent);
            let _ = std::io::stderr().flush();
        } else if event.version.is_empty() {
            let _ = writeln!(std::io::stderr(), "\r  {}", event.message);
        } else {
            let _ = writeln!(std::io::stderr(), "\r  {}：{} {}", event.version, event.phase, event.message);
        }
    }
}

fn print_results(results: &[TaskResult]) -> i32 {
    let mut failed = false;
    for r in results {
        if r.ok {
            println!("  {} {}", if r.version.is_empty() { "-" } else { r.version.as_str() }, r.message);
        } else {
            failed = true;
            println!("  {} 失败：{}", if r.version.is_empty() { "-" } else { r.version.as_str() }, r.message);
        }
    }
    if failed {
        1
    } else {
        0
    }
}

fn emit_json(value: &impl serde::Serialize) {
    match serde_json::to_string_pretty(value) {
        Ok(text) => println!("{text}"),
        Err(e) => eprintln!("无法生成 JSON：{e}"),
    }
}

fn line_installed(app: &App, cfg: &Config) -> Vec<InstalledInfo> {
    let catalog = nvm_rs_core::catalog::read_cache(&app.paths);
    nvm_rs_core::install::list_installed(app, cfg, catalog.as_ref())
}

fn print_installed(list: &[InstalledInfo]) {
    if list.is_empty() {
        println!("还没有安装任何版本。使用 nvm-rs install lts 安装最新长期支持版");
        return;
    }
    for item in list {
        let marker = if item.active { "*" } else { " " };
        let mut tags = Vec::new();
        if item.active {
            tags.push("默认".to_string());
        }
        if let Some(lts) = &item.lts {
            tags.push(format!("LTS {lts}"));
        }
        let npm = item.npm.as_deref().map(|n| format!("npm {n}")).unwrap_or_default();
        println!(
            "{marker} {:<10} {:<18} {}",
            item.version,
            if tags.is_empty() { String::new() } else { format!("({})", tags.join("，")) },
            npm
        );
    }
}

fn print_releases(app: &App, cfg: &Config, limit: usize) -> Result<(), String> {
    let catalog = app.catalog(cfg, true)?;
    let installed = app.installed_versions(cfg);
    println!("{:<12} {:<10} {:<10} {:<12} {}", "版本", "LTS", "npm", "发布日期", "状态");
    for r in catalog.releases.iter().take(limit) {
        let status = if installed.iter().any(|v| v.eq_ignore_ascii_case(&r.version)) {
            "已安装"
        } else if nvm_rs_core::install::find_cached_archive(cfg, &app.paths, &r.version).is_some() {
            "已缓存"
        } else {
            ""
        };
        println!(
            "{:<12} {:<10} {:<10} {:<12} {}",
            r.version,
            r.lts.as_deref().unwrap_or(""),
            r.npm.as_deref().unwrap_or(""),
            r.date,
            status
        );
    }
    Ok(())
}

fn apply_timeouts(cfg: &mut Config, relax: bool, catalog: Option<u64>, mirror: Option<u64>, download: Option<u64>) {
    if relax {
        cfg.timeout_catalog_ms *= 3;
        cfg.timeout_catalog_mirror_ms *= 3;
        cfg.timeout_reachability_ms *= 3;
        cfg.timeout_download_ms *= 3;
    }
    if let Some(v) = catalog {
        cfg.timeout_catalog_ms = v;
    }
    if let Some(v) = mirror {
        cfg.timeout_catalog_mirror_ms = v;
    }
    if let Some(v) = download {
        cfg.timeout_download_ms = v;
    }
}

fn main() {
    let cli = Cli::parse();
    let code = run(cli);
    std::process::exit(code);
}

fn run(cli: Cli) -> i32 {
    let app = App::new();
    match cli.command {
        Commands::Install {
            versions,
            force,
            cache,
            no_cache,
            copy_from,
            from,
            relax_deadlines,
            timeout_catalog_ms,
            timeout_catalog_mirror_ms,
            timeout_download_ms,
        } => {
            let _guard = match app.lock() {
                Ok(g) => g,
                Err(e) => return fail(&e),
            };
            let mut cfg = app.config();
            apply_timeouts(&mut cfg, relax_deadlines, timeout_catalog_ms, timeout_catalog_mirror_ms, timeout_download_ms);
            let versions = if versions.is_empty() { vec!["latest".to_string()] } else { versions };
            let opts = InstallOptions {
                force,
                use_cache: if cache { Some(true) } else if no_cache { Some(false) } else { None },
                copy_from,
                from,
            };
            let results = nvm_rs_core::install::install_many(&app, &cfg, &versions, &opts, &TerminalProgress);
            print_results(&results)
        }
        Commands::Uninstall { versions, purge } => {
            let _guard = match app.lock() {
                Ok(g) => g,
                Err(e) => return fail(&e),
            };
            let cfg = app.config();
            let results = nvm_rs_core::install::uninstall_many(&app, &cfg, &versions, purge, &TerminalProgress);
            print_results(&results)
        }
        Commands::Use {
            version,
            install,
            no_install,
            local,
        } => {
            // 加锁在 use_version 内部完成
            let _ = local;
            match nvm_rs_core::activate::use_version(&app, &version, install && !no_install, &TerminalProgress) {
                Ok(report) => {
                    println!("{}", report.message);
                    if let Some(w) = report.warning {
                        println!("警告：{w}");
                    }
                    0
                }
                Err(e) => fail(&e),
            }
        }
        Commands::Pin {
            version,
            file,
            install,
            no_install,
        } => {
            let cfg = app.config();
            let dir = std::env::current_dir().unwrap_or_else(|_| ".".into());
            match nvm_rs_core::pin::pin(&app, &cfg, &dir, version.as_deref(), &file, install && !no_install, &TerminalProgress) {
                Ok(message) => {
                    println!("{message}");
                    0
                }
                Err(e) => fail(&e),
            }
        }
        Commands::List { kind, json, limit } => {
            let cfg = app.config();
            let kind = kind.unwrap_or(ListKind::Installed);
            match kind {
                ListKind::Installed => {
                    let list = line_installed(&app, &cfg);
                    if json {
                        emit_json(&list);
                    } else {
                        print_installed(&list);
                    }
                    0
                }
                ListKind::Releases => match print_releases(&app, &cfg, limit) {
                    Ok(()) => 0,
                    Err(e) => fail(&e),
                },
                ListKind::Cached => {
                    let items = nvm_rs_core::install::cache_list(&app, &cfg);
                    for item in &items {
                        println!(
                            "{:<10} {:<40} {}",
                            item.version.as_deref().unwrap_or("-"),
                            item.file,
                            nvm_rs_core::install::bytes_text(item.size_bytes)
                        );
                    }
                    if items.is_empty() {
                        println!("缓存为空");
                    }
                    0
                }
            }
        }
        Commands::Alias { action } => {
            let cfg = app.config();
            match action {
                AliasAction::Add { name, version } => match nvm_rs_core::alias::add(&app, &cfg, &name, &version) {
                    Ok(message) => {
                        println!("{message}");
                        0
                    }
                    Err(e) => fail(&e),
                },
                AliasAction::List => {
                    if cfg.aliases.is_empty() {
                        println!("没有别名");
                    }
                    for (name, version) in &cfg.aliases {
                        println!("{name} -> {version}");
                    }
                    0
                }
                AliasAction::Remove { names } => {
                    let removed = match nvm_rs_core::alias::remove(&app, &names) {
                        Ok(n) => n,
                        Err(e) => return fail(&e),
                    };
                    println!("已删除 {removed} 个别名");
                    0
                }
            }
        }
        Commands::Default { json } | Commands::Current { json } => {
            let cfg = app.config();
            if json {
                emit_json(&serde_json::json!({
                    "default": nvm_rs_shared::version::canonical(&cfg.active_version),
                    "last": nvm_rs_shared::version::canonical(&cfg.last_version),
                }));
            } else {
                println!("默认版本：{}", nvm_rs_shared::version::canonical(&cfg.active_version));
                println!("上一个版本：{}", nvm_rs_shared::version::canonical(&cfg.last_version));
            }
            0
        }
        Commands::Env { json, online } => {
            let cfg = app.config();
            let report = nvm_rs_core::env_report::build(&app, &cfg, online);
            print_report(&report, json);
            0
        }
        Commands::Cache { action } => {
            let cfg = app.config();
            match action {
                CacheAction::Add { versions } => {
                    let results = nvm_rs_core::install::cache_add(&app, &cfg, &versions, &TerminalProgress);
                    print_results(&results)
                }
                CacheAction::List => {
                    for item in nvm_rs_core::install::cache_list(&app, &cfg) {
                        println!(
                            "{:<10} {:<40} {}",
                            item.version.as_deref().unwrap_or("-"),
                            item.file,
                            nvm_rs_core::install::bytes_text(item.size_bytes)
                        );
                    }
                    0
                }
                CacheAction::Remove { target } => match nvm_rs_core::install::cache_remove(&app, &cfg, &target) {
                    Ok(message) => {
                        println!("{message}");
                        0
                    }
                    Err(e) => fail(&e),
                },
            }
        }
        Commands::Config { action } => {
            let cfg = app.config();
            match action {
                ConfigAction::List => {
                    for meta in nvm_rs_shared::config::config_docs() {
                        let value = cfg.get_str(meta.key, &app.paths).unwrap_or_default();
                        println!("{:<36} {}", meta.key, value);
                    }
                    0
                }
                ConfigAction::Get { names } => {
                    for name in names {
                        match cfg.get_str(&name, &app.paths) {
                            Some(value) => println!("{name} = {value}"),
                            None => return fail(&format!("未知的配置项：{name}")),
                        }
                    }
                    0
                }
                ConfigAction::Set { pairs } => {
                    let mut cfg = app.config();
                    for pair in &pairs {
                        let Some((key, value)) = pair.split_once('=') else {
                            return fail(&format!("格式应为 配置项=值：{pair}"));
                        };
                        if let Err(e) = cfg.set_str(key.trim(), value.trim()) {
                            return fail(&e);
                        }
                    }
                    match cfg.save(&app.paths) {
                        Ok(()) => {
                            for pair in &pairs {
                                if let Some((key, value)) = pair.split_once('=') {
                                    println!("已设置 {} = {}", key.trim(), value.trim());
                                }
                            }
                            0
                        }
                        Err(e) => fail(&e),
                    }
                }
                ConfigAction::Reset { target } => match target {
                    None => {
                        let mut cfg = app.config();
                        for meta in nvm_rs_shared::config::config_docs() {
                            let _ = cfg.reset(meta.key);
                        }
                        cfg.enabled = true;
                        let _ = cfg.reset("root");
                        finish_save(&app, &cfg, "已把全部配置恢复为默认值")
                    }
                    Some(key) => {
                        let mut cfg = app.config();
                        match cfg.reset(&key) {
                            Ok(()) => finish_save(&app, &cfg, &format!("已把 {key} 恢复为默认值")),
                            Err(e) => fail(&e),
                        }
                    }
                },
                ConfigAction::Docs => {
                    for meta in nvm_rs_shared::config::config_docs() {
                        println!("{}{}\n  默认值：{}\n  说明：{}\n", meta.key, if meta.hidden { "（高级）" } else { "" }, meta.default, meta.description);
                    }
                    0
                }
            }
        }
        Commands::On => match nvm_rs_core::activate::set_enabled(&app, true) {
            Ok(report) => {
                println!("{}", report.message);
                0
            }
            Err(e) => fail(&e),
        },
        Commands::Off => match nvm_rs_core::activate::set_enabled(&app, false) {
            Ok(report) => {
                println!("{}", report.message);
                0
            }
            Err(e) => fail(&e),
        },
        Commands::Detach => match nvm_rs_core::activate::detach(&app) {
            Ok(report) => {
                println!("{}", report.message);
                0
            }
            Err(e) => fail(&e),
        },
        Commands::Doctor { checks, autofix, list, json } => {
            let results = if list {
                nvm_rs_core::doctor::list()
            } else {
                nvm_rs_core::doctor::run(&app, &checks, autofix, &TerminalProgress)
            };
            if json {
                emit_json(&results);
            } else {
                for check in &results {
                    let tag = match check.status.as_str() {
                        "ok" => "[通过]",
                        "warn" => "[警告]",
                        "fail" => "[失败]",
                        _ => "[提示]",
                    };
                    println!("{tag} {}：{}", check.label, check.message);
                }
            }
            if results.iter().any(|c| c.status == "fail") { 1 } else { 0 }
        }
        Commands::Reshim => {
            let cfg = app.config();
            match nvm_rs_core::reshim::run(&app, &cfg, &TerminalProgress) {
                Ok(n) => {
                    println!("已生成 {n} 个命令入口");
                    0
                }
                Err(e) => fail(&e),
            }
        }
        Commands::Upgrade { check } => {
            let _ = check;
            match nvm_rs_core::upgrade::check_and_record(&app) {
                Ok(Some(info)) => {
                    println!("有新版本：{}（当前 {}）", info.latest, info.current);
                    println!("下载地址：{}", info.url);
                    0
                }
                Ok(None) => {
                    println!("当前已是最新版本");
                    0
                }
                Err(e) => fail(&e),
            }
        }
        Commands::ListRemote => {
            let cfg = app.config();
            match print_releases(&app, &cfg, 400) {
                Ok(()) => 0,
                Err(e) => fail(&e),
            }
        }
        Commands::Gui => {
            let exe = app.paths.gui_exe();
            match std::process::Command::new(exe).spawn() {
                Ok(_) => 0,
                Err(e) => fail(&format!("无法启动图形界面：{e}")),
            }
        }
    }
}

fn print_report(report: &nvm_rs_core::env_report::EnvReport, as_json: bool) {
    if as_json {
        emit_json(report);
        return;
    }
    let section = |title: &str, group: &std::collections::BTreeMap<String, String>| {
        println!();
        println!("{title}");
        for (key, value) in group {
            println!("  {key}：{value}");
        }
    };
    section("本机信息", &report.computer);
    section("安装信息", &report.installation);
    section("版本管理", &report.version_management);
    section("下载源", &report.mirrors);
}

fn finish_save(app: &App, cfg: &Config, message: &str) -> i32 {
    match cfg.save(&app.paths) {
        Ok(()) => {
            println!("{message}");
            0
        }
        Err(e) => fail(&e),
    }
}

fn fail(message: &str) -> i32 {
    eprintln!("错误：{message}");
    1
}
