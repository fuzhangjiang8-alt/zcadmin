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
        <a-tag color="blue">{{ t('crmBoard.summary', { n: cards.length, amount: formatAmount(openAmount) }) }}</a-tag>
        <a-tag v-if="truncated" color="orange">{{ t('crmBoard.truncated', { n: BOARD_LIMIT }) }}</a-tag>
      </template>
      <template #actions>
        <a-button :loading="loading" @click="reload">{{ t('crm.refresh') }}</a-button>
        <a-button @click="router.push({ name: 'crm-pipeline' })">{{ t('crmBoard.funnel') }}</a-button>
        <a-button v-perm="PERMS.OPPORTUNITY_ADD" type="primary" @click="createOpen = true">
          {{ t('crm.newOpportunity') }}
        </a-button>
        <a-button @click="goBack">{{ t('common.back') }}</a-button>
      </template>

      <a-spin :spinning="loading && cards.length === 0">
        <div class="board" role="list">
          <OpportunityBoardColumn
            v-for="column in columns"
            :key="column.stage"
            :column="column"
            :label="stageLabel(column.stage, t)"
            :color="STAGE_COLORS[column.stage] ?? '#94a3b8'"
            :stuck-ids="stuckIds"
            :customer-name="customerName"
            :draggable="canEdit"
            :drop-active="dragging !== null && canMove(dragging.stage, column.stage)"
            :saving-id="savingId"
            @drop-card="(id) => onDrop(id, column.stage)"
            @drag-start="(card) => (dragging = card)"
            @drag-end="dragging = null"
          />
        </div>
      </a-spin>
    </PageCard>

    <OpportunityEditModal v-model:open="createOpen" :opportunity="null" @saved="reload" />
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 商机看板：按阶段分列，拖拽卡片即推进阶段（销售日常跟单入口）
//
// 职责：拉取可见商机、拖拽改阶段（乐观更新 + 失败回滚）、停滞标红、赢单后引导建合同。
// 边界：阶段写入复用 PATCH /api/crm/opportunities/{id}，带 expectedVersion 防并发覆盖；
//       数据权限、阶段校验与阶段历史记录均由后端完成，前端只做交互预判。
// 关键约束：一次最多拉 BOARD_LIMIT 条（后端分页上限 200），超出时明确提示改用列表筛选。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { Modal, message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import PageCard from '../../components/layout/PageCard.vue';
import type { components } from '../../types/api';
import type { PageResult } from '../../types/page';
import { formatAmount, stageLabel } from './format';
import { STAGE_COLORS, canMove, groupByStage, moveCard, needsConfirm } from './board';
import type { BoardCard } from './board';
import OpportunityBoardColumn from './OpportunityBoardColumn.vue';
import OpportunityEditModal from './OpportunityEditModal.vue';
import { useQueryAction } from '../../composables/useQueryAction';

type OpportunityVo = components['schemas']['OpportunityVo'];
type StuckOpportunity = components['schemas']['StuckOpportunity'];
type CustomerVo = components['schemas']['CustomerVo'];

const BOARD_LIMIT = 200;

const { t } = useI18n();
const router = useRouter();
const queryClient = useQueryClient();
const searchText = ref('');
const keyword = ref('');
const dragging = ref<BoardCard | null>(null);
const savingId = ref<string | null>(null);
const createOpen = ref(false);
useQueryAction('create', () => (createOpen.value = true));
const canEdit = computed(() => hasPerm(PERMS.OPPORTUNITY_EDIT));

const boardKey = computed(() => ['crm-board', keyword.value] as const);
const boardQuery = useQuery({
  queryKey: boardKey,
  queryFn: ({ signal }) => {
    const params = new URLSearchParams({ page: '1', size: String(BOARD_LIMIT) });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    return http.get<PageResult<OpportunityVo>>(`/api/crm/opportunities?${params.toString()}`, signal);
  },
});
const stuckQuery = useQuery({
  queryKey: ['crm-board-stuck'],
  queryFn: ({ signal }) => http.get<StuckOpportunity[]>('/api/crm/opportunities/stuck?days=14', signal),
});
// 卡片只显示客户名；与列表页同口径一次取前 200 个客户做映射，取不到时显示 ID 前缀。
const customersQuery = useQuery({
  queryKey: ['crm-board-customers'],
  queryFn: ({ signal }) => http.get<PageResult<CustomerVo>>('/api/crm/customers?page=1&size=200', signal),
  staleTime: 60_000,
});

const cards = computed<BoardCard[]>(() => boardQuery.data.value?.data ?? []);
const truncated = computed(() => (boardQuery.data.value?.page.total ?? 0) > cards.value.length);
const columns = computed(() => groupByStage(cards.value));
const stuckIds = computed(() => new Set((stuckQuery.data.value ?? []).map((s) => s.opportunityId)));
const loading = computed(() => boardQuery.isFetching.value);
const openAmount = computed(() =>
  cards.value.filter((c) => c.stage !== 'won' && c.stage !== 'lost').reduce((sum, c) => sum + (c.amountCents ?? 0), 0),
);

watch(boardQuery.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('crm.loadFailed'));
});

function customerName(id: string): string {
  return customersQuery.data.value?.data.find((c) => c.id === id)?.name ?? id.slice(0, 8);
}

function reload(): void {
  void queryClient.invalidateQueries({ queryKey: ['crm-board'] });
  void queryClient.invalidateQueries({ queryKey: ['crm-board-stuck'] });
}

/** 有应用内历史时后退；直接打开/刷新看板时无可退页面，回到首页工作台。 */
function goBack(): void {
  if (window.history.state?.back) router.back();
  else void router.push({ name: 'home' });
}

/** 落卡：校验 → （终态）二次确认 → 乐观更新 → 提交；失败回滚并提示。 */
function onDrop(id: string, to: string): void {
  const card = cards.value.find((c) => c.id === id);
  dragging.value = null;
  if (!card || !canMove(card.stage, to) || savingId.value) return;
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
  const key = boardKey.value;
  const previous = queryClient.getQueryData<PageResult<OpportunityVo>>(key);
  if (previous) {
    queryClient.setQueryData(key, { ...previous, data: moveCard(previous.data, card.id, to) as OpportunityVo[] });
  }
  savingId.value = card.id;
  try {
    await http.patch<OpportunityVo>(`/api/crm/opportunities/${card.id}`, {
      stage: to,
      expectedVersion: card.version,
    });
    message.success(t('crmBoard.moved', { stage: stageLabel(to, t) }));
    if (to === 'won') promptContract(card);
  } catch (error) {
    if (previous) queryClient.setQueryData(key, previous);
    const conflict = error instanceof ApiError && error.status === 409;
    message.error(conflict ? t('crmBoard.conflict') : error instanceof ApiError ? error.message : t('crm.saveFailed'));
  } finally {
    savingId.value = null;
    reload();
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
