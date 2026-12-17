// =============================================================================
// 菜单同级排序（上移 / 下移）
//
// 职责：找到同级兄弟，交换目标顺序后按 10 的步长重排 sort 并逐条保存。
// 边界：只发菜单更新接口，不直接改查询缓存；完成后 invalidate 列表查询。
// 关键约束：重排会消除同级重复 sort，保证前后端按 sort,id 排序一致。
// =============================================================================

import { computed, ref } from 'vue';
import type { Ref } from 'vue';
import { useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { MenuNode, MenuRow } from './types';

/** 在树中按 id 查找节点（含自身）。 */
function findNode(nodes: MenuNode[], id: string): MenuNode | null {
  for (const node of nodes) {
    if (node.id === id) return node;
    const hit = findNode(node.children, id);
    if (hit) return hit;
  }
  return null;
}

/** 绑定菜单树的同级上移/下移操作与按钮禁用判断。 */
export function useMenuMove(tree: Ref<MenuNode[]>) {
  const { t } = useI18n();
  const queryClient = useQueryClient();
  const movingId = ref<string | null>(null);
  /** id → 在同级中的下标与同级总数。 */
  const positions = computed(() => {
    const map = new Map<string, { index: number; count: number }>();
    const visit = (nodes: MenuNode[]): void => {
      nodes.forEach((node, index) => {
        map.set(node.id, { index, count: nodes.length });
        visit(node.children);
      });
    };
    visit(tree.value);
    return map;
  });

  function siblingsOf(row: MenuRow): MenuNode[] {
    if (!row.parentId) return tree.value;
    return findNode(tree.value, row.parentId)?.children ?? [];
  }

  function isFirst(row: MenuRow): boolean {
    return (positions.value.get(row.id)?.index ?? 0) === 0;
  }

  function isLast(row: MenuRow): boolean {
    const pos = positions.value.get(row.id);
    return !pos || pos.index >= pos.count - 1;
  }

  async function moveMenu(row: MenuRow, dir: -1 | 1): Promise<void> {
    const siblings = siblingsOf(row);
    const index = siblings.findIndex((item) => item.id === row.id);
    const target = index + dir;
    if (index < 0 || target < 0 || target >= siblings.length) return;
    const reordered = [...siblings];
    const current = reordered[index];
    reordered[index] = reordered[target];
    reordered[target] = current;
    movingId.value = row.id;
    try {
      for (let i = 0; i < reordered.length; i += 1) {
        const item = reordered[i];
        const nextSort = (i + 1) * 10;
        if (item.sort === nextSort) continue;
        await http.put<MenuRow>(`/api/system/menus/${item.id}`, {
          parentId: item.parentId,
          title: item.title,
          path: item.path,
          icon: item.icon,
          perm: item.perm,
          sort: nextSort,
          visible: item.visible,
        });
      }
      message.success(t('menus.sorted'));
    } catch (error) {
      message.error(error instanceof ApiError ? error.message : t('menus.saveFailed'));
    } finally {
      movingId.value = null;
      void queryClient.invalidateQueries({ queryKey: ['menus-all'] });
    }
  }

  return { movingId, isFirst, isLast, moveMenu };
}
