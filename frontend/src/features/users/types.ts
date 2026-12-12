// =============================================================================
// 用户域共享类型（直接锚定 OpenAPI 生成类型，避免与后端契约漂移）
// =============================================================================

import type { components } from '../../types/api';

/** 用户视图（含脱敏可选字段 email?/phone?/deptName?/postNames?）。 */
export type UserVo = components['schemas']['UserVo'];

/** 部门树节点（保留可选 sort，兼容树构建与列表接口）。 */
export type DeptNode = Omit<components['schemas']['DeptNode'], 'sort' | 'children'> & {
  sort?: number;
  children: DeptNode[];
};

/** 角色简要信息。 */
export type RoleVo = components['schemas']['RoleVo'];

/** 岗位简要信息。 */
export type PostVo = components['schemas']['PostVo'];

/** 导入错误行。 */
export type ImportErrorRow = components['schemas']['UserImportError'];

/** 导入结果。 */
export type ImportResult = components['schemas']['UserImportResult'];

/** 把部门树拍平成下拉选项（全角空格缩进表示层级）。 */
export function flattenDepts(
  nodes: DeptNode[],
  depth = 0,
  out: { label: string; value: string }[] = [],
): { label: string; value: string }[] {
  for (const n of nodes) {
    out.push({ label: `${'　'.repeat(depth)}${n.name}`, value: n.id });
    flattenDepts(n.children ?? [], depth + 1, out);
  }
  return out;
}
