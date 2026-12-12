<script setup lang="ts">
import { computed, ref } from "vue";
import { ElMessage, type TagProps } from "element-plus";
import { CopyDocument, Search, Tools } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { CheckStatus, DoctorCheck, EnvReport } from "../lib/types";
import { showError } from "../composables/feedback";
import { store } from "../composables/store";
import { usePageLoader } from "../composables/usePageLoader";
import { copyText } from "../utils";

type TagType = NonNullable<TagProps["type"]>;

/** 检查状态对应的文字与颜色 */
const STATUS_META: Record<CheckStatus, { label: string; type: TagType }> = {
  ok: { label: "通过", type: "success" },
  warn: { label: "警告", type: "warning" },
  fail: { label: "失败", type: "danger" },
  info: { label: "提示", type: "info" },
};

/** 环境报告的四组信息 */
const REPORT_GROUPS: ReadonlyArray<{ key: keyof EnvReport; label: string }> = [
  { key: "computer", label: "本机信息" },
  { key: "installation", label: "安装信息" },
  { key: "versionManagement", label: "版本管理" },
  { key: "mirrors", label: "下载源" },
];

const checks = ref<DoctorCheck[]>([]);
const report = ref<EnvReport | null>(null);
const reportLoading = ref(false);
const exportVisible = ref(false);
const exportText = ref("");

async function loadReport(): Promise<void> {
  reportLoading.value = true;
  try {
    report.value = await api.getEnvReport();
  } catch (err) {
    showError(err);
  } finally {
    reportLoading.value = false;
  }
}

const { reload } = usePageLoader(loadReport);

const statusSummary = computed(() => {
  const counts: Record<CheckStatus, number> = { ok: 0, warn: 0, fail: 0, info: 0 };
  for (const check of checks.value) {
    if (check.status in counts) counts[check.status] += 1;
  }
  return counts;
});

function groupEntries(key: keyof EnvReport): Array<[string, string]> {
  return Object.entries(report.value?.[key] ?? {});
}

function statusTagType(status: CheckStatus): TagType {
  return STATUS_META[status]?.type ?? "info";
}

function statusLabel(status: CheckStatus): string {
  return STATUS_META[status]?.label ?? status;
}

async function run(autofix: boolean): Promise<void> {
  const result = await store.runAction(() => api.runDoctor(autofix));
  if (result === undefined) return;
  checks.value = result;
  ElMessage.success(autofix ? "检查并修复完成" : "检查完成");
  // 自动修复可能改变环境，重新读取环境信息
  await reload();
}

async function exportReport(): Promise<void> {
  const payload = {
    exportedAt: new Date().toISOString(),
    envReport: report.value,
    doctorChecks: checks.value,
  };
  const text = JSON.stringify(payload, null, 2);
  const copied = await copyText(text);
  if (copied) {
    ElMessage.success("报告已复制到剪贴板");
    return;
  }
  // 剪贴板不可用（例如窗口失去焦点）时，改为展示文本让用户手动复制
  exportText.value = text;
  exportVisible.value = true;
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">环境检查</span>
          <div class="toolbar">
            <el-button type="primary" :icon="Search" :disabled="store.busy" @click="run(false)">开始检查</el-button>
            <el-button :icon="Tools" :disabled="store.busy" @click="run(true)">检查并自动修复</el-button>
          </div>
        </div>
      </template>

      <p v-if="checks.length > 0" class="muted">
        共 {{ checks.length }} 项：通过 {{ statusSummary.ok }}、警告 {{ statusSummary.warn }}、失败
        {{ statusSummary.fail }}、提示 {{ statusSummary.info }}
      </p>

      <el-table :data="checks" empty-text="尚未检查，请点击上方按钮开始">
        <el-table-column label="检查项" prop="label" min-width="150" />
        <el-table-column label="状态" width="82">
          <template #default="{ row }: { row: DoctorCheck }">
            <el-tag :type="statusTagType(row.status)" effect="plain">
              {{ statusLabel(row.status) }}
            </el-tag>
          </template>
        </el-table-column>
        <el-table-column label="说明" prop="message" min-width="180" />
        <el-table-column label="是否可修复" width="92">
          <template #default="{ row }: { row: DoctorCheck }">{{ row.fixable ? "可修复" : "不可修复" }}</template>
        </el-table-column>
      </el-table>
    </el-card>

    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">环境信息</span>
          <el-button :icon="CopyDocument" :disabled="!report" @click="exportReport">导出报告</el-button>
        </div>
      </template>

      <div v-loading="reportLoading" class="report">
        <template v-if="report">
          <el-descriptions
            v-for="group in REPORT_GROUPS"
            :key="group.key"
            class="report-group"
            :title="group.label"
            :column="1"
            border
          >
            <el-descriptions-item v-if="groupEntries(group.key).length === 0" label="内容">
              暂无信息
            </el-descriptions-item>
            <el-descriptions-item v-for="[name, value] in groupEntries(group.key)" :key="name" :label="name">
              <span class="mono">{{ value }}</span>
            </el-descriptions-item>
          </el-descriptions>
        </template>
        <el-empty v-else-if="!reportLoading" description="暂无环境信息" :image-size="80" />
      </div>
    </el-card>

    <el-dialog v-model="exportVisible" title="导出报告" width="620px" align-center>
      <p class="export-hint">自动复制到剪贴板失败，请在下面的文本框中全选后手动复制。</p>
      <el-input :model-value="exportText" type="textarea" :rows="16" readonly class="mono" />
      <template #footer>
        <el-button @click="exportVisible = false">关闭</el-button>
        <el-button type="primary" @click="exportReport">再试一次复制</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.report {
  min-height: 80px;
}

.export-hint {
  margin: 0 0 12px;
}
</style>
