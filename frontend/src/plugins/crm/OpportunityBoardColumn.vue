<template>
  <section
    class="column"
    :class="{ 'drop-active': dropActive, over: isOver && dropActive }"
    role="listitem"
    :aria-label="label"
    @dragover.prevent="onDragOver"
    @dragleave="isOver = false"
    @drop.prevent="onDrop"
  >
    <header class="column-head" :style="{ '--stage': color }">
      <span class="dot" />
      <span class="stage">{{ label }}</span>
      <span class="count">{{ summary.count }}</span>
      <span class="amount">{{ formatAmount(summary.amountCents) }}</span>
    </header>

    <div class="cards">
      <a-skeleton v-if="query.isLoading.value" active />
      <a-alert v-else-if="query.isError.value" type="error" :message="t('common.loadError')">
        <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
      </a-alert>
      <a-empty v-else-if="!cards.length" :image="simpleImage" :description="t('crmBoard.emptyColumn')" />
      <article
        v-for="card in cards"
        :key="card.id"
        class="card"
        :class="{ stuck: card.isStuck, saving: pending?.card.id === card.id }"
        :draggable="draggable"
        tabindex="0"
        @dragstart="onDragStart($event, card)"
        @dragend="emit('drag-end')"
        @keydown.enter="emit('detail', card)"
      >
        <router-link class="card-name" :to="{ name: 'crm-opportunity-detail', params: { id: card.id } }">
          {{ card.name }}
        </router-link>
        <div class="card-customer">{{ card.customerName ?? '—' }}</div>
        <div class="card-foot">
          <span class="card-amount">{{ card.amountCents == null ? '-' : formatAmount(card.amountCents) }}</span>
          <div class="card-foot-right">
            <a-tag v-if="card.isStuck" color="red" class="stuck-tag">{{ t('crmBoard.stuck') }}</a-tag>
            <span v-else-if="card.expectedClose" class="card-date">{{ card.expectedClose.slice(0, 10) }}</span>
            <a-tooltip :title="t('common.detail')">
              <a-button
                type="text"
                size="small"
                class="detail-action"
                :aria-label="t('common.detail')"
                @click.stop="emit('detail', card)"
                @mousedown.stop
              >
                <EyeOutlined />
              </a-button>
            </a-tooltip>
          </div>
        </div>
        <a-select v-if="draggable" size="small" :aria-label="t('crm.moveStage')" :placeholder="t('crm.moveStage')"
          :value="undefined" style="width: 100%" @keydown.stop @change="(stage: unknown) => emit('move', card, String(stage))">
          <a-select-option v-for="s in BOARD_STAGES.filter(s => s !== card.stage)" :key="s" :value="s">{{ stageLabel(s, t) }}</a-select-option>
        </a-select>
      </article>
      <a-button v-if="summary.count && query.hasNextPage.value" :loading="query.isFetchingNextPage.value" :disabled="query.isFetching.value" @click="query.fetchNextPage()">{{ t('common.loadMore') }}</a-button>
    </div>
  </section>
</template>

<script setup lang="ts">
// =============================================================================
// 商机看板的一列：列头汇总 + 卡片 + 原生 HTML5 拖放落点
//
// 职责：单列独立分页与交互事件；父组件统一执行写请求和乐观回滚。
// 关键约束：拖拽只在有编辑权限时开启（draggable=false 时卡片仍可点击进入详情）；
//          dataTransfer 只传商机 id，避免把业务数据放进跨窗口可读的拖放载荷。
// =============================================================================

