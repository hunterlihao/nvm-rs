//! 版本别名：为版本号起一个简短的名称。

use nvm_rs_shared::config::Config;
use nvm_rs_shared::resolver::{resolve, ResolveCtx};
use nvm_rs_shared::version::{canonical, is_exact};

use crate::app::App;

/// 不能用作别名的名称
const RESERVED: &[&str] = &[
    "default", "current", "latest", "lts", "last", "daily", "alpha", "beta", "prerelease",
    "link", "shim",
];

fn validate_name(name: &str) -> Result<String, String> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return Err("别名不能为空".to_string());
    }
    if RESERVED.contains(&name.as_str()) || name.starts_with("lts/") || is_exact(&name) {
        return Err(format!("“{name}”是保留名称，不能用作别名"));
    }
    if name.contains(['=', ',', ' ', '\t']) {
        return Err("别名不能包含空格、逗号或等号".to_string());
    }
    Ok(name)
}

/// 添加或更新别名。别名在添加时解析为具体版本号
pub fn add(app: &App, cfg: &Config, name: &str, version: &str) -> Result<String, String> {
    let name = validate_name(name)?;
    let catalog = app.catalog(cfg, true)?;
    let ctx = ResolveCtx {
        catalog: Some(&catalog),
        aliases: &cfg.aliases,
        active_version: Some(cfg.active_version.as_str()),
    };
    let concrete = canonical(&resolve(version.trim(), &ctx)?);
    app.update_config(|c| {
        c.aliases.insert(name.clone(), concrete.clone());
        Ok(())
    })?;
    Ok(format!("别名 {name} 现在指向 {concrete}"))
}

/// 删除一个或多个别名，返回删除的数量
pub fn remove(app: &App, names: &[String]) -> Result<usize, String> {
    app.update_config(|c| {
        let mut removed = 0;
        for name in names {
            let key = name.trim().to_lowercase();
            if c.aliases.remove(&key).is_some() {
                removed += 1;
            }
        }
        if removed == 0 {
            return Err("没有找到要删除的别名".to_string());
        }
        Ok(removed)
    })
}
