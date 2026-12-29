<template>
  <!--
    审计统计条：审计总量、告警/投递统计与热门动作标签。
    边界：纯展示，数据由父组件传入；动作码经 useAuditActionLabel 转为可读标签，原码放 title。
  -->
  <div class="stats">
    <a-statistic :title="t('audit.statTotal')" :value="stats.total" />
    <template v-if="alertStats">
      <a-statistic :title="t('audit.statUnacked')" :value="alertStats.unacked" />
      <a-statistic :title="t('audit.statAcked')" :value="alertStats.acknowledged" />
      <a-statistic :title="t('audit.statAvgAck')" :value="(alertStats.avgAckMinutes ?? 0).toFixed(1)" />
      <a-statistic :title="t('audit.statNotifyFailed')" :value="alertStats.notifyFailed" />
    </template>
    <template v-if="deliveryStats">
      <a-statistic :title="t('audit.statDeliveryTotal')" :value="deliveryStats.total" />
      <a-statistic :title="t('audit.statPending')" :value="deliveryStats.pending" />
      <a-statistic :title="t('audit.statDead')" :value="deliveryStats.dead" />
    </template>
    <div class="stat-actions">
      <a-tag v-for="a in stats.byAction.slice(0, 6)" :key="a.action" :title="a.action">
        {{ label(a.action) }} · {{ a.count }}
      </a-tag>
    </div>
  </div>
</template>

<script setup lang="ts">
import { Statistic as AStatistic } from 'ant-design-vue';
// 审计统计条（从 AuditLogTable 拆出，控制单文件 ≤ 300 行）。
import { useI18n } from 'vue-i18n';
import { useAuditActionLabel } from '../composables/useAuditActionLabel';
import type { AlertStats, AuditStats, DeliveryStats } from '../types/audit';

defineProps<{
  stats: AuditStats;
  alertStats: AlertStats | null;
  deliveryStats: DeliveryStats | null;
}>();

const { t } = useI18n();
const { label } = useAuditActionLabel();
</script>

<style scoped>
.stats {
  display: flex;
  flex-wrap: wrap;
  gap: 32px;
  margin-bottom: 16px;
}

.stat-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  align-items: center;
}
</style>
