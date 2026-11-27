<template>
  <div class="quota">
    <span class="quota-text">{{ text }}</span>
    <a-progress v-if="max > 0" :percent="percent" size="small" :show-info="false" />
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 租户配额单元格（用户数 / 存储量）
//
// 为什么不是直接用 a-progress 的 format：line 模式的文字是绝对定位在进度条右端，
// 列宽不够时会横向溢出、压到右侧相邻列上。这里把文字和进度条拆成两行。
// =============================================================================

import { computed } from 'vue';

const props = defineProps<{
  /** 已用量。 */
  used: number;
  /** 上限；0 表示不限。 */
  max: number;
  /** 已格式化好的展示文案（含单位/不限字样）。 */
  text: string;
}>();

const percent = computed(() =>
  props.max > 0 ? Math.min(100, Math.round((props.used / props.max) * 100)) : 0,
);
</script>

<style scoped>
.quota {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.quota-text {
  font-size: 12px;
  color: var(--ad-color-text-secondary);
}
</style>
