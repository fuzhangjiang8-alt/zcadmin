<template>
  <a-card :bordered="false" :title="t('outboxAdmin.title')" class="section-card">
    <template #extra>
      <a-space>
        <a-select
          v-model:value="statusFilter"
          :placeholder="t('outboxAdmin.statusFilter')"
          allow-clear
          style="width: 160px"
        >
          <a-select-option value="pending">{{ t('outboxAdmin.statusPending') }}</a-select-option>
          <a-select-option value="dead">{{ t('outboxAdmin.statusDead') }}</a-select-option>
          <a-select-option value="published">{{ t('outboxAdmin.statusPublished') }}</a-select-option>
        </a-select>
        <a-button :loading="isFetching" @click="() => query.refetch()">{{ t('common.refresh') }}</a-button>
      </a-space>
    </template>
    <a-alert v-if="query.isError.value" type="warning" show-icon :message="t(query.data.value ? 'common.staleData' : 'common.loadError')" />
    <a-table v-if="query.data.value || isFetching" :scroll="{ x: 'max-content' }"
      :columns="columns"
      :data-source="events"
      :loading="isFetching"
      :pagination="false"
      row-key="id"
      size="small"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'status'">
          <a-tag :color="statusColor(record.status)">{{ statusLabel(record.status) }}</a-tag>
        </template>
        <template v-else-if="column.key === 'lastError'">
          <span class="error-text">{{ record.lastError ?? '-' }}</span>
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-popconfirm
            v-if="record.status === 'dead' || record.status === 'pending'"
            :title="t('outboxAdmin.retry')"
            @confirm="retry(record.id)"
          >
            <a-button type="link" size="small">{{ t('outboxAdmin.retry') }}</a-button>
          </a-popconfirm>
        </template>
      </template>
    </a-table>
  </a-card>
</template>

<script setup lang="ts">
// Outbox 事件监控面板（P1-6）：按状态查看事件积压/死信并人工重试（挂入运维监控页）。
import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { formatDateTime } from '../../utils/datetime';

const { t } = useI18n();
const queryClient = useQueryClient();
const statusFilter = ref<string | undefined>(undefined);

interface OutboxEvent {
  id: string; topic: string; status: string; attempts: number;
  lastError?: string | null; createdAt: string;
}

const query = useQuery({
  queryKey: ['outbox-events', statusFilter],
  queryFn: ({ signal }) => {
    const qs = statusFilter.value ? `?status=${encodeURIComponent(statusFilter.value)}` : '';
    return http.get<OutboxEvent[]>(`/api/system/outbox/events${qs}`, signal);
  },
});
const events = computed(() => query.data.value ?? []);
const isFetching = computed(() => query.isFetching.value);

const columns = computed(() => [
  { title: t('outboxAdmin.topic'), dataIndex: 'topic', key: 'topic' },
  { title: t('outboxAdmin.statusFilter'), dataIndex: 'status', key: 'status', width: 110 },
  { title: t('outboxAdmin.attempts'), dataIndex: 'attempts', key: 'attempts', width: 100 },
  { title: t('outboxAdmin.lastError'), key: 'lastError', ellipsis: true },
  { title: t('common.createdAt'), dataIndex: 'createdAt', key: 'createdAt', width: 170,
    customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('common.actions'), key: 'actions', width: 90 },
]);

function statusColor(status: string): string {
  return status === 'published' ? 'green' : status === 'dead' ? 'red' : 'orange';
}
function statusLabel(status: string): string {
  return status === 'published' ? t('outboxAdmin.statusPublished')
    : status === 'dead' ? t('outboxAdmin.statusDead')
    : status === 'processing' ? t('outboxAdmin.statusProcessing')
    : t('outboxAdmin.statusPending');
}

const retryMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/outbox/events/${id}/retry`),
  onSuccess: async () => {
    message.success(t('outboxAdmin.retry'));
    await queryClient.invalidateQueries({ queryKey: ['outbox-events'] });
  },
  onError: (error) => message.error(error instanceof ApiError ? error.message : t('outboxAdmin.retry')),
});
function retry(id: string): void { retryMutation.mutate(id); }
</script>

<style scoped>
.error-text { color: var(--error, #cf1322); }
</style>
