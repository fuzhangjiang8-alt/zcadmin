// =============================================================================
// 审计配置域共享类型
// =============================================================================

/** 配置差异（导入预览 / 快照对比 / 回滚预览共用）。 */
export interface AuditConfigDiff {
  rulesAdded: string[];
  rulesRemoved: string[];
  rulesChanged: string[];
  subscriptionsAdded: string[];
  subscriptionsRemoved: string[];
  webhookChanged: boolean;
  subscriptionWebhookChanged: boolean;
}

/** 配置快照行。 */
export interface AuditSnapshotRow {
  id: string;
  createdAt: string;
  createdByName: string | null;
  name: string | null;
  note: string | null;
  bundle: unknown;
  sections: string | null;
  diffSummary: { rules: number; subscriptions: number } | null;
  diffDetail: unknown;
}


/** 通用审计读模型从 types/audit 再导出，保持既有导入路径兼容。 */
export type {
  AlertStats,
  AuditAlert,
  AuditLogVo,
  AuditStats,
  DeliveryStats,
} from '../../types/audit';

/** 分页结果。 */
export type { PageResult } from '../../types/page';
