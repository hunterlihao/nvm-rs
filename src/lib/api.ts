/** 对 Rust 后端命令的封装。界面只通过这里访问后端。 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AliasItem,
  CachedItem,
  ConfigEntry,
  DetachReport,
  DoctorCheck,
  EnvReport,
  FirstRunInfo,
  InstalledVersion,
  PinDetection,
  ReleaseInfo,
  Status,
  SwitchReport,
  TaskProgress,
  TaskResult,
  UpgradeInfo,
} from "./types";

export * from "./types";

/** 调用失败时把 Rust 返回的错误转成 Error */
async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    throw e instanceof Error ? e : new Error(String(e));
  }
}

export const getStatus = () => call<Status>("get_status");
export const listInstalled = () => call<InstalledVersion[]>("list_installed");
export const listReleases = () => call<ReleaseInfo[]>("list_releases");
export const installVersions = (versions: string[], force: boolean, useCache: boolean) =>
  call<TaskResult[]>("install_versions", { versions, force, useCache });
export const uninstallVersions = (versions: string[], purge: boolean) =>
  call<TaskResult[]>("uninstall_versions", { versions, purge });
export const useVersion = (spec: string, install: boolean) =>
  call<SwitchReport>("use_version", { spec, install });
export const setMode = (mode: string) => call<SwitchReport>("set_mode", { mode });
export const setEnabled = (enabled: boolean) =>
  call<SwitchReport>("set_enabled", { enabled });
/** 彻底解除接管：清理 PATH、NVM_RS_HOME 和应用列表登记 */
export const detach = () => call<DetachReport>("detach");

export const listAliases = () => call<AliasItem[]>("list_aliases");
export const addAlias = (name: string, version: string) =>
  call<AliasItem>("add_alias", { name, version });
export const removeAliases = (names: string[]) => call<number>("remove_aliases", { names });

export const getConfig = () => call<ConfigEntry[]>("get_config");
export const setConfig = (key: string, value: string) =>
  call<ConfigEntry[]>("set_config", { key, value });
export const resetConfig = (key: string | null) => call<ConfigEntry[]>("reset_config", { key });
export const configDocs = () => call<ConfigEntry[]>("config_docs");

export const cacheList = () => call<CachedItem[]>("cache_list");
export const cacheRemove = (target: string) => call<string>("cache_remove", { target });
export const cacheAdd = (versions: string[]) => call<TaskResult[]>("cache_add", { versions });

export const runDoctor = (autofix: boolean) => call<DoctorCheck[]>("run_doctor", { autofix });
export const getEnvReport = () => call<EnvReport>("get_env_report");

export const detectProject = (dir: string) => call<PinDetection | null>("detect_project", { dir });
/** version 为 null 时使用当前默认版本 */
export const pinVersion = (dir: string, version: string | null, file: string) =>
  call<string>("pin_version", { dir, version, file });

/** 弹出系统的文件夹选择框，用户取消时返回 null */
export const pickDirectory = () => call<string | null>("pick_directory");
export const openPath = (path: string) => call<void>("open_path", { path });
/** 把数据根目录和激活入口写入用户 PATH，并重建激活链接 */
export const repairEnvironment = () => call<Status>("repair_environment");
export const reshim = () => call<string>("reshim");
export const checkUpgrade = () => call<UpgradeInfo | null>("check_upgrade");
export const getLogTail = () => call<string>("get_log_tail");

export const firstRunCheck = () => call<FirstRunInfo>("first_run_check");
/** root 为空时使用默认的安装根目录 */
export const applyFirstRun = (mode: string, root: string) =>
  call<Status>("apply_first_run", { mode, root });

/** 长任务进度事件 */
export function onTaskProgress(handler: (p: TaskProgress) => void): Promise<UnlistenFn> {
  return listen<TaskProgress>("task-progress", (e) => handler(e.payload));
}

/** 版本、配置或环境发生变化，界面需要重新读取状态 */
export function onStateChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("state-changed", () => handler());
}

/** 把字节数格式化为带单位的文本 */
export function formatBytes(bytes: number): string {
  if (!bytes || bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  return `${value.toFixed(value >= 100 ? 0 : 1)} ${units[i]}`;
}
