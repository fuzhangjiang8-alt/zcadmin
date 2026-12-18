// 菜单配置和当前会话导航使用不同投影，写入后必须同时刷新。
import type { QueryClient } from '@tanstack/vue-query';

/** 刷新管理页和导航缓存；返回两项刷新任务，供调用方等待后再允许排序。 */
export function refreshMenus(client: QueryClient) {
  return Promise.all(['menus-all', 'session-menus'].map(key => client.invalidateQueries({ queryKey: [key] })));
}
