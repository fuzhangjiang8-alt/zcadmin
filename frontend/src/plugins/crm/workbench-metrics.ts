// =============================================================================
// CRM 工作台指标纯函数（便于 Node 单测）
// =============================================================================

/**
 * 计算环比变化百分比（四舍五入为整数）。
 *
 * @returns 上月为 0 时无法计算环比，返回 null（本月也为 0 时同样返回 null）
 */
export function monthOverMonth(current: number, previous: number): number | null {
  if (previous <= 0) return null;
  return Math.round(((current - previous) / previous) * 100);
}
