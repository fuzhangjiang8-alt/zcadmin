// =============================================================================
// 侧边栏菜单的纯数据工具
//
// 职责：菜单树的类型定义、拍平、以及「当前路由落在哪个菜单节点」的解析。
// 边界：不触碰 DOM、不发请求、不含图标映射（见同目录 menu-icons.ts）。
// 关键约束：菜单是后端下发且已按权限过滤的，这里只做只读解析，不构造、不过滤。
// =============================================================================

/** 后端 `/api/system/menus` 返回的菜单节点。 */
export interface MenuNode {
  id: string;
  title: string;
  path: string;
  icon: string | null;
  children: MenuNode[];
}

/** 一次菜单命中的结果。 */
export interface MenuHit {
  /** 命中的菜单节点。 */
  node: MenuNode;
  /** 从根到该节点父级的祖先链，用于展开父级菜单与面包屑。 */
  ancestors: MenuNode[];
}

/** 路径是否命中：全等，或当前路由在该路径之下（详情页）。根路径 `/` 只认全等。 */
function isMatch(menuPath: string, currentPath: string): boolean {
  if (menuPath === currentPath) return true;
  return menuPath !== '/' && currentPath.startsWith(`${menuPath}/`);
}

/**
 * 找出与当前路由最匹配的菜单节点。
 *
 * 详情页（如 `/crm/customers/:id`）本身不在菜单里，用「最长路径前缀」归到所属列表页，
 * 避免进入详情后侧栏高亮与面包屑突然消失。匹配不到时返回 null，由调用方决定降级方式。
 */
export function findMenuHit(nodes: MenuNode[], currentPath: string): MenuHit | null {
  let best: MenuHit | null = null;
  const visit = (items: MenuNode[], ancestors: MenuNode[]): void => {
    for (const node of items) {
      if (isMatch(node.path, currentPath) && (best === null || node.path.length > best.node.path.length)) {
        best = { node, ancestors };
      }
      if (node.children.length > 0) {
        visit(node.children, [...ancestors, node]);
      }
    }
  };
  visit(nodes, []);
  return best;
}
