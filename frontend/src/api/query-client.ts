// 服务端状态共享实例：应用和会话清理必须操作同一缓存，防止退出后复用上一租户的数据。
import { MutationCache, QueryCache, QueryClient } from '@tanstack/vue-query';
import { ApiError } from './client';

/**
 * 401 统一处理回调，由入口（main.ts）在 router/session 就绪后注册：
 * 会话被服务端撤销时清身份与缓存并跳登录，避免各页面各自弹 401 toast。
 * 回调通过注册注入而不是在此 import session/router，避免模块循环依赖。
 */
let unauthorizedHandler: (() => void) | null = null;

/** 注册 401 处理（仅入口调用一次）。 */
export function setUnauthorizedHandler(handler: () => void): void {
  unauthorizedHandler = handler;
}

/** 查询/变更遇 401 时调用已注册处理；登录接口自身的 401 不走 vue-query，不受影响。 */
function handleError(error: unknown): void {
  if (error instanceof ApiError && error.status === 401) {
    unauthorizedHandler?.();
  }
}

/** 统一请求缓存；退出或切换账号时 clear 会取消在途查询并清除查询与 mutation 状态。 */
export const queryClient = new QueryClient({
  queryCache: new QueryCache({ onError: handleError }),
  mutationCache: new MutationCache({ onError: handleError }),
  defaultOptions: {
    queries: { staleTime: 30_000, refetchOnWindowFocus: false, retry: 1 },
  },
});
