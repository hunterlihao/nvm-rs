/**
 * 全局状态：应用状态、已安装版本、忙碌状态与任务进度。
 * 界面中所有会修改状态的后端调用都经由 runAction 执行。
 */

import { computed, reactive, ref, watch } from "vue";
import * as api from "../lib/api";
import type { InstalledVersion, Status, TaskProgress } from "../lib/types";
import { showError } from "./feedback";

export interface StoreState {
  status: Status | null;
  installed: InstalledVersion[];
  /** 正在执行的后端调用数量 */
  pending: number;
  /** 后端通过 task-progress 事件报告有任务尚未完成 */
  taskRunning: boolean;
  progress: TaskProgress | null;
  /** 每成功修改一次状态或收到 state-changed 事件就加一，页面据此判断自己的数据是否过期 */
  revision: number;
  /** 是否已完成首次读取（无论成功或失败） */
  initialized: boolean;
}

interface RunActionOptions {
  /** 长任务会显示进度条；安装、卸载、下载等应设为 true */
  long?: boolean;
}

/** 任务种类对应的中文 */
const TASK_KIND_LABELS: Record<string, string> = {
  install: "安装",
  uninstall: "卸载",
  download: "下载",
  cache: "缓存",
};

/** 超过这个时间没有收到新的进度事件，就认为事件对应的任务已经结束，避免界面一直处于忙碌状态 */
const PROGRESS_IDLE_TIMEOUT_MS = 30_000;
/** 忙碌状态持续超过这个时间才显示进度条，避免快速操作时进度条一闪而过 */
const BUSY_SHOW_DELAY_MS = 200;

const state = reactive<StoreState>({
  status: null,
  installed: [],
  pending: 0,
  taskRunning: false,
  progress: null,
  revision: 0,
  initialized: false,
});

const busy = computed(() => state.pending > 0 || state.taskRunning);
const busyShown = ref(false);
let busyTimer: ReturnType<typeof setTimeout> | undefined;

watch(busy, (value) => {
  clearTimeout(busyTimer);
  if (value) {
    busyTimer = setTimeout(() => {
      busyShown.value = true;
    }, BUSY_SHOW_DELAY_MS);
  } else {
    busyShown.value = false;
  }
});

const progressPercent = computed(() => {
  const percent = state.progress?.percent ?? 0;
  if (!Number.isFinite(percent)) return 0;
  return Math.min(100, Math.max(0, percent));
});

const progressText = computed(() => {
  const progress = state.progress;
  if (!progress) return "正在准备，请稍候";
  const action = progress.kind ? `正在${TASK_KIND_LABELS[progress.kind] ?? progress.kind}` : "";
  const target = progress.version ? ` ${progress.version}` : "";
  const head = `${action}${target}`;
  if (!progress.message) return head || "正在处理";
  return head ? `${head}：${progress.message}` : progress.message;
});

let refreshing = false;
let refreshAgain = false;

/** 重新读取应用状态和已安装版本；已有一次读取在进行时，会合并到那一次之后执行 */
export async function refreshAll(): Promise<void> {
  if (refreshing) {
    refreshAgain = true;
    return;
  }
  refreshing = true;
  try {
    do {
      refreshAgain = false;
      const [statusResult, installedResult] = await Promise.allSettled([api.getStatus(), api.listInstalled()]);
      if (statusResult.status === "fulfilled") {
        state.status = statusResult.value;
      } else {
        showError(statusResult.reason);
      }
      if (installedResult.status === "fulfilled") {
        state.installed = installedResult.value;
      } else {
        showError(installedResult.reason);
      }
    } while (refreshAgain);
  } finally {
    refreshing = false;
    state.initialized = true;
  }
}

let progressTimer: ReturnType<typeof setTimeout> | undefined;

function clearProgressTimer(): void {
  clearTimeout(progressTimer);
  progressTimer = undefined;
}

/** 没有正在执行的后端调用、也没有进行中的任务时，清除任务进度 */
function clearIdleTask(): void {
  if (state.pending === 0 && !state.taskRunning) {
    state.progress = null;
  }
}

/**
 * 执行一个会修改状态的后端调用：期间界面处于忙碌状态，出错时提示错误信息，
 * 成功后重新读取应用状态和已安装版本。失败时返回 undefined。
 */
export async function runAction<T>(action: () => Promise<T>, options: RunActionOptions = {}): Promise<T | undefined> {
  state.pending += 1;
  if (options.long) {
    state.taskRunning = true;
    state.progress = null;
    clearProgressTimer();
  }
  try {
    const result = await action();
    state.revision += 1;
    await refreshAll();
    return result;
  } catch (err) {
    showError(err);
    return undefined;
  } finally {
    state.pending = Math.max(0, state.pending - 1);
    if (state.pending === 0) {
      state.taskRunning = false;
      clearProgressTimer();
    }
    clearIdleTask();
  }
}

/** 长任务进度事件：保存最新的进度，并在任务未完成时保持忙碌状态 */
export function handleProgress(progress: TaskProgress): void {
  state.progress = progress;
  state.taskRunning = progress.percent < 100;
  clearProgressTimer();
  // 进度事件也可能来自不是本界面发起的任务，没有对应的调用可以用来判断结束，只能靠超时兜底
  if (state.taskRunning) {
    progressTimer = setTimeout(() => {
      state.taskRunning = false;
    }, PROGRESS_IDLE_TIMEOUT_MS);
  }
}

/** 状态变化事件：说明版本、配置或环境发生了改变，需要重新读取 */
export function handleStateChanged(): void {
  state.revision += 1;
  if (state.pending === 0) {
    state.taskRunning = false;
    clearProgressTimer();
  }
  clearIdleTask();
  void refreshAll();
}

function setStatus(status: Status): void {
  state.status = status;
}

export const store = {
  state,
  get busy(): boolean {
    return busy.value;
  },
  /** 是否显示进度条：忙碌状态持续一小段时间后才显示 */
  get busyShown(): boolean {
    return busyShown.value;
  },
  get progressText(): string {
    return progressText.value;
  },
  get progressPercent(): number {
    return progressPercent.value;
  },
  get hasProgress(): boolean {
    return state.progress !== null;
  },
  refreshAll,
  runAction,
  handleProgress,
  handleStateChanged,
  setStatus,
};
