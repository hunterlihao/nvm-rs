<script setup lang="ts">
import { computed, h, onMounted, onUnmounted, ref, type Component } from "vue";
import zhCn from "element-plus/es/locale/lang/zh-cn";
import { ElButton, ElMessage, ElMessageBox } from "element-plus";
import {
  Collection,
  Files,
  FirstAidKit,
  Folder,
  FolderChecked,
  Link,
  List,
  Refresh,
  Setting,
  Tools,
  Upload,
} from "@element-plus/icons-vue";
import type { UnlistenFn } from "@tauri-apps/api/event";
import * as api from "./lib/api";
import FirstRunWizard from "./components/FirstRunWizard.vue";
import TaskProgressBanner from "./components/TaskProgressBanner.vue";
import { openDirectory } from "./composables/directory";
import { confirmDialog, reportSwitch, showError } from "./composables/feedback";
import { store } from "./composables/store";
import { copyText, middleEllipsis } from "./utils";
import AliasesPage from "./pages/AliasesPage.vue";
import CachePage from "./pages/CachePage.vue";
import DoctorPage from "./pages/DoctorPage.vue";
import LogsPage from "./pages/LogsPage.vue";
import ProjectPinPage from "./pages/ProjectPinPage.vue";
import SettingsPage from "./pages/SettingsPage.vue";
import VersionsPage from "./pages/VersionsPage.vue";

type PageKey = "versions" | "project" | "aliases" | "cache" | "settings" | "doctor" | "logs";

interface PageDefinition {
  key: PageKey;
  label: string;
  icon: Component;
  component: Component;
}

const pages: readonly PageDefinition[] = [
  { key: "versions", label: "版本管理", icon: Collection, component: VersionsPage },
  { key: "project", label: "项目版本固定", icon: FolderChecked, component: ProjectPinPage },
  { key: "aliases", label: "别名", icon: Link, component: AliasesPage },
  { key: "cache", label: "下载缓存", icon: Files, component: CachePage },
  { key: "settings", label: "设置", icon: Setting, component: SettingsPage },
  { key: "doctor", label: "环境诊断", icon: FirstAidKit, component: DoctorPage },
  { key: "logs", label: "运行日志", icon: List, component: LogsPage },
];

const activePage = ref<PageKey>("versions");
const currentPage = computed<PageDefinition>(
  () => pages.find((page) => page.key === activePage.value) ?? pages[0],
);

const status = computed(() => store.state.status);
const wizardVisible = ref(false);

/** 进入页面时读取状态；尚未完成首次运行设置时弹出向导 */
async function init(): Promise<void> {
  await store.refreshAll();
  if (store.state.status && !store.state.status.wizardDone) {
    wizardVisible.value = true;
  }
}

const unlisteners: UnlistenFn[] = [];
let disposed = false;

function trackUnlisten(listening: Promise<UnlistenFn>): void {
  listening.then(
    (unlisten) => {
      // 订阅在页面卸载后才建立时，立即取消，避免遗留监听
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    },
    showError,
  );
}

onMounted(() => {
  void init();
  trackUnlisten(api.onStateChanged(store.handleStateChanged));
  trackUnlisten(api.onTaskProgress(store.handleProgress));
});

onUnmounted(() => {
  disposed = true;
  for (const unlisten of unlisteners) unlisten();
  unlisteners.length = 0;
});

async function beforeModeChange(): Promise<boolean> {
  const current = status.value?.mode ?? "shim";
  const next = current === "link" ? "shim" : "link";
  const confirmed = await confirmDialog(`确定要把运行模式切换为 ${next} 吗？`, "切换运行模式");
  if (!confirmed) return false;
  const report = await store.runAction(() => api.setMode(next));
  if (!report) return false;
  reportSwitch(report);
  return true;
}

async function onEnabledChange(value: string | number | boolean): Promise<void> {
  const report = await store.runAction(() => api.setEnabled(Boolean(value)));
  if (report) reportSwitch(report);
}

async function repairEnvironment(): Promise<void> {
  const result = await store.runAction(() => api.repairEnvironment(), { long: true });
  if (!result) return;
  store.setStatus(result);
  ElMessage.success("环境修复完成");
}

