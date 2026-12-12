<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { ElMessage } from "element-plus";
import { Download, Refresh, Search } from "@element-plus/icons-vue";
import * as api from "../lib/api";
import type { InstalledVersion, ReleaseInfo } from "../lib/types";
import { openDirectory } from "../composables/directory";
import { reportSwitch, reportTaskResults, showError } from "../composables/feedback";
import { store } from "../composables/store";
import { usePageLoader } from "../composables/usePageLoader";
import { errorMessage } from "../utils";

const formatBytes = api.formatBytes;
const PAGE_SIZES = [20, 50, 100];
const DEFAULT_PAGE_SIZE = 20;

const search = ref("");
const onlyLts = ref(false);
const showPrerelease = ref(false);
const releases = ref<ReleaseInfo[]>([]);
const releasesLoading = ref(false);
const releasesError = ref("");
const page = ref(1);
const pageSize = ref(DEFAULT_PAGE_SIZE);
const customVersion = ref("");

const uninstallTarget = ref<InstalledVersion | null>(null);
const uninstallPurge = ref(false);
const uninstallVisible = computed({
  get: () => uninstallTarget.value !== null,
  set: (value: boolean) => {
    if (!value) uninstallTarget.value = null;
  },
});

const totalInstalledSize = computed(() => store.state.installed.reduce((sum, item) => sum + item.sizeBytes, 0));

/** 读取可安装版本列表。失败时提示错误并在卡片内显示警告，不影响已安装版本卡片的使用。 */
async function loadReleases(): Promise<void> {
  releasesLoading.value = true;
  try {
    releases.value = await api.listReleases();
    releasesError.value = "";
  } catch (err) {
    showError(err);
    releasesError.value = errorMessage(err);
  } finally {
    releasesLoading.value = false;
  }
}

const { reload } = usePageLoader(loadReleases);

const filteredReleases = computed(() => {
  const keyword = search.value.trim().toLowerCase();
  return releases.value.filter((release) => {
    if (onlyLts.value && !release.lts) return false;
    if (!showPrerelease.value && release.prerelease) return false;
    if (!keyword) return true;
    return release.version.toLowerCase().includes(keyword) || (release.lts ?? "").toLowerCase().includes(keyword);
  });
});

const pagedReleases = computed(() => {
  const start = (page.value - 1) * pageSize.value;
  return filteredReleases.value.slice(start, start + pageSize.value);
});

watch([search, onlyLts, showPrerelease, pageSize], () => {
  page.value = 1;
});

// 筛选条件变化后，当前页可能已经超出范围
watch([filteredReleases, pageSize], () => {
  const maxPage = Math.max(1, Math.ceil(filteredReleases.value.length / pageSize.value));
  if (page.value > maxPage) page.value = maxPage;
});

function isDefault(row: InstalledVersion): boolean {
  const status = store.state.status;
  // 解除接管或暂停管理时不标记默认版本，避免显示过期的默认项
  if (!status?.enabled) return false;
  return row.active || row.version === status.activeVersion;
}

function rowClassName({ row }: { row: InstalledVersion }): string {
  return isDefault(row) ? "default-row" : "";
}

async function install(version: string, force = false): Promise<void> {
  const results = await store.runAction(() => api.installVersions([version], force, true), { long: true });
  if (!results) return;
  reportTaskResults(results);
  await reload();
}

async function installCustom(): Promise<void> {
  const version = customVersion.value.trim();
  if (!version) {
    ElMessage.warning("请输入要安装的版本");
    return;
  }
  await install(version);
  customVersion.value = "";
}

async function setDefault(row: InstalledVersion): Promise<void> {
  const report = await store.runAction(() => api.useVersion(row.version, false));
  if (report) reportSwitch(report);
}

function askUninstall(row: InstalledVersion): void {
  uninstallPurge.value = false;
  uninstallTarget.value = row;
}

async function confirmUninstall(): Promise<void> {
  const target = uninstallTarget.value;
  if (!target) return;
  const results = await store.runAction(() => api.uninstallVersions([target.version], uninstallPurge.value), {
    long: true,
  });
  if (!results) return;
  uninstallTarget.value = null;
  reportTaskResults(results);
  await reload();
}
</script>

