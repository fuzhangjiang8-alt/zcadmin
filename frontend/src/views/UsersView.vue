<template>
  <PageCard :title="t('users.pageTitle')" :description="t('pages.users')">
    <template #filters>
      <a-input-search
        v-model:value="searchText"
        :placeholder="t('users.searchPlaceholder')"
        allow-clear
        style="width: 260px"
        @search="onSearch"
      />
      <a-select
        v-model:value="statusFilter"
        allow-clear
        :placeholder="t('users.allStatus')"
        style="width: 140px"
        @change="onStatusChange"
      >
        <a-select-option value="active">{{ t('users.statusActive') }}</a-select-option>
        <a-select-option value="locked">{{ t('users.statusLocked') }}</a-select-option>
        <a-select-option value="disabled">{{ t('users.statusDisabled') }}</a-select-option>
      </a-select>
      <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
        :stale="!!query.data.value" :total="query.data.value?.page.total" @refresh="query.refetch()" />
    </template>
    <template #actions>
      <UsersToolbar :keyword="searchText" :has-status="!!statusFilter" @changed="reload" />
      <a-button v-perm="PERMS.USER_ADD" type="primary" @click="openCreate">
        <template #icon><PlusOutlined /></template>{{ t('users.newUser') }}
      </a-button>
    </template>

    <a-table
      v-bind="TABLE_PROPS" class="user-table"
      :columns="visibleColumns" :size="tools.compact ? 'small' : 'middle'"
      :data-source="users"
      :loading="loading"
      row-key="id"
      :pagination="pagination"
    >
      <template #emptyText>
        <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
      </template>
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'username'">
          <div v-if="narrow">
            <a-tag v-if="!tools.hidden.includes('status')" :color="statusColor(record.status)">{{ statusText(record.status) }}</a-tag>
            <span v-if="record.displayName !== record.username && !tools.hidden.includes('displayName')">{{ record.displayName }}</span>
          </div>
          <span class="account"><span v-if="!narrow" class="initial" aria-hidden="true">{{ record.username.slice(0, 1).toUpperCase() }}</span>{{ record.username }}</span>
          <a-tag v-if="record.id === currentUser?.userId" color="blue">{{ t('systemUi.self') }}</a-tag>
        </template>
        <template v-else-if="column.key === 'status'">
          <a-tag :color="statusColor(record.status)">{{ statusText(record.status) }}</a-tag>
        </template>
        <template v-else-if="column.key === 'isSuper'">
          <a-tag v-if="record.isSuper" color="gold">{{ t('users.superAdmin') }}</a-tag>
          <span v-else class="muted">—</span>
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-button v-if="!narrow" v-perm="PERMS.USER_EDIT" type="link" size="small" @click="openEdit(record)">{{ t('users.edit') }}</a-button>
          <RowMoreActions
            :items="moreActions(record)"
            :text="t('common.more')"
            @select="(key) => onRowAction(record, key)"
          />
          <a-button v-if="!narrow"
            v-perm="PERMS.USER_EDIT"
            type="link"
            size="small"
            :danger="record.status === 'active'"
            :disabled="record.isSuper || (record.status === 'active' && record.id === currentUser?.userId) || !!changing"
            :loading="changing === record.id"
            @click="toggleStatus(record)"
          >
            {{ record.status === 'active' ? t('users.disable') : t('users.enable') }}
          </a-button>
        </template>
      </template>
    </a-table>
  </PageCard>

  <UserCreateModal v-model:open="createOpen" :user="editingUser" @saved="reload" />
  <UserRolesModal v-model:open="roleOpen" :user="activeUser" />
  <UserPostsModal v-model:open="postOpen" :user="activeUser" @saved="reload" />
</template>

<script setup lang="ts">
import { PlusOutlined } from '@ant-design/icons-vue';
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { useSession } from '../stores/session';
import { useCreateEntry } from '../features/system/createEntry';
// =============================================================================
// 用户管理页
//
// 页面只保留：列表、分页、行内操作与各弹窗的开关。
// 导入/导出/安全策略入口拆到 features/users/UsersToolbar.vue。
// =============================================================================

