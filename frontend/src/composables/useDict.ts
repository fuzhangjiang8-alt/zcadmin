// =============================================================================
// useDict：字典读取组合式函数
//
// 用法：
//   const { items, labelOf } = useDict('notice_type');
//   <a-select :options="items" />        // items 已是 [{label, value}]
//   labelOf('notice')                    // → '通知'
//
// 缓存策略：统一由 vue-query 去重和缓存，退出时随服务端状态清除，禁止跨身份复用。
// =============================================================================

import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { request } from '../api/client';
import { queryClient } from '../api/query-client';

/** 字典项（与后端 DictItemVo 对应）。 */
export interface DictItem {
  id: string;
  label: string;
  value: string;
  sort: number;
  status: string;
}

/** 缓存与组件共享相同选项；传递 signal，身份切换后旧查询不能重新写入缓存。 */
function dictOptions(code: string) {
  return {
    queryKey: ['system-dict', code] as const,
    queryFn: ({ signal }: { signal: AbortSignal }) =>
      request<DictItem[]>(`/api/system/dicts/${encodeURIComponent(code)}/items`, { signal }),
    staleTime: Infinity,
  };
}

/** 拉取字典项（带缓存与并发去重）。 */
export function loadDict(code: string): Promise<DictItem[]> {
  return queryClient.fetchQuery(dictOptions(code));
}

/** 清空缓存（退出登录、切换租户时调用）。 */
export function clearDictCache(): void {
  queryClient.removeQueries({ queryKey: ['system-dict'] });
}

/** 在组件里使用响应式字典；错误由查询状态管理，不产生未处理的 onMounted 拒绝。 */
export function useDict(code: string) {
  const query = useQuery(dictOptions(code));
  const items = computed(() => query.data.value ?? []);
  const loading = query.isLoading;

  /** 值 → 文案；找不到时原样返回，避免页面出现空白。 */
  function labelOf(value: string): string {
    return items.value.find((i) => i.value === value)?.label ?? value;
  }

  return { items, loading, labelOf };
}

// -----------------------------------------------------------------------------
// 字典 + 兜底
//
// 业务枚举（客户分级、回款方式…）必须"可配"，但字典被租户删空时不能让下拉变空、
// 列表显示裸 value。所以统一在这里做一层兜底，各业务只声明「用哪个字典、缺省文案」。
//
// 拆成「纯函数 + 响应式包装」：纯函数能脱离组件单测，包装层只负责接 vue-query。
// -----------------------------------------------------------------------------

/** 下拉选项的最小形状（AntD a-select 的 options 元素）。 */
export interface DictOption {
  label: string;
  value: string;
}

/**
 * 构造下拉选项：字典有项时用字典，否则用兜底映射。
 *
 * @param items 字典项（可能为空）
 * @param fallback value → 文案
 */
export function buildDictOptions(
  items: DictItem[],
  fallback: Record<string, string>,
): DictOption[] {
  if (items.length > 0) {
    return items.map((item) => ({ label: item.label, value: item.value }));
  }
  return Object.entries(fallback).map(([value, label]) => ({ value, label }));
}

/**
 * 值 → 文案：字典优先，其次兜底映射，最后原样返回；空值统一给占位符。
 *
 * @param items 字典项（可能为空）
 * @param value 数据里的取值
 * @param fallback value → 文案
 */
export function dictLabelOf(
  items: DictItem[],
  value: string | null | undefined,
  fallback: Record<string, string>,
): string {
  if (!value) return '-';
  const hit = items.find((item) => item.value === value);
  return hit?.label ?? fallback[value] ?? value;
}

/**
 * 字典驱动的选项与文案（带兜底）。
 *
 * @param code 字典编码，例如 `customer_level`
 * @param fallback 兜底映射的取值函数；用函数而不是对象，语言切换时才会重算
 */
export function useDictWithFallback(
  code: string,
  fallback: () => Record<string, string>,
) {
  const { items, loading } = useDict(code);
  const fallbackMap = computed(fallback);
  const options = computed(() => buildDictOptions(items.value, fallbackMap.value));

  /** 值 → 文案（空值给 `-`）。 */
  function text(value: string | null | undefined): string {
    return dictLabelOf(items.value, value, fallbackMap.value);
  }

  return { items, loading, options, text };
}
