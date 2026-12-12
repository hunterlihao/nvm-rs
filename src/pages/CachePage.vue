<script setup lang="ts">
import { computed, ref } from "vue";
import { ElMessage } from "element-plus";
import { Brush, Delete, Download } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { CachedItem } from "../lib/types";
import { confirmDialog, reportTaskResults, showError } from "../composables/feedback";
import { store } from "../composables/store";
import { usePageLoader } from "../composables/usePageLoader";

const formatBytes = api.formatBytes;

/** 缓存类型对应的中文 */
const KIND_LABELS: Record<string, string> = {
  version: "版本安装包",
  metadata: "版本目录",
};

const items = ref<CachedItem[]>([]);
const loading = ref(false);
const versionsText = ref("");

async function loadCache(): Promise<void> {
  loading.value = true;
  try {
    items.value = await api.cacheList();
  } catch (err) {
    showError(err);
  } finally {
    loading.value = false;
  }
}

const { reload } = usePageLoader(loadCache);

const totalSize = computed(() => items.value.reduce((sum, item) => sum + item.sizeBytes, 0));

/** 把输入内容按逗号、分号或空白拆成版本号，并去掉重复项 */
function parseVersions(text: string): string[] {
  return [...new Set(text.split(/[\s,，;；]+/).filter(Boolean))];
}

async function preload(): Promise<void> {
  const versions = parseVersions(versionsText.value);
  if (versions.length === 0) {
    ElMessage.warning("请输入至少一个版本号");
    return;
  }
  const results = await store.runAction(() => api.cacheAdd(versions), { long: true });
  if (results === undefined) return;
  versionsText.value = "";
  reportTaskResults(results);
  await reload();
}

async function clearAll(): Promise<void> {
  const confirmed = await confirmDialog("确定要清空全部缓存吗？包括已下载的安装包和版本目录缓存。", "清空全部缓存", {
    confirmButtonText: "清空",
    confirmButtonType: "danger",
  });
  if (!confirmed) return;
  const message = await store.runAction(() => api.cacheRemove("all"), { long: true });
  if (message === undefined) return;
  ElMessage.success(message || "缓存已清空");
  await reload();
}

async function clearMetadata(): Promise<void> {
  const confirmed = await confirmDialog(
    "确定要清理版本目录缓存吗？清理后会重新下载版本列表。",
    "清理版本目录缓存",
    { confirmButtonText: "清理", confirmButtonType: "danger" },
  );
  if (!confirmed) return;
  const message = await store.runAction(() => api.cacheRemove("metadata"));
  if (message === undefined) return;
  ElMessage.success(message || "版本目录缓存已清理");
  await reload();
}

async function removeOne(row: CachedItem): Promise<void> {
  // 版本目录缓存没有单独的版本号，后端只支持整体清理
  if (row.kind === "metadata" || !row.version) {
    await clearMetadata();
    return;
  }
  const version = row.version;
  const confirmed = await confirmDialog(`确定要删除 ${version} 的缓存包吗？`, "删除缓存", {
    confirmButtonText: "删除",
    confirmButtonType: "danger",
  });
  if (!confirmed) return;
  const message = await store.runAction(() => api.cacheRemove(version));
  if (message === undefined) return;
  ElMessage.success(message || "缓存已删除");
  await reload();
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">
            下载缓存
            <span class="muted">共 {{ items.length }} 项，占用 {{ formatBytes(totalSize) }}</span>
          </span>
          <div class="toolbar">
            <el-button type="warning" plain :icon="Brush" :disabled="store.busy" @click="clearMetadata">
              清理版本目录缓存
            </el-button>
            <el-button type="danger" plain :icon="Delete" :disabled="store.busy" @click="clearAll">
              清空全部缓存
            </el-button>
          </div>
        </div>
      </template>

      <div class="toolbar cache-toolbar">
        <el-input
          v-model="versionsText"
          class="toolbar__search"
          placeholder="输入一个或多个版本号，用逗号分隔"
          clearable
          :disabled="store.busy"
          @keyup.enter="preload"
        />
        <el-button type="primary" :icon="Download" :disabled="store.busy" @click="preload">预下载</el-button>
      </div>

      <el-table v-loading="loading" :data="items" empty-text="暂无缓存">
        <el-table-column label="类型" width="102">
          <template #default="{ row }: { row: CachedItem }">
            <el-tag :type="row.kind === 'metadata' ? 'info' : 'primary'" effect="plain">
              {{ KIND_LABELS[row.kind] ?? row.kind }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="版本" min-width="92">
          <template #default="{ row }: { row: CachedItem }">
            <span class="mono">{{ row.version ?? "—" }}</span>
          </template>
        </el-table-column>
        <el-table-column label="文件名" min-width="170" show-overflow-tooltip>
          <template #default="{ row }: { row: CachedItem }">
            <span class="mono">{{ row.file }}</span>
          </template>
        </el-table-column>
        <el-table-column label="大小" width="76">
          <template #default="{ row }: { row: CachedItem }">{{ formatBytes(row.sizeBytes) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="76" fixed="right">
          <template #default="{ row }: { row: CachedItem }">
            <el-button link type="danger" :icon="Delete" :disabled="store.busy" @click="removeOne(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>
    </el-card>
  </div>
</template>

<style scoped>
.cache-toolbar {
  margin-bottom: 12px;
}
</style>
