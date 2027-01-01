<!--
  CRM 财务概览：展示合同收入、到账、待回款和回款趋势。

  边界：只读取 dashboard/summary 已按数据权限过滤的汇总，不新增成本或费用口径。
  关键约束：没有成本/费用数据时不计算净利润，页面必须明确展示当前统计边界。
-->
<template>
  <div class="page">
    <PageCard :title="t('crm.financeProfitLossTitle')" :description="t('crm.financeProfitLossDescription')">
      <template #actions>
        <a-button :loading="loading" @click="reload">{{ t('crm.refresh') }}</a-button>
      </template>

      <a-alert
        class="notice"
        type="info"
        show-icon
        :message="t('crm.financeCostNotice')"
      />

      <a-spin :spinning="loading">
        <a-row :gutter="16" class="summary-grid">
          <a-col :xs="24" :sm="12" :lg="6">
            <div class="summary-card">
              <div class="summary-label">{{ t('crm.financeIncome') }}</div>
              <div class="summary-value">{{ formatAmount(summary?.contractAmountCents ?? 0) }}</div>
              <div class="summary-sub">{{ t('crm.contracts', { n: summary?.contractCount ?? 0 }) }}</div>
            </div>
          </a-col>
          <a-col :xs="24" :sm="12" :lg="6">
            <div class="summary-card received">
              <div class="summary-label">{{ t('crm.financeReceived') }}</div>
              <div class="summary-value">{{ formatAmount(summary?.paidCents ?? 0) }}</div>
              <div class="summary-sub">{{ t('crm.financeCollectionRate') }} {{ collectionRate }}</div>
            </div>
          </a-col>
          <a-col :xs="24" :sm="12" :lg="6">
            <div class="summary-card receivable">
              <div class="summary-label">{{ t('crm.financeReceivable') }}</div>
              <div class="summary-value">{{ formatAmount(summary?.remainingCents ?? 0) }}</div>
              <div class="summary-sub">{{ t('crm.financeNoCost') }}</div>
            </div>
          </a-col>
          <a-col :xs="24" :sm="12" :lg="6">
            <div class="summary-card">
              <div class="summary-label">{{ t('crm.financeCollectionRate') }}</div>
              <div class="summary-value">{{ collectionRate }}</div>
              <div class="summary-sub">{{ t('crm.paidOverContract') }}</div>
            </div>
          </a-col>
        </a-row>

        <a-divider orientation="left">{{ t('crm.financeIncomeTrend') }}</a-divider>
        <a-table
          size="small"
          :columns="columns"
          :data-source="summary?.months ?? []"
          :pagination="false"
          row-key="month"
        >
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'contract'">{{ formatAmount(record.contractCents) }}</template>
            <template v-else-if="column.key === 'payment'">{{ formatAmount(record.paymentCents) }}</template>
            <template v-else-if="column.key === 'balance'">
              {{ formatAmount(record.contractCents - record.paymentCents) }}
            </template>
          </template>
        </a-table>
      </a-spin>
    </PageCard>
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// CRM 盈亏概览
//
// 只展示现有合同与回款数据；成本、费用和支出尚未建模，因此不把应收差额
// 伪装成利润，避免财务口径误导。
// =============================================================================

import { computed, watch } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { components } from '../../types/api';
import PageCard from '../../components/layout/PageCard.vue';
import { formatAmount } from './format';

type DashboardSummary = components['schemas']['DashboardSummary'];

const { t } = useI18n();
const query = useQuery({
  queryKey: ['crm-finance-summary'],
  queryFn: ({ signal }) => http.get<DashboardSummary>('/api/crm/dashboard/summary', signal),
});
const summary = computed(() => query.data.value ?? null);
const loading = computed(() => query.isFetching.value);
const collectionRate = computed(() => {
  const total = summary.value?.contractAmountCents ?? 0;
  if (total <= 0) return '—';
  return `${Math.round(((summary.value?.paidCents ?? 0) / total) * 100)}%`;
});
const columns = computed(() => [
  { title: t('crm.financeMonth'), dataIndex: 'month', key: 'month', width: 160 },
  { title: t('crm.financeIncome'), dataIndex: 'contractCents', key: 'contract' },
  { title: t('crm.financeReceived'), dataIndex: 'paymentCents', key: 'payment' },
  { title: t('crm.financeReceivable'), key: 'balance' },
]);

watch(query.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('crm.loadFailed'));
});

function reload(): void {
  void query.refetch();
}
</script>

<style scoped>
.notice {
  margin: 12px 0 16px;
}

.summary-grid {
  margin-bottom: 8px;
}

.summary-card {
  min-height: 116px;
  padding: 16px;
  border: 1px solid var(--ad-border);
  border-radius: var(--ad-radius-sm);
  background: #f8fafc;
}

.summary-card.received {
  background: #f0fdf4;
  border-color: #bbf7d0;
}

.summary-card.receivable {
  background: #fff7ed;
  border-color: #fed7aa;
}

.summary-label {
  color: var(--ad-color-text-secondary);
  font-size: 13px;
}

.summary-value {
  margin-top: 8px;
  color: var(--ad-color-text);
  font-size: 22px;
  font-weight: 650;
}

.summary-sub {
  margin-top: 6px;
  color: var(--ad-color-text-tertiary);
  font-size: 12px;
}
</style>
