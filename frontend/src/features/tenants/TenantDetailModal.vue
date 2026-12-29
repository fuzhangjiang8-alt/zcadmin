<!-- 租户详情按租户隔离，切换或关闭后旧请求无法覆盖下一次结果。 -->
<template>
  <a-modal
    :open="open"
    :title="t('tenants.detailTitle')"
    :footer="null"
    width="760px"
    :body-style="{ maxHeight: '70vh', overflowY: 'auto' }"
    @update:open="emit('update:open', $event)"
  >
    <a-alert v-if="isError" type="warning" :message="t('tenants.detailLoadFailed')">
      <template #action><a-button :loading="loading" @click="refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-spin v-else :spinning="loading">
      <a-tabs v-model:activeKey="activeTab">
        <a-tab-pane key="basic" :tab="t('tenants.tabBasic')">
          <a-descriptions :column="2" size="small" bordered>
            <a-descriptions-item :label="t('tenants.dCode')">{{ detail?.code }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dName')">{{ detail?.name }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dStatus')">{{ detail?.status }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCreated')">{{ formatDateTime(detail?.createdAt) }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dUsers')">
              {{ detail?.userCount }} / {{ detail?.maxUsers || t('tenants.unlimited') }}
            </a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dFiles')">{{ detail?.fileCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dStorage')">{{ storageText(detail ?? undefined) }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dSessions')">{{ detail?.sessionCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dAudits')">{{ detail?.auditCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dBill')">{{ billText }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCrmCustomer')">{{ detail?.customerCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCrmOpportunity')">{{ detail?.opportunityCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCrmContact')">{{ detail?.contactCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCrmContract')">{{ detail?.contractCount }}</a-descriptions-item>
            <a-descriptions-item :label="t('tenants.dCrmPayment')">{{ detail?.paymentCount }}</a-descriptions-item>
          </a-descriptions>
        </a-tab-pane>

        <a-tab-pane key="usage" :tab="t('tenants.tabUsage')">
          <a-radio-group v-model:value="trendMetric" size="small" style="margin-bottom: 12px">
            <a-radio-button value="userCount">{{ t('tenants.trendUser') }}</a-radio-button>
            <a-radio-button value="storageMb">{{ t('tenants.trendStorage') }}</a-radio-button>
            <a-radio-button value="customerCount">{{ t('tenants.trendCustomer') }}</a-radio-button>
            <a-radio-button value="contractCount">{{ t('tenants.trendContract') }}</a-radio-button>
          </a-radio-group>
          <UsageTrendChart :title="trendTitle" :unit="trendUnit" :points="trendPoints" />
          <a-table
            :data-source="usagePoints"
            :columns="usageColumns"
            :pagination="{ pageSize: 8, showSizeChanger: false }"
            size="small"
            row-key="snapshotDate"
          >
            <template #bodyCell="{ column, record }">
              <span v-if="column.key === 'storageUsed'">
                {{ (record.storageUsed / 1024 / 1024).toFixed(1) }} MB
              </span>
            </template>
          </a-table>
        </a-tab-pane>

        <a-tab-pane key="audits" :tab="t('tenants.recentAudits')">
          <a-table
            :data-source="detail?.recentAudits ?? []"
            :columns="auditColumns"
            :pagination="{ pageSize: 8, showSizeChanger: false }"
            size="small"
            row-key="createdAt"
          />
        </a-tab-pane>
      </a-tabs>
    </a-spin>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 租户详情弹窗
//
// 打开时并行拉取汇总、近 30 天用量、本月账单预估；三个接口互不依赖。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import UsageTrendChart from '../../components/UsageTrendChart.vue';
import { storageText } from './types';
import type { TenantBill, TenantSummary, TenantVo, UsagePoint } from './types';
import { formatDateTime } from '../../utils/datetime';

const props = defineProps<{ open: boolean; tenant: TenantVo | null }>();
const emit = defineEmits<{ (e: 'update:open', v: boolean): void }>();

const { t } = useI18n();
const { data, isFetching: loading, isError, refetch } = useQuery({
  enabled: computed(() => props.open && !!props.tenant),
  queryKey: computed(() => ['tenant-detail', props.tenant?.id] as const),
  staleTime: 0,
  gcTime: 0,
  queryFn: ({ queryKey: [, id], signal }) => Promise.all([
    http.get<TenantSummary>('/api/system/tenants/' + id + '/summary', signal),
    http.get<UsagePoint[]>('/api/system/tenants/' + id + '/usage?days=30', signal),
    http.get<TenantBill>('/api/system/tenants/' + id + '/bill', signal),
  ]),
});
const detail = computed(() => data.value?.[0]);
const usagePoints = computed(() => data.value?.[1] ?? []);
const bill = computed(() => data.value?.[2]);
const trendMetric = ref<'userCount' | 'storageMb' | 'customerCount' | 'contractCount'>('userCount');
const activeTab = ref('basic');

const trendTitle = computed(
  () =>
    ({
      userCount: t('tenants.trendUsers'),
      storageMb: t('tenants.trendStorageUsed'),
      customerCount: t('tenants.dCrmCustomer'),
      contractCount: t('tenants.dCrmContract'),
    })[trendMetric.value],
);
const trendUnit = computed(() => (trendMetric.value === 'storageMb' ? 'MB' : ''));
const trendPoints = computed(() =>
  usagePoints.value.map((point) => ({
    date: point.snapshotDate,
    value:
      trendMetric.value === 'storageMb'
        ? Number((point.storageUsed / 1024 / 1024).toFixed(1))
        : point[trendMetric.value],
  })),
);
const billText = computed(() =>
  bill.value ? `${(bill.value.totalCents / 100).toFixed(2)} ${bill.value.currency}` : '-',
);

const usageColumns = computed(() => [
  { title: t('tenants.colDate'), dataIndex: 'snapshotDate', key: 'snapshotDate', width: 110 },
  { title: t('tenants.colUsers'), dataIndex: 'userCount', key: 'userCount', width: 80 },
  { title: t('tenants.dFiles'), dataIndex: 'fileCount', key: 'fileCount', width: 80 },
  { title: t('tenants.trendStorage'), dataIndex: 'storageUsed', key: 'storageUsed', width: 110 },
  { title: t('tenants.trendCustomer'), dataIndex: 'customerCount', key: 'customerCount', width: 80 },
  { title: t('tenants.trendContract'), dataIndex: 'contractCount', key: 'contractCount', width: 80 },
]);
const auditColumns = computed(() => [
  { title: t('tenants.colAction'), dataIndex: 'action', key: 'action' },
  { title: t('tenants.colTime'), dataIndex: 'createdAt', key: 'createdAt', width: 190, customRender: ({ text }: { text: string | null }) => formatDateTime(text) },
]);

watch([() => props.open, () => props.tenant?.id], () => { activeTab.value = 'basic'; });
</script>
