// =============================================================================
// 商机看板纯逻辑（无 Vue / 网络依赖，便于 Node 单测）
//
// 职责：阶段列定义、按阶段分组与汇总、拖拽落点是否允许、停滞判定。
// 边界：不发请求、不持有状态；阶段合法性的最终裁决在后端
//       （business_values::validate_opportunity_stage），这里只做交互层预判。
// 关键约束：阶段值必须与后端 OPPORTUNITY_STAGES 一致；未知阶段归入「其他」不丢卡片。
// =============================================================================

/** 看板上的一张商机卡片（字段取自 OpportunityVo）。 */
export interface BoardCard {
  id: string;
  customerId: string;
  customerName?: string | null;
  isStuck?: boolean | null;
  name: string;
  amountCents?: number | null;
  stage: string;
  expectedClose?: string | null;
  version: number;
}

/** 看板列。 */
export interface BoardColumn {
  stage: string;
  cards: BoardCard[];
  /** 本列金额合计（分）。 */
  amountCents: number;
}

/** 与后端一致的阶段顺序；won/lost 为终态。 */
export const BOARD_STAGES = ['initial', 'proposal', 'negotiation', 'won', 'lost'] as const;

/** 终态阶段：卡片已结束，不参与停滞判定。 */
const CLOSED_STAGES = new Set<string>(['won', 'lost']);

/** 阶段对应的主题色（与漏斗图保持一致）。 */
export const STAGE_COLORS: Record<string, string> = {
  initial: '#94a3b8',
  proposal: '#2563eb',
  negotiation: '#d97706',
  won: '#16a34a',
  lost: '#dc2626',
};

/**
 * 按阶段分组并计算每列金额合计。
 *
 * @param cards 当前可见的商机
 * @returns 按 BOARD_STAGES 顺序的列；未知阶段的卡片追加到末尾同名列，避免静默丢失
 */
export function groupByStage(cards: BoardCard[]): BoardColumn[] {
  const columns = new Map<string, BoardColumn>();
  for (const stage of BOARD_STAGES) columns.set(stage, { stage, cards: [], amountCents: 0 });
  for (const card of cards) {
    let column = columns.get(card.stage);
    if (!column) {
      column = { stage: card.stage, cards: [], amountCents: 0 };
      columns.set(card.stage, column);
    }
    column.cards.push(card);
    column.amountCents += card.amountCents ?? 0;
  }
  return [...columns.values()];
}

/**
 * 判断卡片能否拖入目标列。
 *
 * 规则：同列不算移动；目标必须是已知阶段。终态之间（赢单↔输单）及从终态拖回进行中
 * 允许（后端未限制，属业务纠错），但调用方应对「离开终态」做二次确认。
 */
export function canMove(from: string, to: string): boolean {
  if (from === to) return false;
  return (BOARD_STAGES as readonly string[]).includes(to);
}

/** 移动是否需要二次确认：进入或离开终态都会影响赢单统计与合同流程。 */
export function needsConfirm(from: string, to: string): boolean {
  return CLOSED_STAGES.has(from) || CLOSED_STAGES.has(to);
}

/**
 * 乐观移动：返回卡片已换列的新数组（不修改入参），用于请求返回前先更新界面。
 * 找不到卡片时原样返回。
 */
export function moveCard(cards: BoardCard[], id: string, to: string): BoardCard[] {
  return cards.map((card) => (card.id === id ? { ...card, stage: to } : card));
}

/** 进行中且出现在后端停滞列表里的商机视为停滞。 */
export function isStuck(card: BoardCard, stuckIds: ReadonlySet<string>): boolean {
  return !CLOSED_STAGES.has(card.stage) && stuckIds.has(card.id);
}
