// =============================================================================
// 侧边栏菜单图标映射
//
// 职责：把后端 `sys_menu.icon` 里的字符串 key 解析成 Ant Design Vue 图标组件。
//
// 边界：
//   - 只管「key/path → 组件」，不涉及菜单结构、权限、排序与导航；
//   - 不引入新的图标库：图标来自 ant-design-vue 已依赖的 @ant-design/icons-vue。
//
// 关键约束：
//   - 后端存的是图标 key（如 `home` / `team`），不是组件名；同一 key 前后端都有引用，
//     因此这里只做「未知 key 静默降级」，不能抛错让整个菜单渲染失败；
//   - 解析顺序：icon key → 路径 → 默认图标。菜单行常常没配 icon（历史数据、手工新增），
//     路径兜底保证任何页面都有图标，不会出现空位错行；
//   - 新增图标只需在 ICON_BY_KEY / ICON_BY_PATH 各补一行。
// =============================================================================

import type { Component } from 'vue';
import {
  AccountBookOutlined,
  ApartmentOutlined,
  ApiOutlined,
  AppstoreOutlined,
  AuditOutlined,
  BankOutlined,
  BookOutlined,
  ClusterOutlined,
  ContactsOutlined,
  ControlOutlined,
  DashboardOutlined,
  DesktopOutlined,
  ExportOutlined,
  FileTextOutlined,
  FolderOpenOutlined,
  FunnelPlotOutlined,
  HomeOutlined,
  IdcardOutlined,
  MenuUnfoldOutlined,
  MessageOutlined,
  MonitorOutlined,
  NodeIndexOutlined,
  NotificationOutlined,
  PartitionOutlined,
  PayCircleOutlined,
  PieChartOutlined,
  ProjectOutlined,
  RobotOutlined,
  SafetyCertificateOutlined,
  SettingOutlined,
  ShopOutlined,
  SolutionOutlined,
  TeamOutlined,
} from '@ant-design/icons-vue';

/** 后端 `sys_menu.icon` 使用的 key → 图标组件。 */
const ICON_BY_KEY: Record<string, Component> = {
  home: HomeOutlined,
  dashboard: DashboardOutlined,
  setting: SettingOutlined,
  config: ControlOutlined,
  control: ControlOutlined,
  team: TeamOutlined,
  user: TeamOutlined,
  users: TeamOutlined,
  safety: SafetyCertificateOutlined,
  role: SafetyCertificateOutlined,
  lock: SafetyCertificateOutlined,
  desktop: DesktopOutlined,
  session: DesktopOutlined,
  monitor: MonitorOutlined,
  ops: MonitorOutlined,
  dept: ApartmentOutlined,
  sitemap: ApartmentOutlined,
  post: IdcardOutlined,
  menu: MenuUnfoldOutlined,
  dict: BookOutlined,
  audit: AuditOutlined,
  log: AuditOutlined,
  file: FolderOpenOutlined,
  notice: NotificationOutlined,
  bell: NotificationOutlined,
  export: ExportOutlined,
  tenant: BankOutlined,
  org: BankOutlined,
  crm: ShopOutlined,
  finance: BankOutlined,
  customer: TeamOutlined,
  contact: ContactsOutlined,
  opportunity: FunnelPlotOutlined,
  pipeline: ProjectOutlined,
  contract: FileTextOutlined,
  payment: PayCircleOutlined,
  money: AccountBookOutlined,
  workflow: NodeIndexOutlined,
  approval: NodeIndexOutlined,
  ai: RobotOutlined,
  api: ApiOutlined,
  im: MessageOutlined,
  iot: ClusterOutlined,
  device: PartitionOutlined,
  solution: SolutionOutlined,
  chart: PieChartOutlined,
};

/** 路径兜底：菜单行没配 icon（或配了未知 key）时按路径精确匹配。 */
const ICON_BY_PATH: Record<string, Component> = {
  '/': HomeOutlined,
  '/system': SettingOutlined,
  '/system/users': TeamOutlined,
  '/system/roles': SafetyCertificateOutlined,
  '/system/depts': ApartmentOutlined,
  '/system/posts': IdcardOutlined,
  '/system/menus': MenuUnfoldOutlined,
  '/system/dicts': BookOutlined,
  '/system/configs': ControlOutlined,
  '/system/audit': AuditOutlined,
  '/system/ops': DashboardOutlined,
  '/system/sessions': DesktopOutlined,
  '/system/files': FolderOpenOutlined,
  '/system/notices': NotificationOutlined,
  '/system/exports': ExportOutlined,
  '/system/tenants': BankOutlined,
  '/crm': ShopOutlined,
  '/crm/dashboard': PieChartOutlined,
  '/crm/customers': TeamOutlined,
  '/crm/contacts': ContactsOutlined,
  '/crm/opportunities': FunnelPlotOutlined,
  '/crm/board': ProjectOutlined,
  '/crm/pipeline': ProjectOutlined,
  '/crm/contracts': FileTextOutlined,
  '/crm/finance': BankOutlined,
  '/crm/payments': PayCircleOutlined,
  '/crm/finance/profit-loss': PieChartOutlined,
  '/iot/devices': ClusterOutlined,
  '/im/messages': MessageOutlined,
  '/workflow': NodeIndexOutlined,
  '/workflow/requests': NodeIndexOutlined,
};

/** 既无 icon 也匹配不到路径时的默认图标。 */
export const DEFAULT_MENU_ICON: Component = AppstoreOutlined;

/**
 * 解析菜单节点图标。
 *
 * @param iconKey 后端返回的图标 key，可为空。
 * @param path 菜单路径，用于 key 未命中时兜底。
 * @returns 一定有值的图标组件；未知 key 与未知路径都降级到默认图标。
 */
export function resolveMenuIcon(iconKey: string | null | undefined, path: string): Component {
  const key = iconKey?.trim();
  if (key && ICON_BY_KEY[key]) {
    return ICON_BY_KEY[key];
  }
  return ICON_BY_PATH[path] ?? DEFAULT_MENU_ICON;
}

/** 图标 key 列表（菜单管理图标选择器候选）。 */
export const MENU_ICON_KEYS: string[] = Object.keys(ICON_BY_KEY);

/** 按 key 取图标组件；未知 key 返回 undefined，供选择器选项预览。 */
export function menuIconComponent(key: string): Component | undefined {
  return ICON_BY_KEY[key];
}
