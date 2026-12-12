<script setup lang="ts">
import { computed, reactive, ref } from "vue";
import { ElMessage } from "element-plus";
import { RefreshLeft } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { ConfigEntry } from "../lib/types";
import { confirmDialog, showError } from "../composables/feedback";
import { store } from "../composables/store";
import { usePageLoader } from "../composables/usePageLoader";

const entries = ref<ConfigEntry[]>([]);
const loading = ref(false);
const showAdvanced = ref(false);
/** 文本输入框的草稿：只有失去焦点或按回车时才会提交 */
const drafts = reactive<Record<string, string>>({});

function applyEntries(next: ConfigEntry[]): void {
  entries.value = next;
  for (const key of Object.keys(drafts)) delete drafts[key];
  for (const entry of next) drafts[entry.key] = entry.value;
}

async function loadConfig(): Promise<void> {
  loading.value = true;
  try {
    applyEntries(await api.getConfig());
  } catch (err) {
    showError(err);
  } finally {
    loading.value = false;
  }
}

const { reload } = usePageLoader(loadConfig);

const visibleEntries = computed(() => entries.value.filter((entry) => showAdvanced.value || !entry.hidden));

function isBoolean(entry: ConfigEntry): boolean {
  return ["true", "false"].includes(entry.value) || ["true", "false"].includes(entry.defaultValue);
}

function formatValue(entry: ConfigEntry, value: string): string {
  if (value === "") return "（空）";
  if (!isBoolean(entry)) return value;
  return value === "true" ? "开启" : "关闭";
}

async function save(entry: ConfigEntry, value: string): Promise<boolean> {
  const next = await store.runAction(() => api.setConfig(entry.key, value));
  if (!next) return false;
  applyEntries(next);
  ElMessage.success(`已保存 ${entry.key}`);
  return true;
}

async function commit(entry: ConfigEntry): Promise<void> {
  const value = (drafts[entry.key] ?? entry.value).trim();
  if (value === entry.value) return;
  // 保存失败时把输入框恢复为修改前的值
  if (!(await save(entry, value))) drafts[entry.key] = entry.value;
}

async function resetOne(entry: ConfigEntry): Promise<void> {
  const next = await store.runAction(() => api.resetConfig(entry.key));
  if (!next) return;
  applyEntries(next);
  ElMessage.success(`已把 ${entry.key} 恢复为默认值`);
}

async function resetAll(): Promise<void> {
  const confirmed = await confirmDialog("确定要把全部配置恢复为默认值吗？", "全部恢复默认", {
    confirmButtonText: "恢复默认",
    confirmButtonType: "danger",
  });
  if (!confirmed) return;
  const next = await store.runAction(() => api.resetConfig(null));
  if (!next) return;
  applyEntries(next);
  ElMessage.success("全部配置已恢复为默认值");
}

const detaching = ref(false);

/** 彻底解除接管：清理 PATH、NVM_RS_HOME 和应用列表登记 */
async function detach(): Promise<void> {
  const confirmed = await confirmDialog(
    "将停止 nvm-rs 对 Node 的管理，并从用户 PATH 移除本程序条目、删除 NVM_RS_HOME 环境变量，同时清理“应用和功能”里的登记。已安装的 Node 版本会保留，之后可以直接删除程序目录，不会留下环境变量残留。确定继续吗？",
    "解除接管并清理环境变量",
    { confirmButtonText: "解除接管", confirmButtonType: "danger" },
  );
  if (!confirmed) return;
  detaching.value = true;
  try {
    const report = await api.detach();
    ElMessage.success({ message: report.message, duration: 2500 });
    await loadConfig();
  } catch (err) {
    showError(err);
  } finally {
    detaching.value = false;
  }
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">设置</span>
          <div class="toolbar">
            <el-switch v-model="showAdvanced" active-text="显示高级选项" />
            <el-button type="warning" plain :icon="RefreshLeft" :disabled="store.busy" @click="resetAll">
              全部恢复默认
            </el-button>
          </div>
        </div>
      </template>

      <el-table v-loading="loading" :data="visibleEntries" row-key="key" empty-text="暂无配置项">
        <el-table-column label="键名" width="132">
          <template #default="{ row }: { row: ConfigEntry }">
            <span class="mono">{{ row.key }}</span>
          </template>
        </el-table-column>
        <el-table-column label="说明" prop="description" min-width="116" />
        <el-table-column label="当前值" width="196">
          <template #default="{ row }: { row: ConfigEntry }">
            <el-switch
              v-if="isBoolean(row)"
              :model-value="row.value === 'true'"
              :disabled="store.busy"
              @change="(value: string | number | boolean) => save(row, String(value))"
            />
            <el-select
              v-else-if="row.values.length > 0"
              :model-value="row.value"
              :disabled="store.busy"
              @change="(value: string | number | boolean | null | undefined) => save(row, String(value ?? ''))"
            >
              <el-option v-for="option in row.values" :key="option" :label="option" :value="option" />
            </el-select>
            <el-input
              v-else
              v-model="drafts[row.key]"
              :disabled="store.busy"
              @blur="commit(row)"
              @keyup.enter="commit(row)"
            />
          </template>
        </el-table-column>
        <el-table-column label="默认值" min-width="128">
          <template #default="{ row }: { row: ConfigEntry }">
            <span class="mono">{{ formatValue(row, row.defaultValue) }}</span>
          </template>
        </el-table-column>
        <el-table-column label="操作" width="88" fixed="right">
          <template #default="{ row }: { row: ConfigEntry }">
            <el-button link type="primary" :disabled="store.busy" @click="resetOne(row)">恢复默认</el-button>
          </template>
        </el-table-column>
      </el-table>
    </el-card>

    <el-card shadow="never" class="danger-card">
      <template #header>
        <div class="card__header">
          <span class="card__title">解除接管</span>
        </div>
      </template>
      <p class="danger-text">
        以后不再使用 nvm-rs 时，可执行“解除接管”：它会停止管理 Node、从用户 PATH 移除本程序条目、删除
        NVM_RS_HOME 环境变量，并清理“应用和功能”里的登记。已安装的 Node 版本会保留，之后可以直接删除程序目录，不会留下环境变量残留。
      </p>
      <el-button type="danger" :loading="detaching" :disabled="store.busy" @click="detach">
        解除接管并清理环境变量
      </el-button>
    </el-card>
  </div>
</template>

<style scoped>
.danger-card {
  margin-top: 16px;
}

.danger-text {
  margin: 0 0 16px;
  line-height: 1.7;
  color: var(--el-text-color-regular);
}
</style>
