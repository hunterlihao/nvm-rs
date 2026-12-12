/** 图形界面与 Rust 后端之间传递的数据类型 */

export type Mode = "shim" | "link";

export interface Status {
  version: string;
  mode: Mode;
  enabled: boolean;
  activeVersion: string | null;
  lastVersion: string | null;
  dataRoot: string;
  installRoot: string;
  cacheRoot: string;
  pathRegistered: boolean;
  wizardDone: boolean;
  elevated: boolean;
  developerMode: boolean;
  windowsVersion: string;
  arch: string;
  installedCount: number;
  installedSizeBytes: number;
  cacheSizeBytes: number;
}

export interface InstalledVersion {
  version: string;
  lts: string | null;
  npm: string | null;
  date: string;
  sizeBytes: number;
  active: boolean;
  path: string;
  cached: boolean;
}

export interface ReleaseInfo {
  version: string;
  lts: string | null;
  npm: string | null;
  date: string;
  security: boolean;
  prerelease: boolean;
  installed: boolean;
  cached: boolean;
}

/** 长任务的进度。kind 为 install / uninstall / download / cache，percent 取值 0 到 100 */
export interface TaskProgress {
  id: string;
  kind: string;
  version: string;
  phase: string;
  percent: number;
  message: string;
}

export interface TaskResult {
  version: string;
  ok: boolean;
  message: string;
}

export interface SwitchReport {
  mode: Mode;
  message: string;
  warning: string | null;
}

/** 解除接管的结果 */
export interface DetachReport {
  message: string;
  removedVersions: number;
}

export interface AliasItem {
  name: string;
  version: string;
}

export interface ConfigEntry {
  key: string;
  value: string;
  defaultValue: string;
  description: string;
  hidden: boolean;
  values: string[];
}

export interface CachedItem {
  kind: "version" | "metadata";
  version: string | null;
  file: string;
  sizeBytes: number;
}

export type CheckStatus = "ok" | "warn" | "fail" | "info";

export interface DoctorCheck {
  name: string;
  label: string;
  status: CheckStatus;
  message: string;
  fixable: boolean;
}

export interface EnvReport {
  computer: Record<string, string>;
  installation: Record<string, string>;
  versionManagement: Record<string, string>;
  mirrors: Record<string, string>;
}

export interface PinDetection {
  source: string;
  requested: string;
}

export interface UpgradeInfo {
  current: string;
  latest: string;
  url: string;
  notes: string;
}

export interface FirstRunInfo {
  wizardDone: boolean;
  pathRegistered: boolean;
  /** 机器上已有的官方 Node 版本，例如 22.12.0；没有时为 null */
  officialNode: string | null;
  /** 会与新程序冲突的已有工具或环境变量 */
  conflicts: string[];
}
