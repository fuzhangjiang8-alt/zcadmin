<!-- 对账只展示正式账单，按租户和币种标识行，月份筛选与导出共享。 -->
<template>
  <a-modal
    :open="open"
    :title="t('tenants.reconTitle')"
    :footer="null"
    width="900px"
    @update:open="emit('update:open', $event)"
  >
    <a-space wrap>
      <a-input v-model:value="month" type="month" allow-clear :aria-label="t('tenants.colMonth')" />
      <a-button :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    </a-space>
    <a-alert :type="isError ? 'warning' : 'info'" :message="isError ? t(data ? 'common.staleData' : 'tenants.reconLoadFailed') : t('tenants.billScope')" />
    <a-table
      :data-source="data ?? []"
      :columns="columns"
      :loading="isFetching"
      size="small"
      :row-key="rowKey"
      :pagination="{ pageSize: 10 }"
    />
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 账单对账弹窗
// =============================================================================

import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import type { ReconciliationRow } from './types';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'update:open', v: boolean): void }>();

const { t } = useI18n();
const month = defineModel<string>('month', { required: true });
const rowKey = (row: ReconciliationRow) => `${row.tenantId}:${row.currency}`;
const { data, isFetching, isError, refetch } = useQuery({
  enabled: computed(() => props.open), staleTime: 0,
  queryKey: computed(() => ['tenant-bills', 'recon', month.value] as const),
  queryFn: ({ signal, queryKey }) => http.get<ReconciliationRow[]>('/api/system/tenants/bills/reconciliation'
    + (queryKey[2] ? `?month=${encodeURIComponent(queryKey[2])}` : ''), signal),
});

const columns = computed(() => [
  { title: t('tenants.colTenant'), dataIndex: 'tenantName', key: 'tenantName' },
  { title: t('tenants.currency'), dataIndex: 'currency', width: 80 },
  { title: t('tenants.colBillCount'), dataIndex: 'billCount', key: 'billCount', width: 70 },
  { title: t('tenants.colTotal'), dataIndex: 'totalCents', key: 'totalCents', width: 100 },
  { title: t('tenants.colPaid'), dataIndex: 'paidCents', key: 'paidCents', width: 100 },
  { title: t('tenants.colRefunded'), dataIndex: 'refundedCents', key: 'refundedCents', width: 100 },
  { title: t('tenants.colOutstanding'), dataIndex: 'outstandingCents', key: 'outstandingCents', width: 100 },
]);
</script>
