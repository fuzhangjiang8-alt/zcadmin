// =============================================================================
// 树形列表的筛选与展开状态（部门树 / 菜单树共用组合式函数）
//
// 职责：按关键字过滤树节点（保留命中祖先链）、维护展开行、提供一键展开/收起。
// 边界：纯前端状态与纯函数过滤，不发请求、不修改源数据。
// 关键约束：搜索时自动展开命中路径；清空关键字后恢复用户手动维护的展开状态。
// =============================================================================

import { computed, ref, watch } from 'vue';
import type { Ref } from 'vue';

/** 树节点最小约束：需要唯一 id 与同型子节点数组。 */
interface TreeItem<T> {
  id: string;
  children: T[];
}

/** 收集树中全部节点 id。 */
function collectKeys<T extends TreeItem<T>>(nodes: T[]): string[] {
  return nodes.flatMap((node) => [node.id, ...collectKeys(node.children)]);
}

/** 按关键字过滤树：命中节点保留完整子树，有命中后代的祖先节点保留路径。 */
function filterTree<T extends TreeItem<T>>(
  nodes: T[],
  kw: string,
  match: (node: T, kw: string) => boolean,
): T[] {
  if (!kw) return nodes;
  const out: T[] = [];
  for (const node of nodes) {
    if (match(node, kw)) {
      out.push(node);
      continue;
    }
    const children = filterTree(node.children, kw, match);
    if (children.length > 0) out.push({ ...node, children });
  }
  return out;
}

/**
 * 绑定树形表格的筛选关键字、数据源与展开行键。
 *
 * @param source 源树（如接口返回的部门/菜单树）
 * @param match 节点是否命中关键字的判断函数（关键字已转为小写）
 * @param keyword 可传入当前会话恢复的筛选词；搜索中的折叠不覆盖完整树的偏好。
 */
export function useTreeFilter<T extends TreeItem<T>>(
  source: Ref<T[]>,
  match: (node: T, kw: string) => boolean,
  keyword = ref(''),
) {
  const expandedKeys = ref<string[]>([]);
  const touched = ref(false);
  const filtered = computed(() =>
    filterTree(source.value, keyword.value.trim().toLowerCase(), match),
  );
  const searchKeys = ref<string[]>([]);
  watch(filtered, nodes => {
    if (keyword.value.trim()) searchKeys.value = collectKeys(nodes);
  }, { immediate: true });
  const effectiveExpandedKeys = computed(() => keyword.value.trim() ? searchKeys.value : expandedKeys.value);
  watch(
    source,
    (nodes) => {
      if (!touched.value) expandedKeys.value = collectKeys(nodes);
    },
    { immediate: true },
  );
  function expandAll(): void {
    onExpandedChange(collectKeys(filtered.value));
  }
  function collapseAll(): void {
    onExpandedChange([]);
  }
  // 搜索结果的临时展开状态与原树隔离。
  function onExpandedChange(keys: (string | number)[]): void {
    if (keyword.value.trim()) {
      searchKeys.value = keys.map(String);
      return;
    }
    touched.value = true;
    expandedKeys.value = keys.map(String);
  }
  return { keyword, filtered, effectiveExpandedKeys, expandAll, collapseAll, onExpandedChange };
}
