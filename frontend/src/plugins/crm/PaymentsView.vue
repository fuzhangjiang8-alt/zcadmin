<template>
  <div class="page">
    <PageCard :title="t('crm.paymentsTitle')" :description="t('pages.crmPayments')">
      <template #actions>
        <ListOptions v-model:hidden="hidden" :columns="columns" @reset="resetList" />
        <a-space>
          <a-upload :before-upload="onImport" :show-upload-list="false" accept=".xlsx">
            <a-button v-perm="PERMS.PAYMENT_ADD" :loading="importing">{{ t('crm.importBtn') }}</a-button>
          </a-upload>
          <a-button v-perm="PERMS.PAYMENT_LIST" :loading="exporting" @click="exportNow">{{ t('crm.exportBtn') }}</a-button>
          <a-range-picker
            :value="paidRange ?? undefined" @update:value="paidRange = $event ? [String($event[0]), String($event[1])] : null"
            value-format="YYYY-MM-DD"
            style="width: 240px"
            @change="applyFilter"
          />
          <a-input-search
            v-model:value="searchText"
            :placeholder="t('crm.searchPaymentNo')"
            allow-clear
            style="width: 240px"
            @search="applyFilter"
          />
          <a-button v-perm="PERMS.PAYMENT_ADD" type="primary" @click="openCreate">
            {{ t('crm.registerPayment') }}
          </a-button>
        </a-space>
      </template>

      <a-table v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !hidden.includes(col.key))"
        :data-source="rows"
        :loading="loading"
        row-key="id"
        :pagination="{
          current: page,
          pageSize: size,
          total,
          showSizeChanger: true,
          showTotal: (total: number) => t('crm.totalPayments', { n: total }),
        }"
        @change="onTableChange"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'contract'">
            <CrmEntityLink kind="contract" :label="record.contractName" :id="record.contractId" />
          </template>
          <template v-else-if="column.key === 'amount'">{{ formatAmount(record.amountCents) }}</template>
          <template v-else-if="column.key === 'paidAt'">{{ formatDateTime(record.paidAt) }}</template>
          <template v-else-if="column.key === 'method'">{{ methodText(record.method) }}</template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button v-perm="PERMS.PAYMENT_EDIT" type="link" size="small" @click="openEdit(record)">
                {{ t('crm.edit') }}
              </a-button>
              <a-popconfirm :title="t('crm.deleteConfirmPayment')" @confirm="onDelete(record)">
                <a-button v-perm="PERMS.PAYMENT_DELETE" type="link" size="small" danger>
                  {{ t('crm.delete') }}
                </a-button>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>

    <PaymentEditModal v-model:open="editOpen" :payment="editing" @saved="reload" />
  </div>
</template>

<script setup lang="ts">
import { RangePicker as ARangePicker } from 'ant-design-vue';
import ListOptions from '../../components/layout/ListOptions.vue';
import { useListState } from '../../composables/useListState';
import { refreshCrm } from './invalidate';
import { PERMS } from '../../permissions';
// =============================================================================
// CRM 回款
//
// 回款必须挂在合同下；金额用分存储。
// 合同的「已回/未回」由 /contracts/{id}/payments 汇总接口计算。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { TablePaginationConfig } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import { useExport } from './useExport';
import { useImport } from './useImport';
import PaymentEditModal from './PaymentEditModal.vue';
import CrmEntityLink from './CrmEntityLink.vue';
import PageCard from '../../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../../components/layout/table';
import { usePaymentMethod } from './usePaymentMethod';

interface PaymentVo {
  id: string;
  contractId: string;
  paymentNo: string;
  amountCents: number;
  paidAt: string | null;
  method: string | null;
}

import type { PageResult } from '../../types/page';
import { formatDateTime } from '../../utils/datetime';

const { t } = useI18n();
/** 回款方式展示走字典，避免列表出现裸 value（transfer/cash…）。 */
const { methodText } = usePaymentMethod();
const queryClient = useQueryClient();
const paidRange = ref<[string, string] | null>(null);

const { page, size, keyword, searchText, hidden, resetList } = useListState('Payments', { paidRange });
const query = useQuery({
  queryKey: computed(
    () => ['crm-payments', page.value, size.value, keyword.value, paidRange.value] as const,
  ),
  queryFn: ({ signal }) => {
    const params = new URLSearchParams({ page: String(page.value), size: String(size.value) });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    if (paidRange.value && paidRange.value.length === 2) {
      params.set('paidFrom', paidRange.value[0]);
      params.set('paidTo', paidRange.value[1]);
    }
    return http.get<PageResult<PaymentVo>>(`/api/crm/payments?${params.toString()}`, signal);
  },
  placeholderData: keepPreviousData,
});
const rows = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);

watch(query.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('crm.loadFailed'));
});

const { exporting, exportNow } = useExport('crm.payments');
const { importing, importFile } = useImport('crm.payments');

function reload(): void {
  void query.refetch();
}

function applyFilter(): void {
  page.value = 1;
  keyword.value = searchText.value;
  void refreshCrm(queryClient, 'payment');
}

function onImport(file: File): boolean {
  void importFile(file).then((ok) => {
    if (ok) void refreshCrm(queryClient, 'payment');
  });
  return false;
}

const columns = computed(() => [
  { title: t('crm.colPaymentNo'), dataIndex: 'paymentNo', key: 'paymentNo', width: 180 },
  { title: t('crm.colContract'), dataIndex: 'contractId', key: 'contract', width: 220 },
  { title: t('crm.colAmount'), dataIndex: 'amountCents', key: 'amount', width: 140 },
  { title: t('crm.colPaidAt'), dataIndex: 'paidAt', key: 'paidAt', width: 190 },
  { title: t('crm.colMethod'), dataIndex: 'method', key: 'method', width: 120 },
  { title: t('crm.colActions'), key: 'actions', width: 150, fixed: 'right' as const },
]);

function formatAmount(cents: number): string {
  return `¥${(cents / 100).toLocaleString('zh-CN', { minimumFractionDigits: 2 })}`;
}

function onTableChange(pagination: TablePaginationConfig): void {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}

const editOpen = ref(false);
const editing = ref<PaymentVo | null>(null);

function openCreate(): void {
  editing.value = null;
  editOpen.value = true;
}

function openEdit(record: PaymentVo): void {
  editing.value = record;
  editOpen.value = true;
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/crm/payments/${id}`),
  onSuccess: () => {
    message.success(t('crm.deleted'));
    void refreshCrm(queryClient, 'payment');
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('crm.deleteFailed'));
  },
});

function onDelete(record: PaymentVo): void {
  deleteMutation.mutate(record.id);
}

</script>