import { computed, ref } from 'vue';
import { useInfiniteQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';
import type { PageResult } from '../../types/page';
import type { components } from '../../types/api';
import { useI18n } from 'vue-i18n';
import { EyeOutlined } from '@ant-design/icons-vue';
import { Empty } from 'ant-design-vue';
import { formatAmount, stageLabel } from './format';
import { BOARD_STAGES } from './board';
import type { BoardCard } from './board';

const props = defineProps<{
  summary: components['schemas']['StageStat'];
  keyword: string;
  pending: { card: BoardCard; to: string; keyword: string } | null;
  label: string;
  color: string;
  draggable: boolean;
  dropActive: boolean;
}>();
const emit = defineEmits<{
  (event: 'move', card: BoardCard, stage: string): void;
  (event: 'drop-card', id: string): void;
  (event: 'drag-start', card: BoardCard): void;
  (event: 'drag-end'): void;
  (event: 'detail', card: BoardCard): void;
}>();

const { t } = useI18n();
const query = useInfiniteQuery({
  queryKey: computed(() => ['crm-board', 'column', props.summary.stage, props.keyword] as const),
  initialPageParam: 1,
  enabled: computed(() => props.summary.count > 0),
  queryFn: ({ queryKey: [, , stage, keyword], pageParam, signal }) => {
    const params = new URLSearchParams({ stage, keyword, page: String(pageParam), size: '20' });
    return http.get<PageResult<BoardCard>>('/api/crm/opportunities?' + params, signal);
  },
  getNextPageParam: last => last.page.hasNext ? last.page.page + 1 : undefined,
});
// 只在当前关键字下叠加待提交卡片；不改共享分页缓存，失败时移除叠加即可。
const cards = computed(() => {
  const pages = props.summary.count ? query.data.value?.pages ?? [] : [];
  const items = new Map(pages.flatMap(p => p.data).map(c => [c.id, c]));
  const move = props.pending;
  if (move && move.keyword === props.keyword) {
    items.delete(move.card.id);
    if (move.to === props.summary.stage) return [{ ...move.card, stage: move.to, isStuck: false }, ...items.values()];
  }
  return [...items.values()];
});
const isOver = ref(false);
const simpleImage = Empty.PRESENTED_IMAGE_SIMPLE;
const MIME = 'application/x-zcadmin-opportunity';

function onDragStart(event: DragEvent, card: BoardCard): void {
  event.dataTransfer?.setData(MIME, card.id);
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
  emit('drag-start', card);
}

function onDragOver(event: DragEvent): void {
  isOver.value = true;
  if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
}

function onDrop(event: DragEvent): void {
  isOver.value = false;
  const id = event.dataTransfer?.getData(MIME);
  if (id) emit('drop-card', id);
}

</script>

<style scoped>
.column {
  display: flex;
  flex-direction: column;
  min-height: 420px;
  border-radius: var(--ad-radius-md);
  background: var(--ad-color-bg);
  border: 1px dashed transparent;
  transition: border-color 0.15s ease, background 0.15s ease;
}
.column.drop-active { border-color: var(--ad-border-strong); }
.column.over { border-color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }

.column-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 12px;
  border-bottom: 2px solid var(--stage);
  font-size: 13px;
}
.dot { width: 8px; height: 8px; border-radius: 50%; background: var(--stage); }
.stage { font-weight: 600; color: var(--ad-color-text); }
.count { color: var(--ad-color-text-tertiary); }
.amount { margin-left: auto; font-weight: 600; color: var(--ad-color-text-secondary); }

.cards { display: flex; flex-direction: column; gap: 8px; padding: 10px; overflow-y: auto; max-height: 64vh; }

.card {
  padding: 10px 12px;
  border-radius: var(--ad-radius-sm);
  background: var(--ad-color-surface);
  border: 1px solid var(--ad-border);
  box-shadow: var(--ad-shadow-card);
  cursor: grab;
  transition: transform 0.15s ease, box-shadow 0.15s ease;
}
.card:hover { transform: translateY(-1px); box-shadow: var(--ad-shadow-hover); }
.card:focus-visible { outline: 2px solid var(--ad-color-primary); outline-offset: 1px; }
.card[draggable='false'] { cursor: default; }
.card.stuck { border-left: 3px solid #dc2626; }
.card.saving { opacity: 0.55; }

.card-name { display: block; font-weight: 600; color: var(--ad-color-text); }
.card-customer { margin-top: 2px; font-size: 12px; color: var(--ad-color-text-secondary); }
.card-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 8px; font-size: 12px; }
.card-foot-right { display: flex; align-items: center; gap: 6px; min-width: 0; }
.detail-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 28px;
  height: 28px;
  padding: 0;
  border: 1px solid var(--ad-border);
  border-radius: 8px;
  color: var(--ad-color-primary);
  background: var(--ad-color-primary-soft);
  transition: color 0.15s ease, border-color 0.15s ease, background 0.15s ease;
}
.detail-action:hover { color: var(--ad-color-primary-deep); border-color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }
.card-amount { font-weight: 600; color: var(--ad-color-text); }
.card-date { color: var(--ad-color-text-tertiary); white-space: nowrap; }
.stuck-tag { margin: 0; }
</style>
