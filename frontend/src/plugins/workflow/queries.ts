// 审批中心和工作台共享流程步骤及写后刷新，避免一个入口操作后另一入口显示旧状态。
import type { QueryClient } from '@tanstack/vue-query';

/** 按单据隔离步骤；两个弹窗读取相同的服务端结果。 */
export const stepKey = (id: string) => ['workflow-steps', id] as const;

/** 发起、决议、转交或加签后同步列表、统计与待办；仅失效当前单据的步骤。 */
export function refreshWorkflow(client: QueryClient, id?: string) {
  const keys: (readonly string[])[] = [['workflow-requests'], ['workflow-stats'], ['workbench-workflow-todo']];
  if (id) keys.push(stepKey(id));
  return Promise.all(keys.map(queryKey => client.invalidateQueries({ queryKey })));
}
