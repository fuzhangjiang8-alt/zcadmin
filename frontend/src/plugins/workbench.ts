// =============================================================================
// 工作台装配纯逻辑（无 Vue 依赖，便于 Node 单测）
//
// 职责：从前端插件注册表中挑出「当前用户可见」的工作台卡片与快捷操作。
// 边界：只做过滤与排序；权限判定函数与后端启用插件列表由调用方注入。
// 关键约束：插件未在后端启用（DISABLED_PLUGINS 或编译裁剪）时，其卡片一律不显示，
//          避免首页请求一个不存在的 /api/{plugin} 接口而报错。
// =============================================================================

import type { FrontendPlugin, WorkbenchAction, WorkbenchWidget } from './types';

/** 带所属插件 id 的卡片。 */
export type ResolvedWidget = WorkbenchWidget & { pluginId: string };

/**
 * 计算可见卡片。
 *
 * @param plugins 前端插件注册表
 * @param enabledIds 后端已启用插件 id（来自 /api/system/plugins）
 * @param hasPerm 当前用户权限判定
 * @returns 按 order、key 排序的卡片
 */
export function visibleWidgets(
  plugins: FrontendPlugin[],
  enabledIds: ReadonlySet<string>,
  hasPerm: (code: string) => boolean,
): ResolvedWidget[] {
  return plugins
    .filter((plugin) => enabledIds.has(plugin.id))
    .flatMap((plugin) => (plugin.widgets ?? []).map((w) => ({ ...w, pluginId: plugin.id })))
    .filter((widget) => hasPerm(widget.perm))
    // flatMap/filter 已生成新数组，原地排序不影响注册表；tsconfig lib 为 ES2022，未用 toSorted。
    .sort((a, b) => a.order - b.order || a.key.localeCompare(b.key));
}

/** 计算可见快捷操作（规则同卡片，保持插件注册顺序）。 */
export function visibleActions(
  plugins: FrontendPlugin[],
  enabledIds: ReadonlySet<string>,
  hasPerm: (code: string) => boolean,
): WorkbenchAction[] {
  return plugins
    .filter((plugin) => enabledIds.has(plugin.id))
    .flatMap(plugin => (plugin.actions ?? []).filter(action => {
      // 新建权限与落地页的列表权限独立，不能展示跳转后立即被路由守卫拦截的动作。
      const target = plugin.routes.find(route => route.name === action.to.name);
      const routePerm = target?.meta?.perm;
      return hasPerm(action.perm) && (typeof routePerm !== 'string' || hasPerm(routePerm));
    }));
}
