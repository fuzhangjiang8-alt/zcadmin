// =============================================================================
// 角色域共享类型（锚定 OpenAPI 生成类型，避免与后端契约漂移）
// =============================================================================

import type { components } from '../../types/api';

/** 角色视图。 */
export type RoleVo = components['schemas']['RoleVo'];

/** 权限点视图。 */
export type PermissionVo = components['schemas']['PermissionVo'];

/** 部门树节点。 */
export type DeptNode = Omit<components['schemas']['DeptNode'], 'sort' | 'children'> & {
  sort?: number;
  children: DeptNode[];
};

/** 数据范围预览结果。 */
export type ScopePreview = components['schemas']['ScopePreviewVo'];

/** 数据范围枚举 → i18n 键（未知范围原样返回）。 */
const SCOPE_KEYS: Record<string, string> = {
  all: 'roles.scopeAll',
  dept_and_child: 'roles.scopeDeptAndChild',
  dept: 'roles.scopeDept',
  custom: 'roles.scopeCustom',
  self: 'roles.scopeSelf',
};

/** 数据范围展示文案：t 为 vue-i18n 的 t 函数（保持纯函数可测）。 */
export function scopeText(scope: string, t: (key: string) => string): string {
  const key = SCOPE_KEYS[scope];
  return key ? t(key) : scope;
}