<template>
  <div class="page">
    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">已安装版本</span>
          <span class="muted">
            共 {{ store.state.installed.length }} 个，占用 {{ formatBytes(totalInstalledSize) }}
          </span>
        </div>
      </template>

      <el-table
        v-loading="!store.state.initialized"
        :data="store.state.installed"
        row-key="version"
        :row-class-name="rowClassName"
        empty-text="暂无已安装版本，请在下方选择一个版本安装"
      >
        <el-table-column label="版本号" width="122">
          <template #default="{ row }: { row: InstalledVersion }">
            <span class="inline-gap">
              <span class="mono">{{ row.version }}</span>
              <el-tag v-if="isDefault(row)" type="success" size="small">默认</el-tag>
            </span>
          </template>
        </el-table-column>
        <el-table-column label="LTS 代号" width="76">
          <template #default="{ row }: { row: InstalledVersion }">{{ row.lts ?? "—" }}</template>
        </el-table-column>
        <el-table-column label="npm 版本" width="80">
          <template #default="{ row }: { row: InstalledVersion }">{{ row.npm ?? "—" }}</template>
        </el-table-column>
        <el-table-column label="安装目录" min-width="104">
          <template #default="{ row }: { row: InstalledVersion }">
            <el-tooltip :content="row.path" placement="top">
              <span class="mono ellipsis-start">{{ row.path }}</span>
            </el-tooltip>
          </template>
        </el-table-column>
        <el-table-column label="占用空间" width="76">
          <template #default="{ row }: { row: InstalledVersion }">{{ formatBytes(row.sizeBytes) }}</template>
        </el-table-column>
        <el-table-column label="操作" width="188" fixed="right">
          <template #default="{ row }: { row: InstalledVersion }">
            <span class="table-actions">
              <el-button
                link
                type="primary"
                :disabled="store.busy || !store.state.status?.enabled || isDefault(row)"
                @click="setDefault(row)"
              >
                设为默认
              </el-button>
              <el-button link :disabled="store.busy" @click="openDirectory(row.path)">打开目录</el-button>
              <el-button link type="danger" :disabled="store.busy" @click="askUninstall(row)">卸载</el-button>
            </span>
          </template>
        </el-table-column>
      </el-table>
    </el-card>

    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">可安装版本</span>
          <div class="toolbar">
            <el-input
              v-model="search"
              class="toolbar__search"
              placeholder="搜索版本号或 LTS 代号"
              clearable
              :prefix-icon="Search"
            />
            <el-switch v-model="onlyLts" active-text="只看 LTS" />
            <el-switch v-model="showPrerelease" active-text="显示预发布版本" />
            <el-button :icon="Refresh" :loading="releasesLoading" :disabled="store.busy" @click="reload">刷新</el-button>
            <el-button type="primary" plain :icon="Download" :disabled="store.busy" @click="install('latest')">
              安装最新版 LTS
            </el-button>
          </div>
        </div>
      </template>

      <el-alert v-if="releasesError" type="warning" show-icon :closable="false" class="releases-alert">
        <template #title>
          无法获取可安装版本列表：{{ releasesError }}。已安装版本的功能不受影响，可以点击"刷新"重试。
        </template>
      </el-alert>

      <el-table v-loading="releasesLoading" :data="pagedReleases" row-key="version" empty-text="没有符合条件的版本">
        <el-table-column label="版本号" min-width="136">
          <template #default="{ row }: { row: ReleaseInfo }">
            <span class="inline-gap">
              <span class="mono">{{ row.version }}</span>
              <el-tag v-if="row.prerelease" type="info" size="small">预发布</el-tag>
            </span>
          </template>
        </el-table-column>
        <el-table-column label="LTS 代号" width="92">
          <template #default="{ row }: { row: ReleaseInfo }">
            <el-tag v-if="row.lts" type="success" effect="plain">{{ row.lts }}</el-tag>
            <span v-else>—</span>
          </template>
        </el-table-column>
        <el-table-column label="npm 版本" width="80">
          <template #default="{ row }: { row: ReleaseInfo }">{{ row.npm ?? "—" }}</template>
        </el-table-column>
        <el-table-column label="发布日期" prop="date" width="100" />
        <el-table-column label="安全更新" width="86">
          <template #default="{ row }: { row: ReleaseInfo }">
            <el-tag v-if="row.security" type="danger" effect="plain">安全更新</el-tag>
            <span v-else>—</span>
          </template>
        </el-table-column>
        <el-table-column label="状态" width="76">
          <template #default="{ row }: { row: ReleaseInfo }">
            <el-tag v-if="row.installed" type="success">已安装</el-tag>
            <el-tag v-else-if="row.cached" type="warning">已缓存</el-tag>
            <el-tag v-else type="info">未安装</el-tag>
          </template>
        </el-table-column>
        <el-table-column label="操作" width="88" fixed="right">
          <template #default="{ row }: { row: ReleaseInfo }">
            <el-button v-if="row.installed" size="small" :disabled="store.busy" @click="install(row.version, true)">
              重新安装
            </el-button>
            <el-button v-else size="small" type="primary" plain :disabled="store.busy" @click="install(row.version)">
              安装
            </el-button>
          </template>
        </el-table-column>
      </el-table>

      <div class="pagination-row">
        <el-pagination
          v-model:current-page="page"
          v-model:page-size="pageSize"
          :total="filteredReleases.length"
          :page-sizes="PAGE_SIZES"
          layout="total, sizes, prev, pager, next, jumper"
          background
        />
      </div>
    </el-card>

    <el-card shadow="never">
      <template #header>
        <div class="card__header">
          <span class="card__title">自定义安装</span>
          <span class="muted">可以填写完整的版本号、主版本号，或 LTS 代号</span>
        </div>
      </template>
      <div class="toolbar">
        <el-input
          v-model="customVersion"
          class="toolbar__search"
          placeholder="例如 22.14.0、20、lts/iron、lts/-1"
          clearable
          :disabled="store.busy"
          @keyup.enter="installCustom"
        />
        <el-button type="primary" :icon="Download" :disabled="store.busy" @click="installCustom">安装</el-button>
      </div>
    </el-card>

    <el-dialog v-model="uninstallVisible" title="卸载版本" width="420px" align-center>
      <p class="uninstall-text">
        确定要卸载版本 <strong class="mono">{{ uninstallTarget?.version }}</strong> 吗？卸载后对应的安装目录会被删除。
      </p>
      <el-checkbox v-model="uninstallPurge">同时删除缓存包</el-checkbox>
      <template #footer>
        <el-button @click="uninstallTarget = null">取消</el-button>
        <el-button type="danger" :loading="store.busy" @click="confirmUninstall">卸载</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.releases-alert {
  margin-bottom: 12px;
}

.uninstall-text {
  margin: 0 0 12px;
}
</style>
