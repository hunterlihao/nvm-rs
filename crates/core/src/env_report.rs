//! `env` 命令输出的环境报告。

use std::collections::BTreeMap;

use nvm_rs_shared::config::Config;

use crate::app::App;

pub type Group = BTreeMap<String, String>;

/// 环境报告，按四个部分组织
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvReport {
    pub computer: Group,
    pub installation: Group,
    pub version_management: Group,
    pub mirrors: Group,
}

fn non_empty(value: String) -> String {
    if value.trim().is_empty() {
        "未设置".to_string()
    } else {
        value
    }
}

/// 生成报告。`online` 为 true 时会联网测试镜像
pub fn build(app: &App, cfg: &Config, online: bool) -> EnvReport {
    let status = crate::activate::status(app);
    let windows = nvm_rs_shared::sysinfo::windows_version();

    let mut computer = Group::new();
    computer.insert(
        "Windows 版本".to_string(),
        if windows.build.is_empty() {
            windows.display.clone()
        } else {
            format!("{} (内部版本 {})", windows.display, windows.build)
        },
    );
    computer.insert(
        "计算机名".to_string(),
        nvm_rs_shared::sysinfo::computer_name(),
    );
    computer.insert("当前用户".to_string(), nvm_rs_shared::sysinfo::user_name());
    computer.insert(
        "开发者模式".to_string(),
        if status.developer_mode { "已开启".to_string() } else { "未开启".to_string() },
    );
    computer.insert("管理员权限".to_string(), if status.elevated { "有".to_string() } else { "无".to_string() });
    computer.insert("处理器架构".to_string(), status.arch.clone());

    let mut installation = Group::new();
    installation.insert("程序版本".to_string(), status.version.clone());
    installation.insert("数据目录".to_string(), status.data_root.clone());
    installation.insert("安装目录".to_string(), status.install_root.clone());
    installation.insert("缓存目录".to_string(), status.cache_root.clone());
    installation.insert(
        "已加入 PATH".to_string(),
        if status.path_registered { "是".to_string() } else { "否".to_string() },
    );

    let mut version_management = Group::new();
    version_management.insert(
        "状态".to_string(),
        if status.enabled { "已启用".to_string() } else { "已暂停".to_string() },
    );
    version_management.insert("运行模式".to_string(), status.mode.clone());
    version_management.insert(
        "默认版本".to_string(),
        non_empty(status.active_version.unwrap_or_default()),
    );
    version_management.insert(
        "上一个版本".to_string(),
        non_empty(status.last_version.unwrap_or_default()),
    );
    version_management.insert(
        "已安装版本".to_string(),
        format!("{} 个，占用 {}", status.installed_count, crate::install::bytes_text(status.installed_size_bytes)),
    );
    version_management.insert(
        "下载缓存".to_string(),
        crate::install::bytes_text(status.cache_size_bytes),
    );
    version_management.insert(
        "自动切换".to_string(),
        if cfg.auto_use { "开启".to_string() } else { "关闭".to_string() },
    );
    version_management.insert(
        "自动安装".to_string(),
        if cfg.auto_install { "开启".to_string() } else { "关闭".to_string() },
    );
    version_management.insert("项目文件".to_string(), cfg.auto_detect.join(", "));

    let mut mirrors = Group::new();
    mirrors.insert("Node 镜像".to_string(), cfg.mirrors().join(", "));
    mirrors.insert(
        "npm 镜像".to_string(),
        if cfg.npm_mirror.is_empty() {
            nvm_rs_shared::config::DEFAULT_NPM_MIRROR.to_string()
        } else {
            cfg.npm_mirror.join(", ")
        },
    );
    let proxy = if cfg.proxy.trim().is_empty() {
        crate::http::resolve_proxy(cfg).unwrap_or_else(|| "未使用".to_string())
    } else {
        cfg.proxy.clone()
    };
    mirrors.insert("代理".to_string(), proxy);
    if online {
        let reachable = match app.http(cfg) {
            Ok(http) => http
                .probe(
                    &format!("{}/index.json", cfg.mirrors().first().cloned().unwrap_or_default()),
                    std::time::Duration::from_millis(cfg.timeout_reachability_ms.max(500)),
                )
                .is_ok(),
            Err(_) => false,
        };
        mirrors.insert(
            "镜像连通性".to_string(),
            if reachable { "可以访问".to_string() } else { "无法访问".to_string() },
        );
    }

    EnvReport {
        computer,
        installation,
        version_management,
        mirrors,
    }
}
