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
      <span class="count">{{ column.cards.length }}</span>
      <span class="amount">{{ formatAmount(column.amountCents) }}</span>
    </header>

    <div class="cards">
      <a-empty v-if="column.cards.length === 0" :image="simpleImage" :description="t('crmBoard.emptyColumn')" />
      <article
        v-for="card in column.cards"
        :key="card.id"
        class="card"
        :class="{ stuck: isStuck(card, stuckIds), saving: savingId === card.id }"
        :draggable="draggable && savingId !== card.id"
        tabindex="0"
        @dragstart="onDragStart($event, card)"
        @dragend="emit('drag-end')"
        @keydown.enter="openDetail(card.id)"
      >
        <router-link class="card-name" :to="{ name: 'crm-opportunity-detail', params: { id: card.id } }">
          {{ card.name }}
        </router-link>
        <div class="card-customer">{{ customerName(card.customerId) }}</div>
        <div class="card-foot">
          <span class="card-amount">{{ card.amountCents == null ? '-' : formatAmount(card.amountCents) }}</span>
          <a-tag v-if="isStuck(card, stuckIds)" color="red" class="stuck-tag">{{ t('crmBoard.stuck') }}</a-tag>
          <span v-else-if="card.expectedClose" class="card-date">{{ card.expectedClose.slice(0, 10) }}</span>
        </div>
      </article>
    </div>
  </section>
</template>

<script setup lang="ts">
// =============================================================================
// 商机看板的一列：列头汇总 + 卡片 + 原生 HTML5 拖放落点
//
// 职责：展示、拖拽事件转发；不发请求、不改数据（由 OpportunityBoardView 统一提交与回滚）。
// 关键约束：拖拽只在有编辑权限时开启（draggable=false 时卡片仍可点击进入详情）；
//          dataTransfer 只传商机 id，避免把业务数据放进跨窗口可读的拖放载荷。
// =============================================================================

import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { Empty } from 'ant-design-vue';
import { formatAmount } from './format';
import { isStuck } from './board';
import type { BoardCard, BoardColumn } from './board';

defineProps<{
  column: BoardColumn;
  label: string;
  color: string;
  stuckIds: ReadonlySet<string>;
  customerName: (id: string) => string;
  draggable: boolean;
  dropActive: boolean;
  savingId: string | null;
}>();
const emit = defineEmits<{
  (event: 'drop-card', id: string): void;
  (event: 'drag-start', card: BoardCard): void;
  (event: 'drag-end'): void;
}>();

const { t } = useI18n();
const router = useRouter();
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

function openDetail(id: string): void {
  void router.push({ name: 'crm-opportunity-detail', params: { id } });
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
.card-foot { display: flex; align-items: center; justify-content: space-between; margin-top: 8px; font-size: 12px; }
.card-amount { font-weight: 600; color: var(--ad-color-text); }
.card-date { color: var(--ad-color-text-tertiary); }
.stuck-tag { margin: 0; }
</style>
