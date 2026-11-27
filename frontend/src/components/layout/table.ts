// =============================================================================
// 列表页的表格与分页约定
//
// 职责：把「所有列表页都该一样的表格行为」集中成常量与工厂函数。
// 边界：只管展示层配置，不请求数据、不保存分页状态（页码仍由页面自己持有）。
//
// 关键约束：
//   - 表格一律允许横向滚动：列宽是页面按业务定好的，宁可滚动也不要把列压扁换行；
//   - 分页分两种：服务端分页（总条数来自接口）与客户端分页（一次取全），
//     不要给客户端列表套服务端分页参数，否则总数永远是当前页条数。
// =============================================================================

import type { TablePaginationConfig } from 'ant-design-vue';

/** 所有列表页共用的表格属性：中等行高 + 窄屏横向滚动。 */
export const TABLE_PROPS = {
  size: 'middle',
  scroll: { x: 'max-content' },
} as const;

/** 服务端分页参数。 */
export interface ServerPaging {
  page: number;
  size: number;
  total: number;
  /** 页码或每页条数变化。 */
  onChange: (page: number, size: number) => void;
  /** 总数文案，由页面用 i18n 提供（如「共 {n} 条」）。 */
  totalText: (total: number) => string;
}

/**
 * 构造服务端分页配置。
 *
 * 统一开启 pageSize 切换与总数展示：之前各页有的开有的不开，
 * 同一个后台里翻页行为不一致，用户会误以为列表少了数据。
 */
export function serverPagination(paging: ServerPaging): TablePaginationConfig {
  return {
    current: paging.page,
    pageSize: paging.size,
    total: paging.total,
    showSizeChanger: true,
    showTotal: (total: number) => paging.totalText(total),
    onChange: (page: number, size: number) => paging.onChange(page, size),
  };
}

/**
 * 构造客户端分页配置（数据一次取全）。
 *
 * `hideOnSinglePage` 让短列表不出现一条无意义的分页条；
 * 超过一页时仍然可切换每页条数，和别的列表保持一致。
 */
export function localPagination(pageSize = 20): TablePaginationConfig {
  return {
    pageSize,
    showSizeChanger: true,
    hideOnSinglePage: true,
  };
}

/** 表格行内「更多」下拉里的一项。 */
export interface RowAction {
  /** 事件回调用的稳定标识。 */
  key: string;
  /** 展示文案，由页面传入 i18n 结果。 */
  label: string;
  /** 需要的权限点；不填表示不需要额外权限（组件内部按当前身份过滤）。 */
  perm?: string;
  /** 当前行不适用时置灰而不是隐藏，避免列宽跳动。 */
  disabled?: boolean;
}
