// =============================================================================
// 审计日志与统计共享类型（通用组件 AuditLogTable 与审计视图共用，放在 types/
// 避免 components/ 反向依赖业务目录 features/）。
// =============================================================================

/** 审计日志行。 */
export interface AuditLogVo {
  id: string;
  userId: string | null;
  action: string;
  resourceType: string;
  resourceId: string | null;
  result: string;
  createdAt: string;
  detail: Record<string, unknown> | null;
  ip: string | null;
  userAgent: string | null;
}

/** 审计告警。 */
export interface AuditAlert {
  id: string;
  action: string;
  count: number;
  threshold: number;
  windowStart: string;
  notifyFailedAt: string | null;
  username: string | null;
}

/** 告警统计。 */
export interface AlertStats {
  total: number;
  unacked: number;
  acknowledged: number;
  avgAckMinutes: number;
  notifyFailed: number;
}

/** 投递统计。 */
export interface DeliveryStats {
  total: number;
  pending: number;
  sent: number;
  dead: number;
  avgAttempts: number;
  byUser: { username: string; total: number; sent: number; dead: number }[];
  byError: { error: string; count: number }[];
}

/** 审计统计。 */
export interface AuditStats {
  days: number;
  total: number;
  byAction: { action: string; count: number }[];
  byDay: { day: string; count: number }[];
}
