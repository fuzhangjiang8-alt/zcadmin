// 菜单检索的双语词库与匹配规则。界面切换语言后仍可使用任一语言搜索，不涉及网络请求。
import type { Destination } from '../features/system/navigation';

const terms: Record<string, string> = {
  documents: '文档 手册 知识库 说明 接口 数据库 表结构 架构 documentation docs markdown API',
  users: '人员 员工 账号 帐号 成员 开户 入职 解锁 禁用 密码 用户 导入 user account invite',
  roles: '授权 权限 数据范围 角色 role permission grant', depts: '组织 架构 部门 department organization',
  posts: '职位 岗位 职务 position job', menus: '导航 侧栏 目录 排序 显隐 菜单 menu sidebar',
  configs: '配置 设置 参数 settings config', dicts: '字典 枚举 选项 dictionary', files: '附件 上传 文件 upload attachment',
  sessions: '在线 登录 下线 会话 session login', audit: '查日志 操作记录 审计 追溯 log audit',
  notices: '公告 通知 消息 notice announcement', exports: '下载 导出 任务 download export',
  tenants: '企业 租户 配额 账单 tenant billing', security: '风险 安全 告警 security', ops: '监控 运行 运维 大屏 monitor',
};

/** 支持中英文、组合词和路径；优先精确标题，输入创建意图时优先提供已授权的新建入口。 */
export function searchPages(items: Destination[], input: string): Destination[] {
  const term = input.trim().toLowerCase();
  const intent = /^(新建|创建|新增|添加|开通|create\b|new\b|add\b)\s*/;
  const create = intent.test(term) || ['开户','入职','invite'].includes(term);
  const words = term.replace(intent, '').split(/\s+/);
  const score = (item: Destination) => {
    if (create && !item.create) return -1;
    const title = item.title.toLowerCase();
    const key = item.path.startsWith('/system/') ? item.path.slice(8) : '';
    const haystack = [title, item.parent, item.path, terms[key]].join(' ').toLowerCase();
    if (!words.every(word => haystack.includes(word))) return -1;
    const match = title === term || item.path === term ? 15 : title.startsWith(term) ? 10 : title.includes(term) ? 6 : 1;
    return match + (create === !!item.create ? 20 : 0);
  };
  // 分数范围固定，同分时沿用服务端配置的菜单顺序。
  const buckets = Array.from({ length: 36 }, () => [] as Destination[]);
  for (const item of items) {
    const rank = score(item);
    if (rank >= 0) buckets[35 - rank].push(item);
  }
  return buckets.flat();
}
