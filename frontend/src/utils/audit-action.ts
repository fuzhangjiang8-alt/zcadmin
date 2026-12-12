// =============================================================================
// 审计动作码可读化（纯函数，便于单测）
//
// 动作码格式统一为 `域.实体[.子实体].动作`（如 crm.customer.create、
// system.dict.item.update），逐个维护 96+ 条中文映射容易漂移。这里按段组合：
// 实体词表 + 动作词表 → 「客户 · 新建」；任何一段未收录即回落原码，保证不丢信息。
// 原码仍作为检索条件与 tooltip 展示，本模块只影响列表可读性。
// =============================================================================

/** 组合标签所需的词表（由调用方从 i18n 取得，保持纯函数可测）。 */
export interface ActionVocab {
  entities: Record<string, string>;
  verbs: Record<string, string>;
  /** 整码特例（无法按段组合的动作，如 auth.login.success）。 */
  exact: Record<string, string>;
}

/** 动作码 → 可读标签；无法完整翻译时返回原码。 */
export function actionLabel(code: string, vocab: ActionVocab): string {
  if (vocab.exact[code]) return vocab.exact[code];
  const parts = code.split('.');
  if (parts.length < 3) return code;
  // 去掉首段（域）与末段（动作），中间整体作为实体键（dict.item / tenant.bill 等多段实体）。
  const entity = vocab.entities[parts.slice(1, -1).join('.')];
  const verb = vocab.verbs[parts[parts.length - 1]];
  return entity && verb ? `${entity} · ${verb}` : code;
}
