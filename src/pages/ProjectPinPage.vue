<script setup lang="ts">
import { ref } from "vue";
import { ElMessage } from "element-plus";
import { FolderOpened, Promotion } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { PinDetection } from "../lib/types";
import { pickDirectory } from "../composables/directory";
import { showError } from "../composables/feedback";
import { store } from "../composables/store";

const FILE_OPTIONS = [
  { value: ".nvmrc", label: ".nvmrc" },
  { value: ".node-version", label: ".node-version" },
  { value: "package.json", label: "package.json" },
] as const;

const dir = ref("");
const picking = ref(false);
const detecting = ref(false);
const detection = ref<PinDetection | null>(null);
const hasDetected = ref(false);
const version = ref("");
const file = ref<string>(FILE_OPTIONS[0].value);

async function chooseDirectory(): Promise<void> {
  picking.value = true;
  const picked = await pickDirectory();
  picking.value = false;
  // 用户取消选择时返回 null，保留原来的目录
  if (!picked) return;
  dir.value = picked;
  await detect();
}

async function detect(): Promise<void> {
  if (!dir.value) return;
  detecting.value = true;
  try {
    detection.value = await api.detectProject(dir.value);
    hasDetected.value = true;
  } catch (err) {
    showError(err);
  } finally {
    detecting.value = false;
  }
}

async function submit(): Promise<void> {
  const projectDir = dir.value.trim();
  if (!projectDir) {
    ElMessage.warning("请先选择项目目录");
    return;
  }
  const requested = version.value.trim();
  const message = await store.runAction(() => api.pinVersion(projectDir, requested || null, file.value));
  if (message === undefined) return;
  ElMessage.success(message || `已把版本写入 ${file.value}`);
  await detect();
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">选择项目目录</span>
          <span class="muted">选择后会自动检测项目中声明的 Node 版本</span>
        </div>
      </template>
      <div class="toolbar">
        <el-input v-model="dir" class="toolbar__grow" placeholder="请选择项目目录" readonly />
        <el-button :icon="FolderOpened" :loading="picking" :disabled="store.busy" @click="chooseDirectory">
          选择目录
        </el-button>
        <el-button :loading="detecting" :disabled="store.busy || !dir" @click="detect">重新检测</el-button>
      </div>
      <el-descriptions v-if="hasDetected" :column="1" border class="pin-result">
        <el-descriptions-item label="版本来源">
          {{ detection?.source ?? "未检测到版本声明" }}
        </el-descriptions-item>
        <el-descriptions-item label="要求的版本">
          {{ detection?.requested ?? "—" }}
        </el-descriptions-item>
      </el-descriptions>
    </el-card>

    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">固定版本</span>
          <span class="muted">把版本号写入项目中的版本文件</span>
        </div>
      </template>
      <el-form label-width="90px" label-position="left" class="pin-form" @submit.prevent>
        <el-form-item label="版本号">
          <el-input
            v-model="version"
            placeholder="留空表示使用当前默认版本"
            clearable
            :disabled="store.busy"
            @keyup.enter="submit"
          />
        </el-form-item>
        <el-form-item label="写入文件">
          <el-select v-model="file" class="pin-form__select" :disabled="store.busy">
            <el-option v-for="option in FILE_OPTIONS" :key="option.value" :label="option.label" :value="option.value" />
          </el-select>
        </el-form-item>
        <el-form-item>
          <el-button type="primary" :icon="Promotion" :disabled="store.busy" @click="submit">提交</el-button>
        </el-form-item>
      </el-form>
    </el-card>
  </div>
</template>

<style scoped>
.pin-result {
  margin-top: 16px;
}

.pin-form {
  max-width: 560px;
}

.pin-form__select {
  width: 240px;
}
</style>
