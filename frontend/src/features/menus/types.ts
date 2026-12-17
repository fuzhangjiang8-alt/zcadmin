// =============================================================================
// 菜单管理共享类型（列表行与树节点）
// =============================================================================

/** 后端返回的菜单平铺行。 */
export interface MenuRow {
  id: string;
  parentId: string | null;
  title: string;
  path: string;
  icon: string | null;
  perm: string | null;
  sort: number;
  visible: boolean;
}

/** 前端组装的菜单树节点。 */
export interface MenuNode extends MenuRow {
  children: MenuNode[];
}
