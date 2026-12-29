<template>
  <div class="page">
    <PageCard :title="t('tenants.title')" :description="t('pages.tenants')">
      <template #filters>
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('tenants.searchPlaceholder')"
          allow-clear
          style="width: 260px"
          @search="onSearch"
        />
        <a-switch
          v-model:checked="showDeleted"
          :checked-children="t('tenants.includeDeleted')"
          :un-checked-children="t('tenants.onlyActive')"
        />
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
          :stale="!!query.data.value" :total="query.data.value?.length" @refresh="query.refetch()" />
      </template>
      <template #actions>
        <TenantsBillingMenu :month="billMonth" @bills="billsOpen = true" @recon="reconOpen = true" />
        <TenantPurgeButton @purged="invalidateTenants" />
        <a-button v-perm="PERMS.TENANT_ADD" type="primary" @click="createOpen = true">
          {{ t('tenants.new') }}
        </a-button>
      </template>

      <a-table v-bind="TABLE_PROPS" :data-source="tenants" :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'" :loading="loading" row-key="id" :pagination="pagination">
        <template #emptyText>
          <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'status'">
            <a-tag :color="record.status === 'active' ? 'green' : record.status === 'suspended' ? 'red' : 'default'">
              {{ record.status === 'active' ? t('tenants.statusActive') : record.status === 'suspended' ? t('tenants.statusSuspended') : t('tenants.statusDeleted') }}
            </a-tag>
          </template>
          <template v-else-if="column.key === 'userCount'">
            <TenantQuotaCell
              :used="record.userCount"
              :max="record.maxUsers"
              :text="`${record.userCount} / ${record.maxUsers > 0 ? record.maxUsers : t('tenants.unlimited')}`"
            />
          </template>
          <template v-else-if="column.key === 'storageUsed'">
            <TenantQuotaCell
              :used="record.storageUsed"
              :max="record.maxStorageBytes"
              :text="storageText(record)"
            />
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-button
              v-if="record.status === 'deleted'"
              v-perm="PERMS.TENANT_EDIT"
              type="link"
              size="small"
              @click="restoreTenant(record)"
            >
              {{ t('tenants.restore') }}
            </a-button>
            <template v-else>
              <a-button v-perm="PERMS.TENANT_LIST" type="link" size="small" @click="openDetail(record)">
                {{ t('tenants.detail') }}
              </a-button>
              <RowMoreActions
                :items="moreActions(record)"
                :text="t('common.more')"
                @select="(key) => onRowAction(record, key)"
              />
              <a-popconfirm :title="t('tenants.deleteConfirm')" @confirm="deleteTenant(record)">
                <a-button v-perm="PERMS.TENANT_DELETE" type="link" size="small" danger>{{ t('tenants.delete') }}</a-button>
              </a-popconfirm>
            </template>
          </template>
        </template>
      </a-table>
    </PageCard>

    <TenantCreateModal v-model:open="createOpen" @saved="reload" />
    <TenantDetailModal v-model:open="detailOpen" :tenant="activeTenant" />
    <TenantBillsModal v-model:month="billMonth" v-model:open="billsOpen" />
    <TenantReconModal v-model:month="billMonth" v-model:open="reconOpen" />
    <TenantBillingModal v-model:open="billingOpen" :tenant="activeTenant" @saved="reload" />
    <TenantQuotaModal v-model:open="quotaOpen" :tenant="activeTenant" @saved="reload" />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { useCreateEntry } from '../features/system/createEntry';
// =============================================================================
// 租户管理页
//
// 页面只保留列表、工具栏与动作编排；创建/详情/账单/对账/计费/配额
// 拆到 features/tenants，每个弹窗自己负责加载与保存。
// =============================================================================

import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../api/client';
import { runWithStepUp } from '../composables/useStepUp';
import { PERMS } from '../permissions';
import TenantsBillingMenu from '../features/tenants/TenantsBillingMenu.vue';
import TenantBillsModal from '../features/tenants/TenantBillsModal.vue';
import TenantPurgeButton from '../features/tenants/TenantPurgeButton.vue';
import TenantBillingModal from '../features/tenants/TenantBillingModal.vue';
import TenantCreateModal from '../features/tenants/TenantCreateModal.vue';
import TenantDetailModal from '../features/tenants/TenantDetailModal.vue';
import TenantQuotaModal from '../features/tenants/TenantQuotaModal.vue';
import TenantReconModal from '../features/tenants/TenantReconModal.vue';
import { storageText } from '../features/tenants/types';
import type { TenantVo } from '../features/tenants/types';
import PageCard from '../components/layout/PageCard.vue';
import RowMoreActions from '../components/layout/RowMoreActions.vue';
import { TABLE_PROPS } from '../components/layout/table';
import { formatDateTime } from '../utils/datetime';
import TenantQuotaCell from '../features/tenants/TenantQuotaCell.vue';
import type { RowAction } from '../components/layout/table';

const { t } = useI18n();
const queryClient = useQueryClient();
const showDeleted = ref(false);

