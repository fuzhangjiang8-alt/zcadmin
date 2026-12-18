// 角色指定部门与范围预览共用部门树。读权限跟随后端 GET /depts，不依赖角色编辑权推断。
import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import { http } from '../../api/client';
import type { DeptNode } from './types';

// 同名部门用完整上级路径区分，搜索上级名称也能定位其子部门。
function paths(nodes: DeptNode[], prefix = ''): { id: string; name: string; code: string }[] {
  return nodes.flatMap(node => {
    const name = prefix + node.name;
    return [{ id: node.id, name, code: '' }, ...paths(node.children ?? [], name + ' / ')];
  });
}

/** 弹窗打开且有读取权限时加载部门，沿用已有部门变更失效键。 */
export function useRoleDepartments(open: () => boolean) {
  const allowed = computed(() => hasPerm(PERMS.USER_LIST));
  const query = useQuery({
    queryKey: ['depts'], enabled: computed(() => open() && allowed.value),
    queryFn: ({ signal }) => http.get<DeptNode[]>('/api/system/depts', signal),
  });
  const options = computed(() => allowed.value ? paths(query.data.value ?? []) : []);
  return { allowed, query, options };
}
