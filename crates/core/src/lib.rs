//! nvm-rs 核心库：下载、安装、缓存、运行模式、系统联动、诊断。

pub mod activate;
pub mod alias;
pub mod app;
pub mod apps;
pub mod archive;
pub mod catalog;
pub mod doctor;
pub mod env_report;
pub mod eventlog;
pub mod http;
pub mod install;
pub mod notify;
pub mod official;
pub mod pin;
pub mod pm;
pub mod reshim;
pub mod upgrade;

pub use nvm_rs_shared;

pub use app::App;

use serde::Serialize;

/// 长任务的进度事件
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub id: String,
    pub kind: String,
    pub version: String,
    pub phase: String,
    pub percent: f32,
    pub message: String,
}

/// 进度接收方。命令行和图形界面各自实现
pub trait Progress: Send + Sync {
    fn report(&self, event: ProgressEvent);
}

/// 不输出进度
pub struct NoProgress;

impl Progress for NoProgress {
    fn report(&self, _event: ProgressEvent) {}
}

/// 单个版本上的操作结果
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskResult {
    pub version: String,
    pub ok: bool,
    pub message: String,
}

impl TaskResult {
    pub fn ok(version: &str, message: impl Into<String>) -> TaskResult {
        TaskResult {
            version: version.to_string(),
            ok: true,
            message: message.into(),
        }
    }

    pub fn fail(version: &str, message: impl Into<String>) -> TaskResult {
        TaskResult {
            version: version.to_string(),
            ok: false,
            message: message.into(),
        }
    }
}

pub fn version() -> &'static str {
    nvm_rs_shared::VERSION
}