const { tools, page, size, keyword, searchText, onSearch, pagination } = useSystemList('Tenants', { showDeleted });
const query = useQuery({
  queryKey: computed(() => ['tenants', showDeleted.value, keyword.value] as const),
  queryFn: ({ signal }) => {
    const params = new URLSearchParams();
    if (showDeleted.value) params.set('includeDeleted', 'true');
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    const qs = params.toString();
    return http.get<TenantVo[]>(`/api/system/tenants${qs ? `?${qs}` : ''}`, signal);
  },
});
const tenants = computed(() => query.data.value ?? []);
const loading = computed(() => query.isFetching.value);

const createOpen = ref(false);
const detailOpen = ref(false);
const billMonth = ref('');
const billsOpen = ref(false);
const reconOpen = ref(false);
const billingOpen = ref(false);
const quotaOpen = ref(false);
const activeTenant = ref<TenantVo | null>(null);

useValidPage(page, size, () => query.data.value?.length);
const columns = computed(() => [
  { title: t('tenants.colCode'), dataIndex: 'code', key: 'code', width: 160 },
  { title: t('tenants.colName'), dataIndex: 'name', key: 'name' },
  { title: t('tenants.colStatus'), dataIndex: 'status', key: 'status', width: 100 },
  { title: t('tenants.colUsers'), key: 'userCount', width: 190 },
  { title: t('tenants.colStorage'), key: 'storageUsed', width: 190 },
  { title: t('tenants.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('tenants.colActions'), key: 'actions', width: 160, fixed: 'right' as const },
]);

/** 行内低频操作：登录/计费/配额/启停收进「更多」，删除仍留独立确认。 */
function moreActions(record: TenantVo): RowAction[] {
  return [
    { key: 'login', label: t('tenants.login'), perm: PERMS.TENANT_LIST },
    { key: 'billing', label: t('tenants.billing'), perm: PERMS.TENANT_EDIT },
    { key: 'quota', label: t('tenants.quota'), perm: PERMS.TENANT_EDIT },
    { key: 'exportData', label: t('tenants.exportData'), perm: PERMS.TENANT_LIST },
    {
      key: 'toggle',
      label: record.status === 'active' ? t('tenants.disable') : t('tenants.enable'),
      perm: PERMS.TENANT_EDIT,
    },
  ];
}

function onRowAction(record: TenantVo, key: string): void {
  if (key === 'login') quickLogin(record);
  else if (key === 'billing') openBilling(record);
  else if (key === 'quota') openQuota(record);
  else if (key === 'toggle') confirmToggle(record);
  else if (key === 'exportData') void exportData(record);
}

async function exportData(record: TenantVo): Promise<void> {
  try {
    const blob = await runWithStepUp(() => http.downloadBlob(`/api/system/tenants/${record.id}/export-data`));
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `tenant-${record.code}-export.json`;
    a.click();
    URL.revokeObjectURL(url);
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('tenants.exportFailed'));
  }
}

/** 启停收进「更多」后，原来挂在按钮上的 popconfirm 要自己补回来。 */
function confirmToggle(record: TenantVo): void {
  const disabling = record.status === 'active';
  Modal.confirm({
    title: disabling ? t('tenants.disableConfirm') : t('tenants.enableConfirm'),
    okText: t('common.confirm'),
    cancelText: t('common.cancel'),
    okButtonProps: disabling ? { danger: true } : undefined,
    onOk: () => toggleStatus(record),
  });
}

function reload(): void {
  void query.refetch();
}

function openDetail(tenant: TenantVo): void {
  activeTenant.value = tenant;
  detailOpen.value = true;
}

function openBilling(tenant: TenantVo): void {
  activeTenant.value = tenant;
  billingOpen.value = true;
}

function openQuota(tenant: TenantVo): void {
  activeTenant.value = tenant;
  quotaOpen.value = true;
}

/** 清理结束后刷新租户数据。 */
function invalidateTenants(): void {
  void queryClient.invalidateQueries({ queryKey: ['tenants'] });
}

function quickLogin(tenant: TenantVo): void {
  window.open(`/login?tenant=${encodeURIComponent(tenant.code)}`, '_blank');
}

const restoreMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/tenants/${id}/restore`),
  onSuccess: () => {
    message.success(t('tenants.restored'));
    void queryClient.invalidateQueries({ queryKey: ['tenants'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('tenants.restoreFailed'));
  },
});

function restoreTenant(tenant: TenantVo): void {
  restoreMutation.mutate(tenant.id);
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/tenants/${id}`),
  onSuccess: () => {
    message.success(t('tenants.deleted'));
    void queryClient.invalidateQueries({ queryKey: ['tenants'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('tenants.deleteFailed'));
  },
});

function deleteTenant(tenant: TenantVo): void {
  deleteMutation.mutate(tenant.id);
}

const statusMutation = useMutation({
  mutationFn: (tenant: TenantVo) =>
    http.put(`/api/system/tenants/${tenant.id}/status`, {
      status: tenant.status === 'active' ? 'suspended' : 'active',
    }),
  onSuccess: () => {
    message.success(t('tenants.statusUpdated'));
    void queryClient.invalidateQueries({ queryKey: ['tenants'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('tenants.updateFailed'));
  },
});

function toggleStatus(tenant: TenantVo): void {
  statusMutation.mutate(tenant);
}

useCreateEntry('/system/tenants', () => { createOpen.value = true; });
</script>