async function checkUpgrade(): Promise<void> {
  const info = await store.runAction(() => api.checkUpgrade());
  // 调用失败时返回 undefined，此时已经提示过错误
  if (info === undefined) return;
  if (info === null) {
    ElMessage.success("当前已是最新版本");
    return;
  }

  const copyLink = (): void => {
    void copyText(info.url).then((copied) => {
      if (copied) ElMessage.success("链接已复制");
      else ElMessage.error("复制失败，请手动选择链接复制");
    });
  };

  try {
    await ElMessageBox.alert(
      h("div", { class: "upgrade-dialog" }, [
        h("p", [h("strong", "最新版本："), `${info.latest}（当前版本 ${info.current}）`]),
        h("p", { class: "upgrade-dialog__link" }, [
          "下载地址：",
          h("code", info.url),
          h(ElButton, { link: true, type: "primary", onClick: copyLink }, { default: () => "复制链接" }),
        ]),
        ...(info.notes ? [h("p", { class: "upgrade-dialog__notes" }, info.notes)] : []),
      ]),
      "发现新版本",
      { confirmButtonText: "知道了" },
    );
  } catch {
    // 用户关闭对话框时 ElMessageBox 会抛出异常，无需处理
  }
}

async function reshim(): Promise<void> {
  const message = await store.runAction(() => api.reshim(), { long: true });
  if (message === undefined) return;
  ElMessage.success(message || "重新扫描完成");
}
</script>

<template>
  <el-config-provider :locale="zhCn">
    <div class="app-shell">
      <header class="app-header">
        <div class="app-header__row">
          <span class="app-title">NVM-RS</span>

          <div class="app-header__group">
            <span class="app-header__label">运行模式</span>
            <el-switch
              :model-value="status?.mode ?? 'shim'"
              inactive-value="shim"
              active-value="link"
              inactive-text="shim"
              active-text="link"
              :disabled="store.busy || !status || !status.enabled"
              :before-change="beforeModeChange"
            />
          </div>

          <div class="app-header__group">
            <span class="app-header__label">启用版本管理</span>
            <el-switch
              :model-value="status?.enabled ?? false"
              :disabled="store.busy || !status"
              @change="onEnabledChange"
            />
          </div>

          <div class="app-header__group">
            <span class="app-header__label">当前默认版本</span>
            <template v-if="status && !status.enabled">
              <el-tag v-if="!status.pathRegistered" type="info" effect="plain">已解除接管</el-tag>
              <el-tag v-else type="info" effect="plain">已暂停</el-tag>
            </template>
            <el-tag v-else-if="status?.activeVersion" type="success" effect="plain">{{ status.activeVersion }}</el-tag>
            <span v-else class="muted">未设置</span>
          </div>

          <div class="app-header__actions">
            <el-button :icon="Tools" :disabled="store.busy" @click="repairEnvironment">修复环境</el-button>
            <el-button :icon="Upload" :disabled="store.busy" @click="checkUpgrade">检查更新</el-button>
            <el-button :icon="Refresh" :disabled="store.busy" @click="reshim">重新扫描</el-button>
          </div>
        </div>

        <div v-if="status" class="app-header__row app-header__row--info">
          <el-tooltip :content="status.dataRoot" placement="bottom">
            <el-link underline="never" class="app-path" @click="openDirectory(status.dataRoot)">
              <el-icon><Folder /></el-icon>
              <span>数据目录</span>
              <span class="mono">{{ middleEllipsis(status.dataRoot) }}</span>
            </el-link>
          </el-tooltip>
          <el-tooltip :content="status.installRoot" placement="bottom">
            <el-link underline="never" class="app-path" @click="openDirectory(status.installRoot)">
              <el-icon><Folder /></el-icon>
              <span>安装目录</span>
              <span class="mono">{{ middleEllipsis(status.installRoot) }}</span>
            </el-link>
          </el-tooltip>
        </div>
      </header>

      <div class="app-banner">
        <TaskProgressBanner />
      </div>

      <div class="app-body">
        <nav class="app-nav">
          <button
            v-for="page in pages"
            :key="page.key"
            type="button"
            class="app-nav__item"
            :class="{ 'is-active': page.key === activePage }"
            @click="activePage = page.key"
          >
            <el-icon><component :is="page.icon" /></el-icon>
            <span>{{ page.label }}</span>
          </button>
        </nav>

        <main class="app-main">
          <keep-alive>
            <component :is="currentPage.component" :key="currentPage.key" />
          </keep-alive>
        </main>
      </div>

      <FirstRunWizard v-model="wizardVisible" />
    </div>
  </el-config-provider>
</template>
