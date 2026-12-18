<template>
  <div class="page">
    <PageCard :title="t('notices.title')" :description="t('pages.notices')">
      <template #filters>
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('notices.searchPlaceholder')"
          allow-clear
          style="width: 260px"
          @search="onSearch"
        />
        <a-select
          v-perm="PERMS.NOTICE_ADD"
          v-model:value="statusFilter"
          :options="statusOptions"
          style="width: 140px"
          @change="onFilterChange"
        />
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
          :stale="!!query.data.value" :total="query.data.value?.page.total" @refresh="query.refetch()" />
      </template>
      <template #actions>
        <a-button
          v-if="selectedKeys.length > 0"
          v-perm="PERMS.NOTICE_ADD"
          danger
          :loading="deleting"
          @click="onDeleteSelected"
        >
          {{ t('notices.deleteSelected', { n: selectedKeys.length }) }}
        </a-button>
        <a-button v-perm="PERMS.AUDIT_ALERT" @click="channelsOpen = true">
          {{ t('notifyChannel.manage') }}
        </a-button>
        <a-button v-perm="PERMS.NOTICE_ADD" type="primary" @click="createOpen = true">
          {{ t('notices.publish') }}
        </a-button>
      </template>

      <a-table v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
        :data-source="notices"
        :loading="loading"
        row-key="id"
        :row-selection="{ selectedRowKeys: selectedKeys, onChange: onSelectChange }"
        :pagination="{
          current: page,
          pageSize: size,
          total,
          showSizeChanger: true,
          showTotal: (total: number) => t('notices.total', { n: total }),
        }"
        @change="onTableChange"
      >
        <template #emptyText>
          <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'level'">
            <a-tag :color="levelColor(record.level)">{{ levelText(record.level) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'noticeStatus'">
            <a-tag :color="record.status === 'published' ? 'green' : 'default'">
              {{ record.status === 'published' ? t('notices.statusPublished') : t('notices.statusDraft') }}
            </a-tag>
          </template>
          <template v-else-if="column.key === 'isRead'">
            <a-tag :color="record.isRead ? 'default' : 'blue'">
              {{ record.isRead ? t('notices.read') : t('notices.unread') }}
            </a-tag>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button type="link" size="small" @click="openDetail(record)">{{ t('notices.view') }}</a-button>
              <a-popconfirm
                v-if="record.status === 'draft'"
                :title="t('notices.publishConfirm')"
                @confirm="changeStatus(record, 'published')"
              >
                <a-button v-perm="PERMS.NOTICE_ADD" type="link" size="small">{{ t('notices.actionPublish') }}</a-button>
              </a-popconfirm>
              <a-popconfirm
                v-else
                :title="t('notices.unpublishConfirm')"
                @confirm="changeStatus(record, 'draft')"
              >
                <a-button v-perm="PERMS.NOTICE_ADD" type="link" size="small">{{ t('notices.actionUnpublish') }}</a-button>
              </a-popconfirm>
              <a-popconfirm :title="t('notices.deleteConfirm')" @confirm="onDelete(record)">
                <a-button v-perm="PERMS.NOTICE_ADD" type="link" danger size="small">{{ t('notices.delete') }}</a-button>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>

    <NoticeDetailModal v-model:open="detailOpen" :notice="activeNotice" />
    <NoticeCreateModal v-model:open="createOpen" />
      <NotificationChannelsDrawer v-model:open="channelsOpen" />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { useCreateEntry } from '../features/system/createEntry';
// =============================================================================
// 通知公告
//
// 发布是租户级广播；列表默认按「有发布权限 = 看全部（含草稿），否则只看已发布」取数，
// 草稿对普通用户不可见（后端同样会 403，不只是前端隐藏）。
// 发布/详情两个弹窗拆到 features/notices，正文一律纯文本渲染，禁止 v-html。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { TablePaginationConfig } from 'ant-design-vue';
import { PERMS } from '../permissions';
import { ApiError, http } from '../api/client';
import { settleBatch } from '../api/batch';
import { useSession } from '../stores/session';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../components/layout/table';
import { formatDateTime } from '../utils/datetime';
import NoticeCreateModal from '../features/notices/NoticeCreateModal.vue';
import NoticeDetailModal from '../features/notices/NoticeDetailModal.vue';
import NotificationChannelsDrawer from '../features/notices/NotificationChannelsDrawer.vue';

interface NoticeVo {
  id: string;
  title: string;
  content: string;
  level: string;
  status: string;
  publishedAt: string;
  isRead: boolean;
}

import type { PageResult } from '../types/page';

const { t } = useI18n();
const queryClient = useQueryClient();
const { hasPerm } = useSession();
const canManage = computed(() => hasPerm(PERMS.NOTICE_ADD));

/** 管理视角默认连草稿一起看；普通用户只能看已发布，后端也会拦住越权查询。 */
const statusFilter = ref<'all' | 'published' | 'draft'>(canManage.value ? 'all' : 'published');

const statusOptions = computed(() => [
  { label: t('notices.statusAll'), value: 'all' },
  { label: t('notices.statusPublished'), value: 'published' },
  { label: t('notices.statusDraft'), value: 'draft' },
]);

const { tools, page, size, keyword, searchText, onSearch } = useSystemList('Notices', { statusFilter });
const query = useQuery({
  queryKey: computed(
    () => ['notices', page.value, size.value, keyword.value, statusFilter.value] as const,
  ),
  queryFn: ({ signal }) => {
    const params = new URLSearchParams({
      page: String(page.value),
      size: String(size.value),
      status: statusFilter.value,
    });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    return http.get<PageResult<NoticeVo>>(`/api/system/notices?${params.toString()}`, signal);
  },
  // 仅同条件翻页沿用旧行，切换筛选时不显示上次的操作对象。
  placeholderData: (previous, previousQuery) => previousQuery?.queryKey[3] === keyword.value && previousQuery?.queryKey[4] === statusFilter.value ? previous : undefined,
});

const notices = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);

useValidPage(page, size, () => query.isPlaceholderData.value ? undefined : query.data.value?.page.total);
const columns = computed(() => [
  { title: t('notices.colTitle'), dataIndex: 'title', key: 'title' },
  { title: t('notices.colLevel'), dataIndex: 'level', key: 'level', width: 100 },
  { title: t('notices.colStatus'), dataIndex: 'status', key: 'noticeStatus', width: 100 },
  { title: t('notices.colReadState'), dataIndex: 'isRead', key: 'isRead', width: 90 },
  { title: t('notices.colPublished'), dataIndex: 'publishedAt', key: 'publishedAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('notices.colActions'), key: 'actions', width: 200, fixed: 'right' as const },
]);

const levelOptions = computed(() => [
  { label: t('notices.levelInfo'), value: 'info' },
  { label: t('notices.levelSuccess'), value: 'success' },
  { label: t('notices.levelWarning'), value: 'warning' },
  { label: t('notices.levelError'), value: 'error' },
]);

function levelText(level: string): string {
  return levelOptions.value.find((o) => o.value === level)?.label ?? level;
}

function levelColor(level: string): string {
  return { info: 'blue', success: 'green', warning: 'orange', error: 'red' }[level] ?? 'default';
}

function onTableChange(pagination: TablePaginationConfig): void {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}

function onFilterChange(): void {
  page.value = 1;
  selectedKeys.value = [];
}

const selectedKeys = ref<string[]>([]);
// 翻页或改变筛选后不沿用旧页勾选。
watch([page, size, keyword, statusFilter], () => { selectedKeys.value = []; });
const deleting = ref(false);

function onSelectChange(keys: (string | number)[]): void {
  selectedKeys.value = keys.map(String);
}

/** 草稿 ↔ 已发布。后端会重刷 published_at，前端只需刷新列表。 */
async function changeStatus(record: NoticeVo, status: 'draft' | 'published'): Promise<void> {
  try {
    await http.patch(`/api/system/notices/${record.id}/status`, { status });
    message.success(
      status === 'published' ? t('notices.publishedDone') : t('notices.unpublishedDone'),
    );
    await queryClient.invalidateQueries({ queryKey: ['notices'] });
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('notices.statusFailed'));
  }
}

/** 批量删除：后端只有单条接口，逐个调用并汇总结果，避免"静默半成品"。 */
async function deleteMany(ids: string[]): Promise<void> {
  if (ids.length === 0) return;
  deleting.value = true;
  try {
    const results = await settleBatch(ids, (id) => http.delete(`/api/system/notices/${id}`));
    const failed = results.filter((r) => r.status === 'rejected').length;
    const ok = ids.length - failed;
    if (failed === 0) {
      message.success(t('notices.deletedMany', { n: ok }));
    } else {
      message.warning(t('notices.deletedPartial', { ok, failed }));
    }
    selectedKeys.value = [];
    await queryClient.invalidateQueries({ queryKey: ['notices'] });
  } finally {
    deleting.value = false;
  }
}

function onDeleteSelected(): void {
  const ids = [...selectedKeys.value];
  Modal.confirm({
    title: t('notices.deleteSelectedConfirm', { n: ids.length }),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    okButtonProps: { danger: true },
    onOk: () => deleteMany(ids),
  });
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/notices/${id}`),
  onSuccess: () => {
    message.success(t('notices.deleted'));
    void queryClient.invalidateQueries({ queryKey: ['notices'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('notices.deleteFailed'));
  },
});

function onDelete(record: NoticeVo): void {
  deleteMutation.mutate(record.id);
}

const detailOpen = ref(false);
const activeNotice = ref<NoticeVo | null>(null);
const createOpen = ref(false);
const channelsOpen = ref(false);

function openDetail(record: NoticeVo): void {
  activeNotice.value = record;
  detailOpen.value = true;
}
useCreateEntry('/system/notices', () => { createOpen.value = true; });
</script>

