<!-- 后台任务中心：周期水位仅代表当前周期最后一次尝试，不推断执行历史或显示原始错误。 -->
<template>
  <a-space style="margin-bottom: 12px">
    <a-tag :color="tone(data.status)">{{ t(`ops.${data.status}`) }}</a-tag>
    <a-button size="small" :loading="loading" @click="emit('reload')">{{ t('common.refresh') }}</a-button>
  </a-space>
  <a-table v-if="data.runs?.length" :data-source="data.runs" size="small" :pagination="false" row-key="jobKey"
    :columns="columns" :scroll="{ x: 800 }" style="margin-bottom: 16px">
    <template #bodyCell="{ column, record }">
      <template v-if="column.key === 'job'">{{ t(`ops.jobNames.${record.jobKey}`) }}</template>
      <template v-else-if="column.key === 'state'">
        <a-tag :color="tone(record.status)">{{ t(`ops.run.${record.status}`) }}</a-tag>
        <a-tag v-if="record.stale" color="orange">{{ t('ops.run.late') }}</a-tag>
      </template>
      <template v-else-if="column.key === 'started'">{{ formatDateTime(record.startedAt) }}</template>
      <template v-else-if="column.key === 'finished'">{{ formatDateTime(record.finishedAt) }}</template>
    </template>
  </a-table>
</template>

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { formatDateTime } from '../../utils/datetime';
import type { OpsDetailVo } from './types';

defineProps<{ data: OpsDetailVo; loading: boolean }>();
const emit = defineEmits<{ reload: [] }>();
const { t } = useI18n();
const columns = computed(() => [
  { title: t('ops.run.name'), key: 'job', width: 145 },
  { title: t('ops.run.period'), dataIndex: 'periodKey', width: 110 },
  { title: t('ops.run.status'), key: 'state', width: 130 },
  { title: t('ops.run.start'), key: 'started', width: 165 },
  { title: t('ops.run.end'), key: 'finished', width: 165 },
  { title: t('ops.run.duration'), dataIndex: 'elapsedMs', width: 100 },
]);

/** 只有明确的成功才标绿。 */
function tone(status: string) {
  if (status === 'healthy' || status === 'succeeded') return 'green';
  if (status === 'failed' || status === 'unhealthy') return 'red';
  return status === 'unknown' ? 'default' : 'orange';
}
</script>
