// =============================================================================
// CRM 展示格式化（纯函数，便于复用与单测）
// =============================================================================

/** 金额（分）→ 人民币展示。 */
export function formatAmount(cents: number): string {
  return `¥${(cents / 100).toLocaleString('zh-CN', { minimumFractionDigits: 2 })}`;
}

/** 商机阶段枚举 → i18n 键；未知阶段原样返回（便于发现后端新增枚举）。 */
const STAGE_KEYS: Record<string, string> = {
  initial: 'crm.stageInitial',
  proposal: 'crm.stageProposal',
  negotiation: 'crm.stageNegotiation',
  won: 'crm.stageWon',
  lost: 'crm.stageLost',
};

/** 商机阶段展示文案：t 为 vue-i18n 的 t 函数（保持纯函数可测）。 */
export function stageLabel(stage: string, t: (key: string) => string): string {
  const key = STAGE_KEYS[stage];
  return key ? t(key) : stage;
}
