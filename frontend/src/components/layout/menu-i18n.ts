// =============================================================================
// 菜单标题本地化（纯函数，便于单测）
//
// 菜单标题由后端下发且租户可在「菜单管理」中修改，属于业务数据，不能一律覆盖。
// 策略：只对内置菜单（按 path 识别）且标题仍等于内置默认中文名时，替换为当前语言译文；
// 用户改过的标题、自建菜单原样展示。
// =============================================================================

import type { MenuNode } from './menu';

/** 内置菜单：path → [默认中文标题, i18n 键]。默认标题须与后端种子/插件 MenuDef 保持一致。 */
export const BUILTIN_MENUS: Record<string, [string, string]> = {
  '/': ['工作台', 'nav.home'],
  '/system': ['系统管理', 'nav.system'],
  '/system/users': ['用户管理', 'nav.users'],
  '/system/roles': ['角色管理', 'nav.roles'],
  '/system/dicts': ['字典管理', 'nav.dicts'],
  '/system/files': ['文件管理', 'nav.files'],
  '/system/notices': ['通知管理', 'nav.notices'],
  '/system/depts': ['部门管理', 'nav.depts'],
  '/system/audit': ['审计日志', 'nav.audit'],
  '/system/configs': ['参数配置', 'nav.configs'],
  '/system/tenants': ['租户管理', 'nav.tenants'],
  '/system/menus': ['菜单管理', 'nav.menus'],
  '/system/exports': ['导出任务', 'nav.exports'],
  '/system/posts': ['岗位管理', 'nav.posts'],
  '/system/ops': ['运维大屏', 'nav.ops'],
  '/system/sessions': ['在线会话', 'nav.sessions'],
  '/system/documents': ['系统文档', 'nav.documents'],
  '/system/security': ['安全中心', 'nav.security'],
  '/crm': ['客户关系', 'nav.crm'],
  '/crm/dashboard': ['经营看板', 'nav.crmDashboard'],
  '/crm/customers': ['客户管理', 'nav.crmCustomers'],
  '/crm/contacts': ['联系人', 'nav.crmContacts'],
  '/crm/opportunities': ['商机', 'nav.crmOpportunities'],
  '/crm/board': ['商机看板', 'nav.crmBoard'],
  '/crm/pipeline': ['商机漏斗', 'nav.crmPipeline'],
  '/crm/contracts': ['合同', 'nav.crmContracts'],
  '/crm/finance': ['财务', 'nav.crmFinance'],
  '/crm/payments': ['回款', 'nav.crmFinanceFlow'],
  '/crm/finance/profit-loss': ['盈亏情况', 'nav.crmProfitLoss'],
  '/iot/devices': ['设备监测', 'iot.title'],
  '/im/messages': ['站内聊天', 'im.title'],
  '/workflow/requests': ['审批中心', 'nav.workflow'],
};

/** 单个标题本地化：内置且未被改名时返回译文，否则原样返回。 */
export function localizeMenuTitle(path: string, title: string, t: (key: string) => string): string {
  const builtin = BUILTIN_MENUS[path];
  return builtin && builtin[0] === title ? t(builtin[1]) : title;
}

/** 递归本地化整棵菜单树（返回新对象，不修改查询缓存中的原数据）。 */
export function localizeMenuTree(nodes: MenuNode[], t: (key: string) => string): MenuNode[] {
  return nodes.map((node) => ({
    ...node,
    title: localizeMenuTitle(node.path, node.title, t),
    children: localizeMenuTree(node.children, t),
  }));
}