import { useNarrow } from '../composables/useNarrow';
import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../api/client';
import { PERMS } from '../permissions';
import PageCard from '../components/layout/PageCard.vue';
import RowMoreActions from '../components/layout/RowMoreActions.vue';
import { TABLE_PROPS, serverPagination } from '../components/layout/table';
import { formatDateTime } from '../utils/datetime';
import type { RowAction } from '../components/layout/table';
import UserCreateModal from '../features/users/UserCreateModal.vue';
import UserPostsModal from '../features/users/UserPostsModal.vue';
import UserRolesModal from '../features/users/UserRolesModal.vue';
import UsersToolbar from '../features/users/UsersToolbar.vue';
import type { UserVo } from '../features/users/types';

import type { PageResult } from '../types/page';

const { t } = useI18n();
const queryClient = useQueryClient();
const { currentUser, hasPerm } = useSession();
const narrow = useNarrow();
const changing = ref<string | null>(null);
const statusFilter = ref<string | undefined>(undefined);

const { tools, page, size, keyword, searchText, onSearch } = useSystemList('Users', { statusFilter });
const query = useQuery({
  queryKey: computed(() => ['users', page.value, size.value, keyword.value, statusFilter.value] as const),
  queryFn: async ({ signal }) => {
    const params = new URLSearchParams({ page: String(page.value), size: String(size.value) });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    if (statusFilter.value) params.set('status', statusFilter.value);
    return http.get<PageResult<UserVo>>(`/api/system/users?${params.toString()}`, signal);
  },
  // 仅同条件翻页沿用旧行，切换筛选时不显示上次的操作对象。
  placeholderData: (previous, previousQuery) => previousQuery?.queryKey[3] === keyword.value && previousQuery?.queryKey[4] === statusFilter.value ? previous : undefined,
});

const users = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);

const pagination = computed(() =>
  serverPagination({
    page: page.value,
    size: size.value,
    total: total.value,
    onChange: (nextPage, nextSize) => {
      page.value = nextPage;
      size.value = nextSize;
    },
    totalText: (n) => t('users.totalCount', { n }),
  }),
);

const createOpen = ref(false);
const editingUser = ref<UserVo | null>(null);
const roleOpen = ref(false);
const postOpen = ref(false);
const activeUser = ref<UserVo | null>(null);

