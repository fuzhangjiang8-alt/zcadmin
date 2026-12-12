// =============================================================================
// 租户域共享类型（锚定 OpenAPI 生成类型，避免与后端契约漂移）
// =============================================================================

import type { components } from '../../types/api';

/** 租户列表行。 */
export type TenantVo = components['schemas']['TenantVo'];

/** 租户详情汇总。 */
export type TenantSummary = components['schemas']['TenantSummaryVo'];

/** 用量快照点。 */
export type UsagePoint = components['schemas']['UsagePoint'];

/** 账单行。 */
export type TenantBillRow = components['schemas']['TenantBillRow'];

/** 本月账单预估。 */
export type TenantBill = components['schemas']['TenantBillVo'];

/** 催收记录。 */
export type BillCollection = components['schemas']['BillCollectionVo'];

/** 对账行。 */
export type ReconciliationRow = components['schemas']['ReconciliationRow'];

/** 存储用量文案。 */
export function storageText(tenant?: TenantVo | TenantSummary): string {
  if (!tenant) return '-';
  const used = (tenant.storageUsed / 1024 / 1024).toFixed(1);
  if (tenant.maxStorageBytes <= 0) return `${used} MB`;
  const max = (tenant.maxStorageBytes / 1024 / 1024).toFixed(0);
  return `${used}/${max} MB`;
}
