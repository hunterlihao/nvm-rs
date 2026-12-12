<script setup lang="ts">
import { store } from "../composables/store";
</script>

<template>
  <transition name="el-fade-in-linear">
    <div v-if="store.busyShown" class="task-banner" role="status" aria-live="polite">
      <el-progress
        class="task-banner__progress"
        :percentage="store.hasProgress ? store.progressPercent : 100"
        :indeterminate="!store.hasProgress"
        :duration="3"
        :stroke-width="8"
        :show-text="store.hasProgress"
      />
      <span class="task-banner__text">{{ store.progressText }}</span>
    </div>
  </transition>
</template>
