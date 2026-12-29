<!-- 租户账单：服务端分页、用量依据、收退款和状态确认。刷新失败时禁止在过时余额上操作。 -->
<template>
  <a-modal :open="open" :title="t('tenants.billsTitle')" :footer="null" width="1120px" @update:open="emit('update:open', $event)">
    <a-space wrap>
      <a-input v-model:value="month" type="month" :aria-label="t('tenants.colMonth')" allow-clear />
      <a-select v-model:value="status" :aria-label="t('tenants.colStatus')" style="min-width: 150px">
        <a-select-option value="">{{ t('tenants.allStatuses') }}</a-select-option>
        <a-select-option v-for="(label, key) in statuses" :key="key" :value="key">{{ t(label) }}</a-select-option>
      </a-select>
      <a-button :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    </a-space>
    <BillOperations v-if="open" :month="month" />
    <a-alert v-if="isError" type="warning" :message="t(data ? 'common.staleData' : 'tenants.billLoadFailed')" />
    <a-table :data-source="data?.data ?? []" :columns="columns" :loading="isFetching" size="small" row-key="id"
      :scroll="{ x: 1000 }" :pagination="{ current: page, pageSize: size, total: data?.page.total ?? 0, showSizeChanger: true, onChange: turn }">
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'status'">{{ t(statuses[record.status]) }}</template>
        <template v-else-if="column.key === 'source'">
          <a-tag :color="complete(record) ? 'green' : 'orange'">{{ t(sources[record.usageSource] ?? 'tenants.billLegacy') }}</a-tag>
          <div v-if="record.snapshotDays != null">{{ t('tenants.coverage', { days: record.snapshotDays, total: record.monthDays, rate: Math.round(record.snapshotDays * 100 / record.monthDays) }) }}</div>
        </template>
        <template v-else-if="column.key === 'actions' && !isError && !isFetching">
          <a-button type="link" size="small" @click="ledger = record">{{ t('tenants.ledger') }}</a-button>
          <OperationTrail resource-type="sys_tenant_bill" :resource-id="record.id" />
          <a-space v-perm="PERMS.TENANT_EDIT" :size="2" wrap>
            <a-button v-if="record.status === 'draft'" type="link" size="small" @click="confirmStatus(record, 'issued')">{{ t('tenants.issue') }}</a-button>
            <a-button v-if="record.status === 'issued' && entryLimit(record, false)" type="link" size="small"
              @click="entry = { bill: record, refund: false }">{{ t('tenants.receive') }}</a-button>
            <a-button v-if="record.status === 'issued' && record.totalCents === record.paidCents" type="link" size="small"
              @click="confirmStatus(record, 'paid')">{{ t('tenants.billSettle') }}</a-button>
            <a-button v-if="record.status === 'issued' && entryLimit(record, false)" type="link" size="small"
              @click="collection = record.id">{{ t('tenants.collect') }}</a-button>
            <a-button v-if="['issued','paid'].includes(record.status) && entryLimit(record, true)" type="link" size="small"
              @click="entry = { bill: record, refund: true }">{{ t('tenants.refund') }}</a-button>
            <a-button v-if="['draft','issued'].includes(record.status)" :disabled="record.paidCents !== 0" type="link" size="small"
              danger @click="confirmStatus(record, 'void')">{{ t('tenants.void') }}</a-button>
          </a-space>
        </template>
      </template>
    </a-table>
    <BillEntryModal v-if="entry" v-bind="entry" @close="entry = null" @saved="saved" />
    <BillLedger v-if="ledger" :bill="ledger" @close="ledger = null" />
    <TenantCollectionModal v-if="collection" :key="collection" :open="!!collection" :bill-id="collection" @update:open="collection = $event ? collection : ''" />
  </a-modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { message, Modal } from 'ant-design-vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import type { PageResult } from '../../types/page';
