// 业务写入只失效相关投影；不清理其他插件、会话或无关数据。
import type { QueryClient } from '@tanstack/vue-query';

const reports = ['crm-dashboard', 'workbench-crm-summary'];
const related = ['crm-customer-detail', 'crm-relation', 'crm-relation-detail'];
const board = ['crm-board', 'crm-pipeline', 'workbench-crm-stuck', 'crm-opportunities', 'crm-opportunity-detail'];
const contracts = ['crm-contracts', 'crm-contract', 'crm-contract-payments', 'crm-payments', 'crm-opportunity-detail'];
const projections = {
  customer: [...reports, ...related, ...board, ...contracts, 'crm-customers', 'crm-contacts'],
  opportunity: [...reports, ...related, ...board],
  contract: [...reports, ...related, ...contracts],
  payment: [...reports, ...contracts, 'crm-customer-detail'],
  contact: ['crm-contacts', 'crm-customer-detail'],
};

/** 按实体类别同步已挂载视图，其余缓存下次进入再读取。 */
export function refreshCrm(client: QueryClient, kind: keyof typeof projections) {
  const keys = new Set<string>(projections[kind]);
  return client.invalidateQueries({ predicate: query => keys.has(String(query.queryKey[0])) });
}
