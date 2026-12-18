<template>
  <a-card :bordered="false" class="widget" :title="t('workbench.crmTitle')">
    <template #extra>
      <router-link v-if="canList" :to="{ name: 'crm-board' }">{{ t('workbench.openBoard') }}</router-link>
    </template>

    <a-alert v-if="summaryQuery.isError.value" type="warning" :message="t(summaryQuery.data.value ? 'common.staleData' : 'common.loadError')">
      <template #action><a-button @click="summaryQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="summaryQuery.isLoading.value" active :paragraph="{ rows: 3 }" />
    <template v-else-if="summary">
      <div class="kpis">
        <div class="kpi">
          <div class="kpi-label">{{ t('workbench.monthSigned') }}</div>
          <div class="kpi-value">{{ formatAmount(thisMonth.contractCents) }}</div>
          <div class="kpi-sub" :class="trendClass(thisMonth.contractCents, lastMonth.contractCents)">
            {{ trendText(thisMonth.contractCents, lastMonth.contractCents) }}
          </div>
        </div>
        <div class="kpi">
          <div class="kpi-label">{{ t('workbench.monthCollected') }}</div>
          <div class="kpi-value green">{{ formatAmount(thisMonth.paymentCents) }}</div>
          <div class="kpi-sub" :class="trendClass(thisMonth.paymentCents, lastMonth.paymentCents)">
            {{ trendText(thisMonth.paymentCents, lastMonth.paymentCents) }}
          </div>
        </div>
        <div class="kpi">
          <div class="kpi-label">{{ t('workbench.receivable') }}</div>
          <div class="kpi-value">{{ formatAmount(summary?.remainingCents ?? 0) }}</div>
          <a-progress :percent="collectionRate" :show-info="false" size="small" status="active" />
        </div>
      </div>

    </template>
    <template v-if="canList">
      <a-alert v-if="stuckQuery.isError.value" type="warning" :message="t(stuckQuery.data.value ? 'common.staleData' : 'common.loadError')">
        <template #action><a-button @click="stuckQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
      </a-alert>
      <a-skeleton v-if="stuckQuery.isLoading.value" active />
      <div v-if="stuckQuery.data.value" class="section-title">
        {{ t('workbench.stuckTitle', { n: stuck[0]?.total ?? 0 }) }}
      </div>
      <a-empty v-if="stuckQuery.isSuccess.value && stuck.length === 0" :image="simpleImage" :description="t('workbench.stuckEmpty')" />
      <ul v-else class="todo-list">
        <li v-for="item in stuck.slice(0, 5)" :key="item.opportunityId">
          <router-link :to="{ name: 'crm-opportunity-detail', params: { id: item.opportunityId } }">
            {{ item.name }}
          </router-link>
          <span class="muted">{{ item.customerName }} · {{ stageLabel(item.stage, t) }}</span>
          <a-tag color="red" class="days">{{ t('workbench.days', { n: Math.floor(item.daysInStage) }) }}</a-tag>
        </li>
      </ul>
    </template>
  </a-card>
</template>

<script setup lang="ts">
// =============================================================================
// CRM 工作台卡片：本月签约/回款（环比）、应收余额、停滞商机待跟进
//
// 职责：只读展示，点击直达看板或商机详情。
// 边界：数据全部来自既有接口（dashboard/summary、opportunities/stuck），均已按数据权限过滤；
//       不新增后端接口。
// =============================================================================

import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { Empty } from 'ant-design-vue';
import { hasPerm } from '../../stores/session';
import { PERMS } from '../../permissions';
import { http } from '../../api/client';
import type { components } from '../../types/api';
import { formatAmount, stageLabel } from './format';
import { monthOverMonth } from './workbench-metrics';

type DashboardSummary = components['schemas']['DashboardSummary'];
type MonthStat = components['schemas']['MonthStat'];
type StuckOpportunity = components['schemas']['StuckOpportunity'];

const { t } = useI18n();
const simpleImage = Empty.PRESENTED_IMAGE_SIMPLE;
const EMPTY_MONTH: MonthStat = { month: '', contractCents: 0, paymentCents: 0 };

const summaryQuery = useQuery({
  queryKey: ['workbench-crm-summary'],
  queryFn: ({ signal }) => http.get<DashboardSummary>('/api/crm/dashboard/summary', signal),
});
const canList = computed(() => hasPerm(PERMS.OPPORTUNITY_LIST));
const stuckQuery = useQuery({
  enabled: canList,
  queryKey: ['workbench-crm-stuck'],
  queryFn: ({ signal }) => http.get<StuckOpportunity[]>('/api/crm/opportunities/stuck?days=14', signal),
});

const summary = computed(() => summaryQuery.data.value);
const stuck = computed(() => stuckQuery.data.value ?? []);
// 后端 months 按时间升序给出最近 6 个月（含本月），末两项即本月与上月。
const thisMonth = computed(() => summary.value?.months.at(-1) ?? EMPTY_MONTH);
const lastMonth = computed(() => summary.value?.months.at(-2) ?? EMPTY_MONTH);
const collectionRate = computed(() => {
  const total = summary.value?.contractAmountCents ?? 0;
  return total > 0 ? Math.round(((summary.value?.paidCents ?? 0) / total) * 100) : 0;
});

function trendText(current: number, previous: number): string {
  const change = monthOverMonth(current, previous);
  if (change === null) return t('workbench.momNone');
  return t('workbench.mom', { pct: `${change > 0 ? '+' : ''}${change}%` });
}

function trendClass(current: number, previous: number): string {
  const change = monthOverMonth(current, previous);
  if (change === null || change === 0) return 'muted';
  return change > 0 ? 'up' : 'down';
}
</script>

<style scoped>
.widget { height: 100%; }
.kpis { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; margin-bottom: 16px; }
.kpi { padding: 12px; border-radius: var(--ad-radius-sm); background: var(--ad-color-bg); }
.kpi-label { font-size: 12px; color: var(--ad-color-text-secondary); }
.kpi-value { margin: 4px 0; font-size: 20px; font-weight: 700; color: var(--ad-color-text); }
.kpi-value.green { color: #16a34a; }
.kpi-sub { font-size: 12px; }
.up { color: #16a34a; }
.down { color: #dc2626; }
.muted { color: var(--ad-color-text-tertiary); font-size: 12px; }
.section-title { margin-bottom: 8px; font-weight: 600; }
.todo-list { margin: 0; padding: 0; list-style: none; }
.todo-list li { display: flex; align-items: center; gap: 8px; padding: 6px 0; border-bottom: 1px solid var(--ad-border); }
.todo-list li:last-child { border-bottom: none; }
.days { margin-left: auto; }
@media (max-width: 768px) { .kpis { grid-template-columns: 1fr; } }
</style>
