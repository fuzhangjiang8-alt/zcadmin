<template>
  <div class="page">
    <PageCard :title="t('crmBoard.title')" :description="t('crmBoard.desc')">
      <template #filters>
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('crm.searchOpportunity')"
          allow-clear
          style="width: 240px"
          @search="keyword = searchText"
        />
        <a-tag v-if="summary.data.value" color="blue">{{ t('crmBoard.summary', { n: total, amount: formatAmount(openAmount) }) }}</a-tag>
      </template>
      <template #actions>
        <a-button :loading="loading" @click="reload">{{ t('crm.refresh') }}</a-button>
        <a-button @click="router.push({ name: 'crm-pipeline' })">{{ t('crmBoard.funnel') }}</a-button>
        <a-button v-perm="PERMS.OPPORTUNITY_ADD" type="primary" @click="createOpen = true">
          {{ t('crm.newOpportunity') }}
        </a-button>
        <a-button @click="goBack">{{ t('common.back') }}</a-button>
      </template>

      <a-alert v-if="summary.isError.value" type="error" :message="t(summary.data.value ? 'common.staleData' : 'common.loadError')" />
      <a-spin :spinning="loading && !summary.data.value">
        <div v-if="summary.data.value" class="board" role="list">
          <OpportunityBoardColumn
            v-for="column in columns"
            :key="column.stage"
            :summary="column"
            :keyword="keyword.trim()"
            :pending="pending"
            :label="stageLabel(column.stage, t)"
            :color="STAGE_COLORS[column.stage] ?? '#94a3b8'"
            :draggable="canEdit && !pending"
            :drop-active="dragging !== null && canMove(dragging.stage, column.stage)"
            @drop-card="(id) => dragging?.id === id && onDrop(dragging, column.stage)"
            @move="onDrop"
            @drag-start="(card) => (dragging = card)"
            @drag-end="dragging = null"
            @detail="openDetail"
          />
        </div>
      </a-spin>
    </PageCard>

    <OpportunityEditModal v-model:open="createOpen" :opportunity="null" @saved="reload" />
    <OpportunityBoardDetailModal v-model:open="detailOpen" :card="detailCard" />
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 商机看板：按阶段分列，拖拽卡片即推进阶段（销售日常跟单入口）
//
// 职责：拉取可见商机、拖拽改阶段（乐观更新 + 失败回滚）、停滞标红、赢单后引导建合同。
// 边界：阶段写入复用 PATCH /api/crm/opportunities/{id}，带 expectedVersion 防并发覆盖；
//       数据权限、阶段校验与阶段历史记录均由后端完成，前端只做交互预判。
// 汇总按全量匹配结果计算，各列按相同关键字独立分页。
// =============================================================================

import { computed, ref } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { Modal, message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import PageCard from '../../components/layout/PageCard.vue';
import type { components } from '../../types/api';
import { refreshCrm } from './invalidate';
import { formatAmount, stageLabel } from './format';
import { BOARD_STAGES, STAGE_COLORS, canMove, needsConfirm } from './board';
import type { BoardCard } from './board';
import OpportunityBoardColumn from './OpportunityBoardColumn.vue';
import OpportunityEditModal from './OpportunityEditModal.vue';
import OpportunityBoardDetailModal from './OpportunityBoardDetailModal.vue';
import { useQueryAction } from '../../composables/useQueryAction';

type OpportunityVo = components['schemas']['OpportunityVo'];
type StageStat = components['schemas']['StageStat'];

const { t } = useI18n();
const router = useRouter();
const queryClient = useQueryClient();
const searchText = ref('');
const keyword = ref('');
const dragging = ref<BoardCard | null>(null);
const pending = ref<{ card: BoardCard; to: string; keyword: string } | null>(null);
const createOpen = ref(false);
const detailOpen = ref(false);
const detailCard = ref<BoardCard | null>(null);
useQueryAction('create', () => (createOpen.value = hasPerm(PERMS.OPPORTUNITY_ADD)));
const canEdit = computed(() => hasPerm(PERMS.OPPORTUNITY_EDIT));

const summary = useQuery({
  queryKey: computed(() => ['crm-board', 'summary', keyword.value.trim()] as const),
  queryFn: ({ signal, queryKey }) => http.get<StageStat[]>('/api/crm/opportunities/stats?' + new URLSearchParams({ keyword: queryKey[2] }), signal),
});
const loading = computed(() => summary.isFetching.value);
const columns = computed(() => {
  const stats = new Map((summary.data.value ?? []).map(s => [s.stage, s]));
  const stages = new Set([...BOARD_STAGES, ...stats.keys()]);
  return [...stages].map(stage => stats.get(stage) ?? { stage, count: 0, amountCents: 0 });
});
const total = computed(() => columns.value.reduce((n, c) => n + c.count, 0));
const openAmount = computed(() => columns.value.reduce((n, c) => ['won', 'lost'].includes(c.stage) ? n : n + c.amountCents, 0));
function reload() { return refreshCrm(queryClient, 'opportunity'); }

function openDetail(card: BoardCard): void {
  detailCard.value = card;
  detailOpen.value = true;
}

/** 有应用内历史时后退；直接打开/刷新看板时无可退页面，回到首页工作台。 */
function goBack(): void {
  if (window.history.state?.back) router.back();
  else void router.push({ name: 'home' });
}

/** 落卡：校验 → （终态）二次确认 → 乐观更新 → 提交；失败回滚并提示。 */
function onDrop(card: BoardCard, to: string): void {
  dragging.value = null;
  if (!canEdit.value || !canMove(card.stage, to) || pending.value) return;
  if (!needsConfirm(card.stage, to)) {
    void commitMove(card, to);
    return;
  }
  Modal.confirm({
    title: t('crmBoard.confirmTitle'),
    content: t('crmBoard.confirmContent', { name: card.name, stage: stageLabel(to, t) }),
    onOk: () => commitMove(card, to),
  });
}

async function commitMove(card: BoardCard, to: string): Promise<void> {
  if (pending.value) return;
  pending.value = { card, to, keyword: keyword.value.trim() };
  try {
    await http.patch<OpportunityVo>(`/api/crm/opportunities/${card.id}`, {
      stage: to,
      expectedVersion: card.version,
    });
    message.success(t('crmBoard.moved', { stage: stageLabel(to, t) }));
    if (to === 'won' && hasPerm(PERMS.CONTRACT_ADD)) promptContract(card);
  } catch (error) {
    pending.value = null;
    const conflict = error instanceof ApiError && error.status === 409;
    message.error(conflict ? t('crmBoard.conflict') : error instanceof ApiError ? error.message : t('crm.saveFailed'));
  } finally {
    await reload();
    pending.value = null;
  }
}

/** 赢单是最容易断流的节点：直接引导去商机详情创建合同。 */
function promptContract(card: BoardCard): void {
  Modal.confirm({
    title: t('crm.oppWonTitle'),
    content: t('crm.oppWonContent'),
    okText: t('crm.goCreateContract'),
    cancelText: t('crm.later'),
    onOk: () => router.push({ name: 'crm-opportunity-detail', params: { id: card.id } }),
  });
}
</script>

<style scoped>
.board {
  display: grid;
  grid-template-columns: repeat(5, minmax(220px, 1fr));
  gap: 12px;
  overflow-x: auto;
  padding-bottom: 4px;
}
</style>
