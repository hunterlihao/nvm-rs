//! nvm-rs 共享基础库：配置、版本解析、注册表、链接与信任校验。
//! 同时被命令行、图形界面和两个包装程序使用，因此保持轻量。

pub mod catalog;
pub mod config;
pub mod constraint;
pub mod detect;
pub mod link;
pub mod logger;
pub mod paths;
pub mod registry;
pub mod resolver;
pub mod shim;
pub mod sysinfo;
pub mod trust;
pub mod version;

/// 程序版本号
pub const VERSION: &str = "2.0.0";
/// 指定数据根目录的环境变量（不设置时使用程序所在目录）
pub const ENV_HOME: &str = "NVM_RS_HOME";

pub fn version() -> &'static str {
    VERSION
}

