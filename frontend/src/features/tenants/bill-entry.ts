// 账单交互的金额边界和幂等编号。金额均为整数分，仅提供前端提示，后端仍按锁内余额校验。
import type { TenantBillRow } from './types';

/** 区分收款和退款，按实际净额限制可提交金额。 */
export function entryLimit(bill: Pick<TenantBillRow, 'totalCents' | 'paidCents'>, refund: boolean): number {
  const { paidCents, totalCents } = bill;
  if (!Number.isSafeInteger(totalCents) || !Number.isSafeInteger(paidCents) || paidCents < 0 || paidCents > totalCents) return 0;
  return refund ? paidCents : totalCents - paidCents;
}

/** 新打开一次表单才创建请求编号，响应丢失后在当前表单内重试使用原值。兼容内网 HTTP。 */
export function newEntryId(): string {
  if (crypto.randomUUID) return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const hex = Array.from(bytes, n => n.toString(16).padStart(2, '0')).join('');
  return [hex.slice(0, 8), hex.slice(8, 12), hex.slice(12, 16), hex.slice(16, 20), hex.slice(20)].join('-');
}
