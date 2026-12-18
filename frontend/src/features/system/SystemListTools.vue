<template>
  <div class="tools">
    <a-button v-if="state.filtered || state.searchText" type="link" size="small" @click="state.clearFilters()">
      {{ t('systemUi.clear') }}
    </a-button>
    <span v-if="total !== undefined" class="count">{{ t('systemUi.records', { n: total }) }}</span>
    <a-tooltip :title="t('common.refresh')">
      <a-button type="text" :loading="loading" :aria-label="t('common.refresh')" @click="emit('refresh')">
        <template #icon><ReloadOutlined /></template>
      </a-button>
    </a-tooltip>
    <a-popover trigger="click" placement="bottomRight">
      <template #content>
        <div class="prefs">
          <a-checkbox :checked="state.compact" @change="toggleDensity">{{ t('systemUi.dense') }}</a-checkbox>
          <strong>{{ t('common.columnSettings') }}</strong>
          <a-checkbox v-for="col in options" :key="col.key" :checked="!state.hidden.includes(col.key)" @change="toggle(col.key)">{{ col.title }}</a-checkbox>
          <a-button type="link" size="small" @click="state.resetView()">{{ t('systemUi.restore') }}</a-button>
        </div>
      </template>
      <a-button type="text" :title="t('systemUi.view')" :aria-label="t('systemUi.view')" :class="{ customized: state.compact || state.hidden.length }">
        <template #icon><SettingOutlined /></template>
      </a-button>
    </a-popover>
  </div>
  <a-alert v-if="failed" type="warning" show-icon class="failure" :message="t(stale ? 'common.staleData' : 'common.loadError')">
    <template #action><a-button size="small" :loading="loading" @click="emit('refresh')">{{ t('common.refresh') }}</a-button></template>
  </a-alert>
</template>

<script setup lang="ts">
// 表格设置只改变本次会话的展示，不变更表格数据或写权限。
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { ReloadOutlined, SettingOutlined } from '@ant-design/icons-vue';
import type { useSystemList } from './useSystemList';
const props = defineProps<{
  state: ReturnType<typeof useSystemList>['tools'];
  columns: { key: string; title: string }[];
  loading: boolean; failed: boolean; stale: boolean; total?: number;
}>();
const emit = defineEmits<{ refresh: [] }>();
const { t } = useI18n();
const options = computed(() => props.columns.slice(1).filter(col => !['actions', 'detail'].includes(col.key)));
function toggleDensity() {
  const state = props.state;
  state.compact = !state.compact;
}
// 表格主标识和操作列固定，清空筛选不会恢复这些显示设置。
function toggle(key: string) {
  const state = props.state;
  state.hidden = state.hidden.includes(key) ? state.hidden.filter(k => k !== key) : [...state.hidden, key];
}
</script>

<style scoped>
.tools { margin-inline-start: auto; display: flex; align-items: center; gap: 4px; }
.count { color: var(--ad-color-text-secondary); font-size: 13px; font-variant-numeric: tabular-nums; margin: 0 6px; }
.customized { color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }
.prefs { min-width: 154px; display: grid; gap: 8px; max-height: 65dvh; overflow-y: auto; }
.prefs strong { padding-top: 8px; border-top: 1px solid var(--ad-border); font-size: 12px; color: var(--ad-color-text-secondary); }
.prefs :deep(.ant-checkbox-wrapper) { margin-inline-start: 0; }
.failure { flex: 1 0 100%; }
</style>
