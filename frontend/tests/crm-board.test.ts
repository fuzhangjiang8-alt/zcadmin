// =============================================================================
// 商机看板纯逻辑测试
// =============================================================================

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { canMove, groupByStage, isStuck, moveCard, needsConfirm } from '../src/plugins/crm/board.ts';
import type { BoardCard } from '../src/plugins/crm/board.ts';

function card(id: string, stage: string, amountCents: number | null = 100): BoardCard {
  return { id, customerId: 'c', name: id, amountCents, stage, version: 0 };
}

test('按阶段分组并汇总金额，列顺序固定且空列保留', () => {
  const columns = groupByStage([card('a', 'proposal', 300), card('b', 'proposal', null), card('c', 'won', 50)]);
  assert.deepEqual(columns.map((c) => c.stage), ['initial', 'proposal', 'negotiation', 'won', 'lost']);
  assert.equal(columns[1].cards.length, 2);
  assert.equal(columns[1].amountCents, 300);
  assert.equal(columns[0].cards.length, 0);
});

test('未知阶段不丢卡片，追加到末尾', () => {
  const columns = groupByStage([card('x', 'mystery')]);
  assert.equal(columns.at(-1)?.stage, 'mystery');
  assert.equal(columns.at(-1)?.cards[0].id, 'x');
});

test('拖拽落点规则：同列与未知阶段不允许，终态进出需确认', () => {
  assert.equal(canMove('initial', 'initial'), false);
  assert.equal(canMove('initial', 'bogus'), false);
  assert.equal(canMove('initial', 'proposal'), true);
  assert.equal(needsConfirm('initial', 'proposal'), false);
  assert.equal(needsConfirm('negotiation', 'won'), true);
  assert.equal(needsConfirm('won', 'negotiation'), true);
});

test('乐观移动返回新数组且不改入参', () => {
  const before = [card('a', 'initial'), card('b', 'initial')];
  const after = moveCard(before, 'a', 'proposal');
  assert.equal(after[0].stage, 'proposal');
  assert.equal(before[0].stage, 'initial');
  assert.equal(after[1], before[1]);
});

test('停滞判定只针对进行中阶段', () => {
  const stuck = new Set(['a', 'b']);
  assert.equal(isStuck(card('a', 'negotiation'), stuck), true);
  assert.equal(isStuck(card('b', 'won'), stuck), false);
  assert.equal(isStuck(card('c', 'initial'), stuck), false);
});
