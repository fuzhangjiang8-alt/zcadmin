<template>
  <a-modal
    :open="props.open"
    :title="props.card?.name ?? t('crm.opportunityDetail')"
    :footer="null"
    width="540px"
    @cancel="close"
  >
    <a-descriptions v-if="props.card" :column="2" bordered size="small">
      <a-descriptions-item :label="t('crm.oppName')" :span="2">
        {{ props.card.name }}
      </a-descriptions-item>
      <a-descriptions-item :label="t('crm.customer')">
        {{ props.card.customerName ?? '—' }}
      </a-descriptions-item>
      <a-descriptions-item :label="t('crm.stage')">
        <a-tag :color="stageColor(props.card.stage)">{{ stageLabel(props.card.stage, t) }}</a-tag>
      </a-descriptions-item>
      <a-descriptions-item :label="t('crm.colAmount')">
        {{ props.card.amountCents == null ? '-' : formatAmount(props.card.amountCents) }}
      </a-descriptions-item>
      <a-descriptions-item :label="t('crm.expectedClose')">
        {{ props.card.expectedClose?.slice(0, 10) ?? '-' }}
      </a-descriptions-item>
      <a-descriptions-item :label="t('crmBoard.stuck')" :span="2">
        <a-tag v-if="props.card.isStuck" color="red">{{ t('crmBoard.stuck') }}</a-tag>
        <span v-else>—</span>
      </a-descriptions-item>
    </a-descriptions>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 商机看板详情弹窗
//
// 职责：展示看板卡片已有的商机摘要，避免查看详情时离开当前拖拽看板。
// 边界：弹窗只展示当前卡片快照，编辑、合同和阶段历史仍由商机详情页负责。
// =============================================================================

import { useI18n } from 'vue-i18n';
import { formatAmount, stageLabel } from './format';
import type { BoardCard } from './board';

const props = withDefaults(defineProps<{
  open: boolean;
  card: BoardCard | null;
}>(), {
  card: null,
});
const emit = defineEmits<{ (event: 'update:open', value: boolean): void }>();
const { t } = useI18n();

function close(): void {
  emit('update:open', false);
}

function stageColor(stage: string): string {
  return ({ initial: 'default', proposal: 'blue', negotiation: 'orange', won: 'green', lost: 'red' })[stage] ?? 'default';
}
</script>