import { useValidPage } from '../system/useSystemList';
import TenantCollectionModal from './TenantCollectionModal.vue';
import OperationTrail from '../../components/OperationTrail.vue';
import BillOperations from './BillOperations.vue';
import BillLedger from './BillLedger.vue';
import BillEntryModal from './BillEntryModal.vue';
import { entryLimit } from './bill-entry';
import type { TenantBillRow } from './types';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'update:open', v: boolean): void }>();
const month = defineModel<string>('month', { required: true });
const { t } = useI18n();
const client = useQueryClient();
const page = ref(1);
const size = ref(10);
const status = ref('');
const entry = ref<{ bill: TenantBillRow; refund: boolean } | null>(null);
const collection = ref('');
const ledger = ref<TenantBillRow | null>(null);
/** 历史未记录天数时按待核实处理。 */
function complete(row: TenantBillRow) {
  return row.usageSource === 'snapshot' && row.snapshotDays != null && row.snapshotDays === row.monthDays;
}
const statuses: Record<string, string> = { draft: 'tenants.billStatusDraft', issued: 'tenants.billStatusIssued',
  paid: 'tenants.billStatusPaid', void: 'tenants.billStatusVoid' };
const sources: Record<string, string> = { live: 'tenants.billLive', snapshot: 'tenants.billSnapshot', legacy: 'tenants.billLegacy' };
const columns = computed(() => [
  { title: t('tenants.colTenant'), dataIndex: 'tenantName' },
  { title: t('tenants.colMonth'), dataIndex: 'billMonth', width: 110 },
  { title: t('tenants.currency'), dataIndex: 'currency', width: 75 },
  { title: t('tenants.billSource'), key: 'source', width: 120 },
  { title: t('tenants.colUsers'), dataIndex: 'avgUsers', width: 85 },
  { title: t('tenants.colAmount'), dataIndex: 'totalCents', width: 105 },
  { title: t('tenants.billNet'), dataIndex: 'paidCents', width: 105 },
  { title: t('tenants.colStatus'), key: 'status', width: 90 },
  { title: t('tenants.colActions'), key: 'actions', width: 200 },
]);
const params = computed(() => {
  const p = new URLSearchParams({ page: String(page.value), size: String(size.value) });
  if (month.value) p.set('month', month.value);
  if (status.value) p.set('status', status.value);
  return p.toString();
});
const { data, isFetching, isError, refetch } = useQuery({
  enabled: computed(() => props.open), staleTime: 0,
  queryKey: computed(() => ['tenant-bills', 'page', params.value] as const),
  queryFn: ({ signal, queryKey }) => http.get<PageResult<TenantBillRow>>(`/api/system/tenants/bills/page?${queryKey[2]}`, signal),
});
watch([month, status], () => { page.value = 1; });
useValidPage(page, size, () => data.value?.page.total);

/** 切换每页条数从首页重查。 */
function turn(next: number, limit: number) {
  page.value = size.value === limit ? next : 1;
  size.value = limit;
}

/** 收款、退款和状态变化必须同时刷新账单与对账读模型。 */
function saved() {
  entry.value = null;
  void client.invalidateQueries({ queryKey: ['tenant-bills'] });
}

/** 出账前确认估算依据；作废必须明确确认，冲突后强制刷新原列表。 */
function confirmStatus(row: TenantBillRow, target: 'issued' | 'paid' | 'void') {
  const summary = t('tenants.billBalance', { tenant: row.tenantName, month: row.billMonth.slice(0, 7), currency: row.currency,
    total: row.totalCents, paid: row.paidCents, due: row.totalCents - row.paidCents });
  Modal.confirm({
    title: t(target === 'void' ? 'tenants.confirmVoid' : target === 'paid' ? 'tenants.billSettle' : 'tenants.confirmIssue'),
    content: target === 'issued' && !complete(row) ? `${summary} · ${t('tenants.estimateWarning')}` : summary,
    okType: target === 'void' ? 'danger' : 'primary',
    onOk: async () => {
      try {
        await http.put(`/api/system/tenants/bills/${row.id}/status`, { status: target, expectedVersion: row.version });
        message.success(t('tenants.billStatusUpdated'));
      } catch (error) {
        message.error(error instanceof ApiError ? error.message : t('tenants.billUpdateFailed'));
      } finally { saved(); }
    },
  });
}
</script>
