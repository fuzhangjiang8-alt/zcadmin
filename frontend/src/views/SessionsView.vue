<template>
  <div class="page">
    <PageCard :title="t('sessions.title')" :description="t('pages.sessions')">
      <template #filters>
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('sessions.searchPlaceholder')"
          allow-clear
          style="width: 260px"
          @search="onSearch"
        />
        <a-select v-model:value="source" allow-clear :placeholder="t('origin.title')" style="min-width: 165px"
          :options="sourceKinds.map(value => ({ value, label: t('origin.' + value) }))" />
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="sessionsQuery.isError.value"
          :stale="!!sessionsQuery.data.value" :total="rows.length" @refresh="sessionsQuery.refetch()" />
      </template>
      <template #actions>
        <a-button
          v-if="selectedKeys.length > 0"
          danger
          :loading="revoking"
          @click="revokeSelected"
        >
          {{ t('sessions.revokeSelected', { n: selectedKeys.length }) }}
        </a-button>
      </template>

      <a-alert
        type="info"
        show-icon
        :message="t('sessions.info')" :description="t('origin.hint')"
        style="margin-bottom: 16px"
      />

      <a-table
        v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
        :data-source="rows"
        :loading="loading"
        row-key="id"
        :pagination="false"
        :row-selection="{ selectedRowKeys: selectedKeys, onChange: onSelectChange }"
      >
        <template #emptyText>
          <span v-if="!loading && !sessionsQuery.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'createdAt'">{{ formatDateTime(record.createdAt) }}</template>
          <template v-else-if="column.key === 'expiresAt'">{{ formatDateTime(record.expiresAt) }}</template>
          <template v-else-if="column.key === 'userAgent'">
            <SessionOrigin :ua="record.userAgent" />
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-popconfirm :title="t('sessions.revokeConfirm')" @confirm="revoke(record)">
              <a-button v-perm="PERMS.SESSION_REVOKE" type="link" size="small" danger>
                {{ t('sessions.revoke') }}
              </a-button>
            </a-popconfirm>
          </template>
        </template>
      </a-table>
    </PageCard>

    <AccessTokenCard />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList } from '../features/system/useSystemList';
// =============================================================================
// 在线会话：检索、单个/批量强制下线
//
// 个人访问令牌（PAT）已拆到 features/sessions/AccessTokenCard.vue，
// 两者同页展示但生命周期与权限完全不同，混在一个文件会顶破 300 行上限。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { formatDateTime } from '../utils/datetime';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { PERMS } from '../permissions';
import { ApiError, http } from '../api/client';
import { settleBatch } from '../api/batch';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../components/layout/table';
import AccessTokenCard from '../features/sessions/AccessTokenCard.vue';
import SessionOrigin from '../components/SessionOrigin.vue';
import { sessionSource, sourceKinds, type SourceKind } from '../utils/user-agent';

interface SessionVo {
  id: string;
  userId: string;
  username: string;
  deptId: string | null;
  ip: string | null;
  userAgent: string | null;
  createdAt: string;
  expiresAt: string;
}

const { t } = useI18n();
const queryClient = useQueryClient();

/** 批量下线选中的会话 id。 */
const selectedKeys = ref<string[]>([]);
const revoking = ref(false);

const source = ref<SourceKind>();
const { tools, keyword, searchText, onSearch } = useSystemList('Sessions', { source });
// 翻页或改变筛选后不沿用旧页勾选。
watch([keyword, source], () => { selectedKeys.value = []; });
const sessionsQuery = useQuery({
  queryKey: computed(() => ['sessions', keyword.value]),
  queryFn: ({ signal }) => {
    const trimmed = keyword.value.trim();
    const qs = trimmed ? `?keyword=${encodeURIComponent(trimmed)}` : '';
    return http.get<SessionVo[]>(`/api/system/sessions${qs}`, signal);
  },
});
const rows = computed(() => (sessionsQuery.data.value ?? []).filter(row =>
  !source.value || source.value === sessionSource(row.userAgent)));
// 在自动刷新或撤销后，不允许批量操作已经不可见的行。
watch(rows, visible => {
  const ids = new Set(visible.map(row => row.id));
  selectedKeys.value = selectedKeys.value.filter(id => ids.has(id));
});
const loading = computed(() => sessionsQuery.isFetching.value);

const columns = computed(() => [
  { title: t('sessions.colUser'), dataIndex: 'username', key: 'username' },
  { title: t('sessions.colIp'), dataIndex: 'ip', key: 'ip', width: 140 },
  { title: t('origin.title'), width: 265, dataIndex: 'userAgent', key: 'userAgent', ellipsis: true },
  { title: t('sessions.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 190 },
  { title: t('sessions.colExpires'), dataIndex: 'expiresAt', key: 'expiresAt', width: 190 },
  { title: t('sessions.colActions'), key: 'actions', width: 120, fixed: 'right' as const },
]);

const revokeMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/sessions/${id}`),
  onSuccess: () => {
    message.success(t('sessions.revoked'));
    void queryClient.invalidateQueries({ queryKey: ['sessions'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('sessions.actionFailed'));
  },
});

function revoke(record: SessionVo): void {
  revokeMutation.mutate(record.id);
}

function onSelectChange(keys: (string | number)[]): void {
  selectedKeys.value = keys.map(String);
}

/**
 * 批量下线。
 *
 * 后端只有单条删除接口，这里逐个调用（并发由浏览器自然限制）：
 * 单个失败不中断其余请求，最后汇总成功/失败数量，避免"静默半成品"。
 */
async function revokeMany(ids: string[]): Promise<void> {
  if (ids.length === 0) return;
  revoking.value = true;
  try {
    const results = await settleBatch(ids, (id) => http.delete(`/api/system/sessions/${id}`));
    const failed = results.filter((r) => r.status === 'rejected').length;
    const ok = ids.length - failed;
    if (failed === 0) {
      message.success(t('sessions.revokedMany', { n: ok }));
    } else {
      message.warning(t('sessions.revokedPartial', { ok, failed }));
    }
    selectedKeys.value = [];
    await queryClient.invalidateQueries({ queryKey: ['sessions'] });
  } finally {
    revoking.value = false;
  }
}

function revokeSelected(): void {
  const ids = [...selectedKeys.value];
  Modal.confirm({
    title: t('sessions.revokeSelectedConfirm', { n: ids.length }),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    okButtonProps: { danger: true },
    onOk: () => revokeMany(ids),
  });
}
</script>
