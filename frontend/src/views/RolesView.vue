<template>
  <div class="page">
    <PageCard :title="t('roles.title')" :description="t('pages.roles')">
      <template #filters>
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('roles.searchPlaceholder')"
          allow-clear
          style="width: 260px"
          @search="onSearch"
        />
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="rolesQuery.isError.value"
          :stale="!!rolesQuery.data.value" :total="rolesQuery.data.value?.length" @refresh="rolesQuery.refetch()" />
      </template>
      <template #actions>
        <a-button v-perm="PERMS.ROLE_ADD" type="primary" @click="openCreate">{{ t('roles.new') }}</a-button>
      </template>

      <a-alert v-if="permissionsQuery.isError.value" type="warning" :message="t('systemUi.roleError')">
        <template #action><a-button @click="permissionsQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
      </a-alert>
      <a-table v-bind="TABLE_PROPS" :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'" :data-source="roles" :loading="loading" row-key="id" :pagination="pagination">
        <template #emptyText>
          <span v-if="!loading && !rolesQuery.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'dataScope'">
            <a-tag :color="scopeColor(record.dataScope)">{{ scopeText(record.dataScope, t) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'isSystem'">
            <a-tag v-if="record.isSystem" color="gold">{{ t('roles.system') }}</a-tag>
            <span v-else class="muted">—</span>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-button v-perm="PERMS.ROLE_EDIT" type="link" size="small" @click="openEdit(record)">
              {{ t('roles.edit') }}
            </a-button>
            <RowMoreActions
              :items="moreActions(record)"
              :text="t('common.more')"
              @select="(key) => onRowAction(record, key)"
            />
            <a-popconfirm :title="t('roles.deleteConfirm')" @confirm="onDelete(record)">
              <a-button v-perm="PERMS.ROLE_EDIT" type="link" danger size="small" :disabled="record.isSystem">
                {{ t('roles.delete') }}
              </a-button>
            </a-popconfirm>
          </template>
        </template>
      </a-table>
    </PageCard>

    <a-modal v-model:open="createOpen" :title="editingRole ? t('roles.editTitle') : t('roles.createTitle')" :confirm-loading="submitting" @ok="submitCreate">
      <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
        <a-form-item :label="t('roles.code')" name="code"><a-input v-model:value="form.code" :disabled="!!editingRole" :placeholder="t('roles.codePlaceholder')" /></a-form-item>
        <a-form-item :label="t('roles.name')" name="name"><a-input v-model:value="form.name" :placeholder="t('roles.namePlaceholder')" /></a-form-item>
        <a-form-item :label="t('roles.scopeLabel')" name="dataScope"><a-select v-model:value="form.dataScope" :disabled="!!editingRole?.isSystem" :options="scopeOptions" /></a-form-item>
        <a-form-item :label="t('roles.description')" name="description"><a-textarea v-model:value="form.description" :rows="3" /></a-form-item>
      </a-form>
    </a-modal>

    <RoleScopeModal v-if="scopeOpen" v-model:open="scopeOpen" :role="scopeRole" />
    <RoleGrantDrawer v-model:open="grantOpen" :role="grantRole" :permissions="permissions" />
    <RoleDeptsModal v-if="deptOpen" v-model:open="deptOpen" :role="deptRole" />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { useCreateEntry } from '../features/system/createEntry';
import { PERMS } from '../permissions';
import { hasPerm } from '../stores/session';
// =============================================================================
// 角色管理
//
// 三个动作：
//   1. 列出角色
//   2. 新建角色
//   3. 给角色勾选权限点（全量覆盖）
//
// 注意：内置角色（is_system）不允许授权，避免把超级管理员改坏。
// =============================================================================

import { computed, reactive, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import RoleDeptsModal from '../features/roles/RoleDeptsModal.vue';
import RoleGrantDrawer from '../features/roles/RoleGrantDrawer.vue';
import RoleScopeModal from '../features/roles/RoleScopeModal.vue';
import { scopeText } from '../features/roles/types';
import type { PermissionVo, RoleVo } from '../features/roles/types';
import PageCard from '../components/layout/PageCard.vue';
import RowMoreActions from '../components/layout/RowMoreActions.vue';
import { TABLE_PROPS } from '../components/layout/table';
import type { RowAction } from '../components/layout/table';

const { t } = useI18n();
const queryClient = useQueryClient();

const { tools, page, size, keyword, searchText, onSearch, pagination } = useSystemList('Roles');
const rolesQuery = useQuery({
  queryKey: computed(() => ['roles', keyword.value] as const),
  queryFn: ({ signal }) => {
    const trimmed = keyword.value.trim();
    const qs = trimmed ? `?keyword=${encodeURIComponent(trimmed)}` : '';
    return http.get<RoleVo[]>(`/api/system/roles${qs}`, signal);
  },
});
const permissionsQuery = useQuery({
  queryKey: ['permissions'], enabled: computed(() => hasPerm(PERMS.ROLE_EDIT)),
  queryFn: ({ signal }) => http.get<PermissionVo[]>('/api/system/permissions', signal),
});
const roles = computed(() => rolesQuery.data.value ?? []);
const permissions = computed(() => permissionsQuery.data.value ?? []);
const loading = computed(() => rolesQuery.isFetching.value);

useValidPage(page, size, () => rolesQuery.data.value?.length);
const columns = computed(() => [
  { title: t('roles.colCode'), dataIndex: 'code', key: 'code', width: 180 },
  { title: t('roles.colName'), dataIndex: 'name', key: 'name' },
  { title: t('roles.colDescription'), dataIndex: 'description', key: 'description' },
  { title: t('roles.colScope'), dataIndex: 'dataScope', key: 'dataScope', width: 140 },
  { title: t('roles.colType'), dataIndex: 'isSystem', key: 'isSystem', width: 90 },
  { title: t('roles.colActions'), key: 'actions', width: 160, fixed: 'right' as const },
]);

/** 行内低频操作：授权/数据范围/部门都收进「更多」，删除仍留独立确认。 */
function moreActions(record: RoleVo): RowAction[] {
  return [
    { key: 'grant', label: t('roles.grant'), perm: PERMS.ROLE_EDIT, disabled: record.isSystem || !permissionsQuery.isSuccess.value },
    { key: 'scope', label: t('roles.scope') },
    ...(hasPerm(PERMS.USER_LIST) ? [{ key: 'depts', label: t('roles.depts'), perm: PERMS.ROLE_EDIT }] : []),
  ];
}

function onRowAction(record: RoleVo, key: string): void {
  if (key === 'grant') openGrant(record);
  else if (key === 'scope') openScope(record);
  else if (key === 'depts') void openDepts(record);
}

function scopeColor(scope: string): string {
  return (
    { all: 'red', dept_and_child: 'orange', custom: 'purple', dept: 'blue', self: 'default' }[
      scope
    ] ?? 'default'
  );
}

// ---- 新建/编辑角色 ----
const createOpen = ref(false);
const editingRole = ref<RoleVo | null>(null);
const submitting = ref(false);
const formRef = ref<FormInstance>();
const form = reactive({ code: '', name: '', description: '', dataScope: 'self' });
const rules = {
  code: [{ required: true, min: 2, max: 64, message: t('roles.codeRule') }],
  name: [{ required: true, message: t('roles.nameRequired') }],
};

/** 数据范围选项：权限从宽到窄，默认 self。 */
const scopeOptions = computed(() => [
  { label: t('roles.scopeAll'), value: 'all' },
  { label: t('roles.scopeDeptAndChild'), value: 'dept_and_child' },
  { label: t('roles.scopeDept'), value: 'dept' },
  { label: t('roles.scopeCustom'), value: 'custom' },
  { label: t('roles.scopeSelf'), value: 'self' },
]);

const deptOpen = ref(false);
const deptRole = ref<RoleVo | null>(null);

function openDepts(record: RoleVo): void {
  deptRole.value = record;
  deptOpen.value = true;
}

function openCreate(): void {
  editingRole.value = null;
  Object.assign(form, { code: '', name: '', description: '', dataScope: 'self' });
  createOpen.value = true;
}

function openEdit(record: RoleVo): void {
  editingRole.value = record;
  Object.assign(form, {
    code: record.code,
    name: record.name,
    description: record.description ?? '',
    dataScope: record.dataScope,
  });
  createOpen.value = true;
}

const createMutation = useMutation({
  mutationFn: () => {
    if (editingRole.value) {
      return http.put<RoleVo>(`/api/system/roles/${editingRole.value.id}`, {
        name: form.name.trim(),
        description: form.description.trim() || null,
        dataScope: form.dataScope,
      });
    }
    return http.post<RoleVo>('/api/system/roles', {
      code: form.code.trim(),
      name: form.name.trim(),
      description: form.description.trim() || null,
      dataScope: form.dataScope,
    });
  },
  onSuccess: () => {
    message.success(editingRole.value ? t('roles.saved') : t('roles.created'));
    createOpen.value = false;
    void queryClient.invalidateQueries({ queryKey: ['roles'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('roles.saveFailed'));
  },
  onSettled: () => {
    submitting.value = false;
  },
});

const deleteRoleMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/roles/${id}`),
  onSuccess: () => {
    message.success(t('roles.deleted'));
    void queryClient.invalidateQueries({ queryKey: ['roles'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('roles.deleteFailed'));
  },
});

function onDelete(record: RoleVo): void {
  deleteRoleMutation.mutate(record.id);
}

async function submitCreate(): Promise<void> {
  if (submitting.value || !formRef.value) return;
  submitting.value = true;
  try {
    await formRef.value.validate();
  } catch {
    submitting.value = false;
    return;
  }
  createMutation.mutate();
}

// ---- 授权 ----
const grantOpen = ref(false);
const grantRole = ref<RoleVo | null>(null);

function openGrant(role: RoleVo): void {
  grantRole.value = role;
  grantOpen.value = true;
}

// ---- 数据范围预览 / 指定部门（部门选项共用）----
const scopeOpen = ref(false);
const scopeRole = ref<RoleVo | null>(null);

function openScope(role: RoleVo): void {
  scopeRole.value = role;
  scopeOpen.value = true;
}

useCreateEntry('/system/roles', openCreate);
</script>

<style scoped>
.group { margin-bottom: 20px; }
.group-title { font-weight: 600; margin-bottom: 8px; color: #334155; }
.muted { color: #cbd5e1; }
</style>
