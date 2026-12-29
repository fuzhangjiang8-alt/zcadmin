<!-- 手工采样按顺序等距展示，曲线与阈值使用同一刻度，不插补缺失的设备读数。 -->
<template>
  <div class="trend">
    <strong>{{ t('iot.trend') }} · {{ unit }}</strong>
    <div>{{ t('iot.upper_limit') }} {{ limit }} · {{ t('iot.range') }} {{ low }} – {{ high }}</div>
    <svg viewBox="0 0 400 124" role="img" :aria-label="t('iot.trend')">
      <line x1="6" x2="394" :y1="y(limit)" :y2="y(limit)" stroke="#da4747" stroke-dasharray="5 4" />
      <polyline :points="points.map(p => p.x + ',' + p.y).join(' ')" fill="none" stroke="#3266df" stroke-width="2" />
      <circle v-for="p in points" :key="p.id" :cx="p.x" :cy="p.y" r="3" :fill="p.value > limit ? '#cb3535' : '#3266df'">
        <title>{{ new Date(p.created_at).toLocaleString(locale) }} · {{ p.value }} {{ unit }}</title>
      </circle>
    </svg>
    <small>{{ t('iot.order') }}</small>
  </div>
</template>
<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import type { components } from '../../types/api';
const props = defineProps<{ rows: components['schemas']['ReadingView'][]; limit: number; unit: string }>();
const { t, locale } = useI18n();
const low = computed(() => Math.min(...props.rows.map(r => r.value)));
const high = computed(() => Math.max(...props.rows.map(r => r.value)));
// 同一读数与上限重合时居中，保留单个点。
function y(value: number) {
  const max = Math.max(high.value, props.limit);
  const min = Math.min(low.value, props.limit);
  return min === max ? 62 : 8 + (max - value) * 108 / (max - min);
}
const points = computed(() => props.rows.map((_, i, all) => {
  const row = all[all.length - 1 - i];
  return { ...row, y: y(row.value), x: all.length === 1 ? 200 : 8 + i * 384 / (all.length - 1) };
}));
</script>
<style scoped>
.trend { padding: 14px; margin-bottom: 12px; background: rgba(96, 142, 230, .08); border-radius: 12px; }
svg { display: block; width: 100%; margin-top: 12px; }
</style>
