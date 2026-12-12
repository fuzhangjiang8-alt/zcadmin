// =============================================================================
// useAuditActionLabel：审计动作码 → 当前语言的可读标签
//
// 词表维护在 i18n 的 auditAction 命名空间（entities / verbs / exact），
// 组合逻辑在 utils/audit-action.ts（纯函数，有单测）。语言切换时自动重算。
// =============================================================================

import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { actionLabel, type ActionVocab } from '../utils/audit-action';

/** 返回 label(code)：未收录的动作码原样返回，调用方应把原码放在 tooltip/title 中。 */
export function useAuditActionLabel() {
  const { tm, rt } = useI18n();

  /** tm 返回的是编译后的消息对象，逐项用 rt 求值为纯字符串。 */
  function section(path: string): Record<string, string> {
    const raw = tm(path) as Record<string, unknown>;
    return Object.fromEntries(
      Object.entries(raw).map(([k, v]) => [k, typeof v === 'string' ? v : rt(v as Parameters<typeof rt>[0])]),
    );
  }

  const vocab = computed<ActionVocab>(() => ({
    entities: section('auditAction.entities'),
    verbs: section('auditAction.verbs'),
    exact: section('auditAction.exact'),
  }));

  function label(code: string): string {
    return actionLabel(code, vocab.value);
  }

  /**
   * 资源类型（多为表名，如 sys_user / sys_dict_item / customer）→ 可读名称。
   * 去掉 sys_ 前缀后先整体查实体词表，再尝试把下划线换成点（dict_item → dict.item）；均未命中返回原值。
   */
  function resourceLabel(resourceType: string): string {
    const base = resourceType.replace(/^sys_/, '');
    const entities = vocab.value.entities;
    return entities[base] ?? entities[base.replace(/_/g, '.')] ?? resourceType;
  }

  /** detail 字段名词表（审计摘要用）。 */
  const fieldLabels = computed(() => section('auditAction.fields'));

  return { label, resourceLabel, fieldLabels };
}
