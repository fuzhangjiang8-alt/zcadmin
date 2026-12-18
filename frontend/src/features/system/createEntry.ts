// 导航与目标页共用新建动作声明；只允许打开表单，绝不从 URL 执行提交。
import { watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';

const entries = {
  '/system/users': { perm: PERMS.USER_ADD, label: 'users.newUser' },
  '/system/roles': { perm: PERMS.ROLE_ADD, label: 'roles.new' },
  '/system/depts': { perm: PERMS.DEPT_ADD, label: 'dept.new' },
  '/system/posts': { perm: PERMS.POST_ADD, label: 'posts.new' },
  '/system/menus': { perm: PERMS.MENU_ADD, label: 'menus.new' },
  '/system/configs': { perm: PERMS.CONFIG_EDIT, label: 'configs.new' },
  '/system/dicts': { perm: PERMS.DICT_ADD, label: 'dicts.new' },
  '/system/notices': { perm: PERMS.NOTICE_ADD, label: 'notices.publish' },
  '/system/tenants': { perm: PERMS.TENANT_ADD, label: 'tenants.new' },
};

/** 只为当前身份有权使用的表单提供标题。 */
export function createLabel(path: string) {
  const entry = entries[path as keyof typeof entries];
  return entry && hasPerm(entry.perm) ? entry.label : undefined;
}

/** 消费一次性参数，同时校验目标路径，避免跨页跳转时旧页面误打开表单。 */
export function useCreateEntry(path: keyof typeof entries, open: () => void) {
  const route = useRoute();
  const router = useRouter();
  watch(() => route.query.create, value => {
    if (value !== '1' || route.path !== path) return;
    const query = { ...route.query };
    delete query.create;
    void router.replace({ path, query, hash: route.hash });
    if (createLabel(path)) open();
  }, { immediate: true });
}
