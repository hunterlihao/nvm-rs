<script setup lang="ts">
import { reactive, ref } from "vue";
import { ElMessage } from "element-plus";
import { Delete, Plus } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { AliasItem } from "../lib/types";
import { confirmDialog, showError } from "../composables/feedback";
import { store } from "../composables/store";
import { usePageLoader } from "../composables/usePageLoader";

const aliases = ref<AliasItem[]>([]);
const loading = ref(false);

async function loadAliases(): Promise<void> {
  loading.value = true;
  try {
    aliases.value = await api.listAliases();
  } catch (err) {
    showError(err);
  } finally {
    loading.value = false;
  }
}

const { reload } = usePageLoader(loadAliases);

const dialogVisible = ref(false);
const form = reactive({ name: "", version: "" });

function openCreate(): void {
  form.name = "";
  form.version = "";
  dialogVisible.value = true;
}

async function submit(): Promise<void> {
  const name = form.name.trim();
  const version = form.version.trim();
  if (!name || !version) {
    ElMessage.warning("请填写别名名称和指向的版本");
    return;
  }
  const created = await store.runAction(() => api.addAlias(name, version));
  if (!created) return;
  dialogVisible.value = false;
  ElMessage.success(`已添加别名 ${created.name}`);
  await reload();
}

async function remove(row: AliasItem): Promise<void> {
  const confirmed = await confirmDialog(`确定要删除别名 ${row.name} 吗？`, "删除别名", {
    confirmButtonText: "删除",
    confirmButtonType: "danger",
  });
  if (!confirmed) return;
  const count = await store.runAction(() => api.removeAliases([row.name]));
  if (count === undefined) return;
  ElMessage.success(`已删除 ${count ?? 0} 个别名`);
  await reload();
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">别名</span>
          <el-button type="primary" :icon="Plus" :disabled="store.busy" @click="openCreate">新增别名</el-button>
        </div>
      </template>
      <el-table v-loading="loading" :data="aliases" row-key="name" empty-text="暂无别名">
        <el-table-column label="名称" min-width="120">
          <template #default="{ row }: { row: AliasItem }">
            <span class="mono">{{ row.name }}</span>
          </template>
        </el-table-column>
        <el-table-column label="指向的版本" min-width="120">
          <template #default="{ row }: { row: AliasItem }">
            <span class="mono">{{ row.version }}</span>
          </template>
        </el-table-column>
        <el-table-column label="操作" width="76" fixed="right">
          <template #default="{ row }: { row: AliasItem }">
            <el-button link type="danger" :icon="Delete" :disabled="store.busy" @click="remove(row)">删除</el-button>
          </template>
        </el-table-column>
      </el-table>
    </el-card>

    <el-dialog v-model="dialogVisible" title="新增别名" width="420px" align-center>
      <el-form label-width="90px" @submit.prevent>
        <el-form-item label="名称">
          <el-input v-model="form.name" placeholder="例如 default、node" :disabled="store.busy" @keyup.enter="submit" />
        </el-form-item>
        <el-form-item label="版本号">
          <el-input
            v-model="form.version"
            placeholder="例如 22.14.0、lts/iron"
            :disabled="store.busy"
            @keyup.enter="submit"
          />
        </el-form-item>
      </el-form>
      <template #footer>
        <el-button @click="dialogVisible = false">取消</el-button>
        <el-button type="primary" :loading="store.busy" @click="submit">确定</el-button>
      </template>
    </el-dialog>
  </div>
</template>
