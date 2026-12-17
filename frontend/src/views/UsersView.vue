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
      <a-tag color="blue">{{ t('users.peopleCount', { n: total }) }}</a-tag>
    </template>

    <template #actions>
      <UsersToolbar :keyword="keyword" @changed="reload" />
      <a-button v-perm="PERMS.USER_ADD" type="primary" @click="openCreate">{{ t('users.newUser') }}</a-button>
    </template>

    <a-table
      v-bind="TABLE_PROPS"
      :columns="columns"
      :data-source="users"
      :loading="loading"
      row-key="id"
      :pagination="pagination"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'status'">
          <a-tag :color="statusColor(record.status)">{{ statusText(record.status) }}</a-tag>
        </template>
        <template v-else-if="column.key === 'isSuper'">
          <a-tag v-if="record.isSuper" color="gold">{{ t('users.superAdmin') }}</a-tag>
          <span v-else class="muted">—</span>
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-button v-perm="PERMS.USER_EDIT" type="link" size="small" @click="openEdit(record)">{{ t('users.edit') }}</a-button>
          <RowMoreActions
            :items="moreActions(record)"
            :text="t('common.more')"
            @select="(key) => onRowAction(record, key)"
          />
          <a-button
            v-perm="PERMS.USER_EDIT"
            type="link"
            size="small"
            :danger="record.status === 'active'"
            :disabled="record.isSuper"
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
// =============================================================================
// 用户管理页
//
// 页面只保留：列表、分页、行内操作与各弹窗的开关。
// 导入/导出/安全策略入口拆到 features/users/UsersToolbar.vue。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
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
const searchText = ref('');
const keyword = ref('');
const statusFilter = ref<string | undefined>(undefined);
const page = ref(1);
const size = ref(20);

const query = useQuery({
  queryKey: computed(() => ['users', page.value, size.value, keyword.value, statusFilter.value] as const),
  queryFn: async ({ signal }) => {
    const params = new URLSearchParams({ page: String(page.value), size: String(size.value) });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    if (statusFilter.value) params.set('status', statusFilter.value);
    return http.get<PageResult<UserVo>>(`/api/system/users?${params.toString()}`, signal);
  },
  placeholderData: keepPreviousData,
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

watch(query.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('users.loadFailed'));
});

const createOpen = ref(false);
const editingUser = ref<UserVo | null>(null);
const roleOpen = ref(false);
const postOpen = ref(false);
const activeUser = ref<UserVo | null>(null);

const columns = computed(() => [
  { title: t('users.username'), dataIndex: 'username', key: 'username', width: 160 },
  { title: t('users.displayName'), dataIndex: 'displayName', key: 'displayName', width: 160 },
  { title: t('users.colDept'), dataIndex: 'deptName', key: 'deptName', width: 140 },
  { title: t('users.colPosts'), dataIndex: 'postNames', key: 'postNames', width: 160 },
  { title: t('users.email'), dataIndex: 'email', key: 'email' },
  { title: t('users.phone'), dataIndex: 'phone', key: 'phone', width: 140 },
  { title: t('users.colStatus'), dataIndex: 'status', key: 'status', width: 100 },
  { title: t('users.colType'), dataIndex: 'isSuper', key: 'isSuper', width: 90 },
  { title: t('users.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('users.colActions'), key: 'actions', width: 190, fixed: 'right' as const },
]);

function statusText(status: UserVo['status']): string {
  return { active: t('users.statusActive'), locked: t('users.statusLocked'), disabled: t('users.statusDisabled') }[status] ?? status;
}

function statusColor(status: UserVo['status']): string {
  return { active: 'green', locked: 'orange', disabled: 'default' }[status] ?? 'default';
}

function reload(): void {
  void query.refetch();
}

function onSearch(): void {
  page.value = 1;
  keyword.value = searchText.value;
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

/** 行内低频操作：危险操作不放进这里，仍留在行内独立按钮 + 二次确认。 */
function moreActions(record: UserVo): RowAction[] {
  return [
    { key: 'roles', label: t('users.assignRoles'), disabled: record.isSuper },
    { key: 'posts', label: t('users.posts') },
    { key: 'unlock', label: t('users.unlock'), perm: PERMS.USER_EDIT },
  ];
}

function onRowAction(record: UserVo, key: string): void {
  if (key === 'roles') openRoles(record);
  else if (key === 'posts') openPosts(record);
  else if (key === 'unlock') confirmUnlock(record);
}

/** 解锁收进「更多」后，原来挂在按钮上的 popconfirm 要自己补回来。 */
function confirmUnlock(record: UserVo): void {
  Modal.confirm({
    title: t('users.unlockConfirm'),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    onOk: () => unlock(record),
  });
}

function toggleStatus(record: UserVo): void {
  const next = record.status === 'active' ? 'disabled' : 'active';
  void http
    .patch(`/api/system/users/${record.id}/status`, { status: next })
    .then(() => {
      message.success(t('users.statusUpdated'));
      reload();
    })
    .catch((e) => message.error(e instanceof ApiError ? e.message : t('users.saveFailed')));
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

function unlock(record: UserVo): void {
  unlockMutation.mutate(record.id);
}

</script>

<style scoped>
.muted { color: #cbd5e1; }
</style>
