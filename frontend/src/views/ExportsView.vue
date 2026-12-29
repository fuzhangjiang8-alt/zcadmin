<template>
  <div class="page">
    <PageCard :title="t('exports.title')" :description="t('pages.exports')">
      <template #filters>
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
          :stale="!!query.data.value" :total="query.data.value?.page.total" @refresh="query.refetch()" />
      </template>
      <template #actions>
        <a-button
          v-if="selectedKeys.length > 0"
          danger
          :loading="deleting"
          @click="onDeleteSelected"
        >
          {{ t('exports.deleteSelected', { n: selectedKeys.length }) }}
        </a-button>
        <a-tag v-if="hasRunning" color="processing">{{ t('exports.running') }}</a-tag>
      </template>

      <a-table v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
        :data-source="tasks"
        :loading="loading"
        row-key="id"
        :row-selection="{ selectedRowKeys: selectedKeys, onChange: onSelectChange }"
        :pagination="{
          current: page,
          pageSize: size,
          total,
          showSizeChanger: true,
          showTotal: (total: number) => t('exports.total', { n: total }),
        }"
        @change="onTableChange"
      >
        <template #emptyText>
          <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'kind'">{{ kindText(record.kind) }}</template>
          <template v-else-if="column.key === 'status'">
            <a-tag :color="statusColor(record.status)">{{ statusText(record.status) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'totalRows'">
            {{ record.totalRows ?? '-' }}
            <a-tag v-if="record.truncated" color="warning">{{ t('exports.truncated') }}</a-tag>
          </template>
          <template v-else-if="column.key === 'error'">
            <span class="error">{{ record.error ?? '-' }}</span>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button
                v-if="record.status === 'success'"
                type="link"
                size="small"
                @click="download(record)"
              >
                {{ t('exports.download') }}
              </a-button>
              <a-button
                v-if="record.status === 'failed'"
                type="link"
                size="small"
                :loading="retryingId === record.id"
                @click="onRetry(record)"
              >
                {{ t('exports.retry') }}
              </a-button>
              <a-button type="link" size="small" @click="openDetail(record)">{{ t('exports.detail') }}</a-button>
              <a-popconfirm :title="t(inflight(record) ? 'exports.cancelConfirm' : 'exports.deleteConfirm')" @confirm="onDelete(record)">
                <a-button type="link" size="small" danger>{{ t(inflight(record) ? 'exports.cancelTask' : 'exports.delete') }}</a-button>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>

    <a-modal v-model:open="filterOpen" :title="t('exports.filterTitle')" :footer="null">
      <pre class="filter-json">{{ filterText }}</pre>
    </a-modal>
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
// =============================================================================
// 导出任务列表
//
// 异步导出的收尾页面：关闭触发页面后，仍能在这里找到任务、下载或删除。
// 有 pending/running 任务时每 3 秒自动刷新，全部结束后停止轮询。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { TablePaginationConfig } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import { settleBatch } from '../api/batch';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../components/layout/table';
import { formatDateTime } from '../utils/datetime';

interface ExportTaskVo {
  id: string;
  kind: string;
  keyword: string | null;
  status: string;
  fileName: string | null;
  totalRows: number | null;
  attempts: number;
  truncated: boolean;
  error: string | null;
  createdAt: string;
  finishedAt: string | null;
  filters: Record<string, unknown> | null;
}

import type { PageResult } from '../types/page';

const { t } = useI18n();
const queryClient = useQueryClient();
const filterOpen = ref(false);
const filterText = ref('');
const hasRunning = ref(false);

const { tools, page, size } = useSystemList('Exports');
const query = useQuery({
  queryKey: computed(() => ['export-tasks', page.value, size.value] as const),
  queryFn: ({ signal }) =>
    http.get<PageResult<ExportTaskVo>>(
      `/api/system/export-tasks?page=${page.value}&size=${size.value}`,
      signal,
    ),
  placeholderData: keepPreviousData,
  // 有排队/生成中的任务时每 3 秒轮询，全部结束后自动停止
  refetchInterval: computed(() => (hasRunning.value ? 3000 : false)),
});

const tasks = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);

watch(
  () => query.data.value?.data ?? [],
  (rows) => {
    hasRunning.value = rows.some((task) => task.status === 'pending' || task.status === 'running');
  },
  { immediate: true },
);

useValidPage(page, size, () => query.isPlaceholderData.value ? undefined : query.data.value?.page.total);
const columns = computed(() => [
  { title: t('exports.colKind'), dataIndex: 'kind', key: 'kind', width: 140 },
  { title: t('exports.colKeyword'), dataIndex: 'keyword', key: 'keyword', width: 140 },
  { title: t('exports.colStatus'), dataIndex: 'status', key: 'status', width: 100 },
  { title: t('exports.attempts'), dataIndex: 'attempts', key: 'attempts', width: 95 },
  { title: t('exports.colRows'), dataIndex: 'totalRows', key: 'totalRows', width: 150 },
  { title: t('exports.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('exports.colFinished'), dataIndex: 'finishedAt', key: 'finishedAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('exports.colError'), dataIndex: 'error', key: 'error' },
  { title: t('exports.colActions'), key: 'actions', width: 140, fixed: 'right' as const },
]);

/** 未完成任务删除后即撤销发布资格。 */
const inflight = (task: ExportTaskVo): boolean => ['pending', 'running'].includes(task.status);

const kindText = (kind: string): string =>
  ({ 'system.audit': t('exports.kindAudit'), 'system.users': t('exports.kindUsers') })[kind] ?? kind;

const statusText = (status: string): string =>
  ({ pending: t('exports.statusPending'), running: t('exports.statusRunning'), success: t('exports.statusSuccess'), failed: t('exports.statusFailed') })[status] ?? status;

const statusColor = (status: string): string =>
  ({ pending: 'default', running: 'processing', success: 'green', failed: 'red' })[status] ??
  'default';

function onTableChange(pagination: TablePaginationConfig): void {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}

function openDetail(task: ExportTaskVo): void {
  filterOpen.value = true;
  filterText.value = task.filters ? JSON.stringify(task.filters, null, 2) : t('exports.noFilters');
}

function download(task: ExportTaskVo): void {
  window.open(`/api/system/export-tasks/${task.id}/download`, '_blank');
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/export-tasks/${id}`),
  onSuccess: () => {
    message.success(t('exports.deleted'));
    void queryClient.invalidateQueries({ queryKey: ['export-tasks'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('exports.deleteFailed'));
  },
});

function onDelete(task: ExportTaskVo): void {
  deleteMutation.mutate(task.id);
}

const selectedKeys = ref<string[]>([]);
// 翻页或改变筛选后不沿用旧页勾选。
watch([page, size], () => { selectedKeys.value = []; });
const deleting = ref(false);
const retryingId = ref<string | null>(null);

function onSelectChange(keys: (string | number)[]): void {
  selectedKeys.value = keys.map(String);
}

/** 批量删除：后端只有单条接口，逐个调用并汇总结果。 */
async function deleteMany(ids: string[]): Promise<void> {
  if (ids.length === 0) return;
  deleting.value = true;
  try {
    const results = await settleBatch(ids, (id) => http.delete(`/api/system/export-tasks/${id}`));
    const failed = results.filter((r) => r.status === 'rejected').length;
    const ok = ids.length - failed;
    if (failed === 0) {
      message.success(t('exports.deletedMany', { n: ok }));
    } else {
      message.warning(t('exports.deletedPartial', { ok, failed }));
    }
    selectedKeys.value = [];
    await queryClient.invalidateQueries({ queryKey: ['export-tasks'] });
  } finally {
    deleting.value = false;
  }
}

function onDeleteSelected(): void {
  const ids = [...selectedKeys.value];
  Modal.confirm({
    title: t('exports.deleteSelectedConfirm', { n: ids.length }),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    okButtonProps: { danger: true },
    onOk: () => deleteMany(ids),
  });
}

/**
 * 失败任务重试：后端没有 retry 接口，用原任务的 kind / keyword / filters 重新建一个任务，
 * 语义上等价于「按同样条件再导一次」。
 */
async function onRetry(task: ExportTaskVo): Promise<void> {
  retryingId.value = task.id;
  try {
    await http.post('/api/system/export-tasks', {
      kind: task.kind,
      keyword: task.keyword,
      // 创建接口接收顶层字段；只恢复已声明条件，避免快照覆盖类型。
      resourceType: task.filters?.resourceType,
      ip: task.filters?.ip,
      userAgent: task.filters?.userAgent,
      from: task.filters?.from,
      to: task.filters?.to,
    });
    message.success(t('exports.retried'));
    await queryClient.invalidateQueries({ queryKey: ['export-tasks'] });
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('exports.retryFailed'));
  } finally {
    retryingId.value = null;
  }
}
</script>

<style scoped>
.filter-json {
  margin: 0;
  max-height: 420px;
  overflow: auto;
  font-size: 12px;
  background: #f8fafc;
  padding: 12px;
  border-radius: 6px;
}
</style>

<style scoped>

.error {
  color: #dc2626;
  font-size: 12px;
}
</style>
