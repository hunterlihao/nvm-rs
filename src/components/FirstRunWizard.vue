<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { FolderOpened } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { FirstRunInfo, Mode } from "../lib/types";
import { pickDirectory } from "../composables/directory";
import { showError } from "../composables/feedback";
import { store } from "../composables/store";
import { errorMessage } from "../utils";

const props = defineProps<{ modelValue: boolean }>();
const emit = defineEmits<{ "update:modelValue": [value: boolean] }>();

/** 可选的运行模式 */
const MODES: ReadonlyArray<{ value: Mode; label: string; description: string }> = [
  { value: "shim", label: "shim（推荐）", description: "支持按目录自动切换" },
  { value: "link", label: "link", description: "零延迟，直接指向当前版本" },
];

const info = ref<FirstRunInfo | null>(null);
const loading = ref(false);
const loadError = ref("");
const mode = ref<Mode>("shim");
const root = ref("");

const conflicts = computed(() => info.value?.conflicts ?? []);

const officialNodeText = computed(() => {
  const version = info.value?.officialNode;
  return version ? `检测到系统中已安装官方 Node.js ${version}。` : "未检测到官方 Node.js。";
});

async function load(): Promise<void> {
  loading.value = true;
  loadError.value = "";
  try {
    info.value = await api.firstRunCheck();
  } catch (err) {
    showError(err);
    loadError.value = errorMessage(err);
  } finally {
    loading.value = false;
  }
}

async function chooseRoot(): Promise<void> {
  const picked = await pickDirectory();
  // 用户取消选择时返回 null，保留已填写的内容
  if (picked) root.value = picked;
}

async function finish(): Promise<void> {
  const status = await store.runAction(() => api.applyFirstRun(mode.value, root.value.trim()));
  if (!status) return;
  store.setStatus(status);
  ElMessage.success("初始设置已完成");
  emit("update:modelValue", false);
}

watch(
  () => props.modelValue,
  (visible) => {
    if (visible) void load();
  },
  { immediate: true },
);
</script>

<template>
  <el-dialog
    :model-value="props.modelValue"
    title="欢迎使用 NVM-RS"
    width="560px"
    align-center
    :show-close="false"
    :close-on-click-modal="false"
    :close-on-press-escape="false"
    @update:model-value="emit('update:modelValue', $event)"
  >
    <div v-loading="loading" class="wizard">
      <p class="wizard__intro">首次运行需要完成两项设置：运行模式和安装根目录。</p>

      <el-alert v-if="loadError" type="error" show-icon :closable="false" title="环境信息读取失败">
        {{ loadError }}
        <el-button link type="primary" @click="load">重试</el-button>
      </el-alert>

      <template v-else-if="info">
        <p v-if="conflicts.length > 0" class="wizard__section">检测到 {{ conflicts.length }} 个可能冲突的项目：</p>
        <el-alert v-for="conflict in conflicts" :key="conflict" type="warning" show-icon :closable="false" :title="conflict" />
        <el-alert
          v-if="conflicts.length === 0"
          type="success"
          show-icon
          :closable="false"
          title="未检测到会与 NVM-RS 冲突的程序或环境变量"
        />
        <el-alert type="info" show-icon :closable="false" :title="officialNodeText" />
      </template>

      <el-form class="wizard__form" label-position="top" @submit.prevent>
        <el-form-item label="运行模式">
          <el-radio-group v-model="mode" class="mode-group" :disabled="store.busy">
            <el-radio v-for="item in MODES" :key="item.value" :value="item.value" border>
              <span class="mode-radio__label">{{ item.label }}</span>
              <span class="mode-radio__desc">{{ item.description }}</span>
            </el-radio>
          </el-radio-group>
        </el-form-item>
        <el-form-item label="安装根目录">
          <div class="root-row">
            <el-input v-model="root" placeholder="留空使用默认目录" :disabled="store.busy" />
            <el-button :icon="FolderOpened" :disabled="store.busy" @click="chooseRoot">选择目录</el-button>
          </div>
        </el-form-item>
      </el-form>
    </div>

    <template #footer>
      <el-button @click="emit('update:modelValue', false)">稍后设置</el-button>
      <el-button type="primary" :loading="store.busy" @click="finish">完成设置</el-button>
    </template>
  </el-dialog>
</template>

<style scoped>
.wizard__intro,
.wizard__section {
  margin: 0;
  color: var(--el-text-color-regular);
}

.wizard__section {
  font-weight: 600;
}
</style>
