// 只索引当前会话下发的叶子菜单。别名用于本地匹配，不创建路由，也不推断权限。
import type { MenuNode } from '../../components/layout/menu';

/** 快捷导航的一项；create 只打开表单，不发起写请求。 */
export interface Destination {
  title: string;
  path: string;
  icon: string | null;
  parent: string;
  create?: boolean;
}

const groups = [['users', 'roles', 'depts', 'posts', 'sessions'], ['menus', 'dicts', 'configs', 'notices'],
  ['security', 'audit', 'sessions', 'ops'], ['files', 'exports'], ['tenants', 'users', 'audit']];

/** 展平菜单并保留完整层级，便于区分重名页面。 */
export function menuPages(nodes: MenuNode[], parent = ''): Destination[] {
  return nodes.flatMap(({ path, title, icon, children }) => children.length
    ? menuPages(children, parent ? parent + ' / ' + title : title)
    : [{ path, title, icon, parent }]);
}

/** 同一业务场景的目标路径，仅作为已授权菜单的排序依据。 */
export function relatedPaths(path: string) {
  const paths = groups.filter(group => group.some(key => path === '/system/' + key))
    .flatMap(group => group.map(key => '/system/' + key));
  return [...new Set(paths)].filter(p => p !== path);
}