useValidPage(page, size, () => query.isPlaceholderData.value ? undefined : query.data.value?.page.total);
const columns = computed(() => [
  { title: t('users.username'), dataIndex: 'username', key: 'username', width: 196 },
  { title: t('users.displayName'), dataIndex: 'displayName', key: 'displayName', width: 160 },
  { title: t('users.colStatus'), dataIndex: 'status', key: 'status', width: 100 },
  { title: t('users.colDept'), dataIndex: 'deptName', key: 'deptName', width: 140 },
  { title: t('users.colPosts'), dataIndex: 'postNames', key: 'postNames', width: 160 },
  { title: t('users.email'), dataIndex: 'email', key: 'email' },
  { title: t('users.phone'), dataIndex: 'phone', key: 'phone', width: 140 },
  { title: t('users.colType'), dataIndex: 'isSuper', key: 'isSuper', width: 90 },
  { title: t('users.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('users.colActions'), key: 'actions', width: narrow.value ? 80 : 190, fixed: 'right' as const },
]);

// 窄屏已将显示名与状态并入账号摘要，避免重复占用横向空间。
const visibleColumns = computed(() => columns.value.filter(col => !tools.hidden.includes(col.key)
  && !(narrow.value && ['status', 'displayName'].includes(col.key))));

function statusText(status: UserVo['status']): string {
  return { active: t('users.statusActive'), locked: t('users.statusLocked'), disabled: t('users.statusDisabled') }[status] ?? status;
}

function statusColor(status: UserVo['status']): string {
  return { active: 'green', locked: 'orange', disabled: 'default' }[status] ?? 'default';
}

function reload(): void {
  void queryClient.invalidateQueries({ queryKey: ['users'] });
}

function onStatusChange(): void {
  page.value = 1;
}

function openCreate(): void {
  editingUser.value = null;
  createOpen.value = true;
}

function openEdit(record: UserVo): void {
  editingUser.value = record;
  createOpen.value = true;
}

function openRoles(record: UserVo): void {
  activeUser.value = record;
  roleOpen.value = true;
}

function openPosts(record: UserVo): void {
  activeUser.value = record;
  postOpen.value = true;
}

/** 窄屏将操作统一收起，状态修改沿用同一确认流程。 */
function moreActions(record: UserVo): RowAction[] {
  const disable = record.status === 'active';
  return [
    ...(narrow.value ? [{ key: 'edit', label: t('users.edit'), perm: PERMS.USER_EDIT }] : []),
    ...(hasPerm(PERMS.ROLE_LIST) ? [{ key: 'roles', label: t('users.assignRoles'), perm: PERMS.USER_EDIT, disabled: record.isSuper }] : []),
    ...(hasPerm(PERMS.POST_LIST) ? [{ key: 'posts', label: t('users.posts'), perm: PERMS.USER_EDIT }] : []),
    { key: 'unlock', label: t('users.unlock'), perm: PERMS.USER_EDIT },
    ...(narrow.value ? [{ key: 'status', label: t(disable ? 'users.disable' : 'users.enable'), perm: PERMS.USER_EDIT,
      disabled: record.isSuper || (disable && record.id === currentUser.value?.userId) || !!changing.value }] : []),
  ];
}

function onRowAction(record: UserVo, key: string): void {
  if (key === 'edit') openEdit(record);
  else if (key === 'status') toggleStatus(record);
  else if (key === 'roles') openRoles(record);
  else if (key === 'posts') openPosts(record);
  else if (key === 'unlock') confirmUnlock(record);
}

/** 解锁收进「更多」后，原来挂在按钮上的 popconfirm 要自己补回来。 */
function confirmUnlock(record: UserVo): void {
  Modal.confirm({
    title: record.username + ' · ' + t('users.unlockConfirm'),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    onOk: () => unlockMutation.mutateAsync(record.id),
  });
}

// 确认框明确操作对象；等待服务端返回后再刷新，不提前改变状态。
function toggleStatus(record: UserVo): void {
  const disable = record.status === 'active';
  if (changing.value || record.isSuper || (disable && currentUser.value?.userId === record.id)) return;
  const action = t(disable ? 'users.disable' : 'users.enable');
  Modal.confirm({
    title: t('systemUi.statusConfirm', { action, name: record.username }),
    okText: action, okType: disable ? 'danger' : 'primary', cancelText: t('common.cancel'),
    onOk: async () => {
      if (changing.value) return;
      changing.value = record.id;
      try {
        await http.patch('/api/system/users/' + record.id + '/status', { status: disable ? 'disabled' : 'active' });
        message.success(t('users.statusUpdated'));
        await Promise.all(['users', 'sessions'].map(key => queryClient.invalidateQueries({ queryKey: [key] })));
      } catch (error) {
        message.error(error instanceof ApiError ? error.message : t('users.saveFailed'));
      } finally { changing.value = null; }
    },
  });
}

const unlockMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/users/${id}/unlock`),
  onSuccess: () => {
    message.success(t('users.unlocked'));
    void queryClient.invalidateQueries({ queryKey: ['users'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('users.unlockFailed'));
  },
});


useCreateEntry('/system/users', openCreate);
</script>

<style scoped>
@media (max-width: 768px) {
  .user-table :deep(.ant-table-cell-fix-right) { position: sticky !important; }
  .user-table :deep(td:first-child) { min-width: 200px; max-width: 230px; overflow-wrap: anywhere; }
}
.muted { color: var(--ad-color-text-tertiary); }
.account { font-weight: 600; margin-right: 6px; }
.initial { display: inline-grid; place-items: center; margin-right: 9px; font-size: 12px; width: 28px; height: 28px;
  background: var(--ad-color-primary-soft); color: var(--ad-color-primary-deep); border-radius: 50%; }
.user-table :deep(.ant-table-small .initial) { display: none; }
</style>
