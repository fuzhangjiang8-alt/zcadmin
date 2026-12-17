// =============================================================================
// 前端插件契约
//
// 一个前端插件 = 一个 id + 一组路由 + （可选）工作台卡片。路由的 path 是相对布局的
// （不带前导 /），与后端菜单里的 path 去掉前缀后一一对应。
//
// 为什么先做"注册表"而不是 pnpm 包：
//   独立包需要处理依赖版本、构建产物、类型共享，成本高；
//   注册表已经实现"新增插件只改一个目录 + 一行注册"的核心目标，
//   等真的需要独立发版/懒加载时再拆包，迁移成本很低。
//
// 工作台卡片（ADR-0017）：首页属于内核，不得反向 import 插件组件；插件通过 widgets
// 声明卡片，首页只按权限与后端启用状态排列，插件被禁用/裁剪时卡片自动消失。
// =============================================================================

import type { Component } from 'vue';
import type { RouteRecordRaw } from 'vue-router';

/** 工作台卡片声明。 */
export interface WorkbenchWidget {
  /** 卡片唯一 key（建议 `{pluginId}-{name}`）。 */
  key: string;
  /** 查看该卡片所需权限点；不满足时首页不渲染（后端接口仍独立鉴权）。 */
  perm: string;
  /** 排序号，小的在前。 */
  order: number;
  /** 栅格宽度：`full` 占整行，`half` 在宽屏下占半行。 */
  span: 'full' | 'half';
  /** 卡片组件（建议懒加载，避免首页首屏拉取全部插件代码）。 */
  component: () => Promise<Component | { default: Component }>;
}

/** 工作台快捷操作：跳转到插件页面（可带 query 触发页面内动作）。 */
export interface WorkbenchAction {
  key: string;
  /** i18n 键。 */
  labelKey: string;
  perm: string;
  /** 目标路由名与 query。 */
  to: { name: string; query?: Record<string, string> };
}

/** 前端插件定义。 */
export interface FrontendPlugin {
  /** 插件 id，需与后端插件 id 一致（crm / demo / ...）。 */
  id: string;
  /** 该插件贡献的路由（挂在 LayoutView 下）。 */
  routes: RouteRecordRaw[];
  /** 可选：贡献到首页「我的工作台」的卡片。 */
  widgets?: WorkbenchWidget[];
  /** 可选：贡献到首页的快捷操作。 */
  actions?: WorkbenchAction[];
}
