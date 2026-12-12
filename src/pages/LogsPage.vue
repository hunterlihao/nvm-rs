<script setup lang="ts">
import { computed, onActivated, ref } from "vue";
import { FolderOpened, Refresh } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import { openDirectory } from "../composables/directory";
import { showError } from "../composables/feedback";
import { store } from "../composables/store";
import { joinPath } from "../utils";

const log = ref("");
const loading = ref(false);

/** 日志目录位于数据根目录下的 logs 文件夹 */
const logDir = computed(() => (store.state.status ? joinPath(store.state.status.dataRoot, "logs") : null));

async function load(): Promise<void> {
  loading.value = true;
  try {
    log.value = await api.getLogTail();
  } catch (err) {
    showError(err);
  } finally {
    loading.value = false;
  }
}

async function openLogDirectory(): Promise<void> {
  if (logDir.value) await openDirectory(logDir.value);
}

// 每次进入页面都重新读取：日志内容的变化不会触发 state-changed 事件。
// 页面被 keep-alive 缓存，首次挂载时 onActivated 同样会触发，所以只需要在这里读取。
onActivated(() => {
  void load();
});
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">运行日志</span>
          <div class="toolbar">
            <el-button :icon="Refresh" :loading="loading" @click="load">刷新</el-button>
            <el-button :icon="FolderOpened" :disabled="!logDir" @click="openLogDirectory">打开日志目录</el-button>
          </div>
        </div>
      </template>
      <pre class="log-view" :class="{ 'log-view--empty': !log }">{{ log || "暂无日志内容" }}</pre>
    </el-card>
  </div>
</template>
