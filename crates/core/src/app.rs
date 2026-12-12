//! 应用上下文：数据位置、配置和环境变量存储。命令行与图形界面共用。

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use nvm_rs_shared::catalog::Catalog;
use nvm_rs_shared::config::Config;
use nvm_rs_shared::logger;
use nvm_rs_shared::paths::Paths;
use nvm_rs_shared::registry::{EnvStore, MemoryStore, RegistryStore};
use nvm_rs_shared::version::NodeVersion;

use crate::http::Http;

pub struct App {
    pub paths: Paths,
    pub store: Box<dyn EnvStore>,
    /// 是否使用真实的注册表、事件日志和通知。测试环境中为 false
    pub persistent: bool,
}

impl Default for App {
    fn default() -> Self {
        App::new()
    }
}

impl App {
    /// 使用真实的数据根目录和注册表。
    /// 设置环境变量 NVM_RS_NO_REGISTRY 时不读写注册表，便于自动化测试与 CI
    pub fn new() -> App {
        let persistent = std::env::var_os("NVM_RS_NO_REGISTRY").is_none();
        App {
            paths: Paths::discover(),
            store: if persistent {
                Box::new(RegistryStore)
            } else {
                Box::new(MemoryStore::new())
            },
            persistent,
        }
    }

    /// 使用指定目录和内存中的环境变量，用于测试
    pub fn sandbox(root: impl Into<PathBuf>) -> App {
        App {
            paths: Paths::new(root),
            store: Box::new(MemoryStore::new()),
            persistent: false,
        }
    }

    pub fn config(&self) -> Config {
        Config::load(&self.paths)
    }

    pub fn update_config<T>(
        &self,
        change: impl FnOnce(&mut Config) -> Result<T, String>,
    ) -> Result<T, String> {
        Config::update(&self.paths, change)
    }

    pub fn log(&self, level: &str, message: &str) {
        logger::log(&self.paths, level, message);
    }

    /// 取得操作锁。另一个操作正在进行时等待，超时后报错
    pub fn lock(&self) -> Result<OperationGuard<'_>, String> {
        let start = std::time::Instant::now();
        loop {
            match OPERATIONS.try_lock() {
                Ok(guard) => return Ok(OperationGuard { _guard: guard }),
                Err(std::sync::TryLockError::WouldBlock) => {
                    if start.elapsed() > std::time::Duration::from_secs(120) {
                        return Err("另一个操作正在进行，请等待它完成后再试".to_string());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err("操作状态已损坏，请重新启动程序".to_string())
                }
            }
        }
    }

    pub fn http(&self, cfg: &Config) -> Result<Http, String> {
        match Http::new(cfg) {
            Ok(http) => Ok(http),
            Err(e) => {
                self.log("WARN", &e);
                Err(e)
            }
        }
    }

    /// Node 版本的安装目录
    pub fn version_dir(&self, cfg: &Config, version: &str) -> PathBuf {
        let base = nvm_rs_shared::version::core_of(version);
        cfg.install_root(&self.paths).join(format!("v{base}"))
    }

    /// 已安装的版本，由新到旧。以目录中是否存在 node.exe 为准
    pub fn installed_versions(&self, cfg: &Config) -> Vec<String> {
        let mut versions: Vec<NodeVersion> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(cfg.install_root(&self.paths)) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                let Some(ver) = name.strip_prefix('v') else {
                    continue;
                };
                let Some(parsed) = NodeVersion::parse(ver) else {
                    continue;
                };
                // 预发布版本的目录名带后缀，按完整名称拼接
                let full = if parsed.is_prerelease() {
                    ver.to_string()
                } else {
                    parsed.to_string()
                };
                if entry.path().join("node.exe").exists() {
                    versions.push(match NodeVersion::parse(&full) {
                        Some(v) => v,
                        None => parsed,
                    });
                }
            }
        }
        versions.sort();
        versions.reverse();
        versions.iter().map(|v| v.to_string()).collect()
    }

    /// 读取版本目录：联网获取，失败时退回缓存
    pub fn catalog(&self, cfg: &Config, online: bool) -> Result<Catalog, String> {
        crate::catalog::load(self, cfg, online)
    }
}

/// 持有期间其他需要操作锁的调用会失败
pub struct OperationGuard<'a> {
    _guard: MutexGuard<'a, ()>,
}

/// 串行化会修改安装目录和激活链接的操作，避免命令行与图形界面同时执行
static OPERATIONS: Mutex<()> = Mutex::new(());
