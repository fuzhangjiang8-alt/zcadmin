// 只保留当前登录身份下的列表界面状态，不存服务端数据、不落盘；重新登录后使用新的身份对象。
import { computed, onBeforeUnmount, ref } from 'vue';
import type { Ref } from 'vue';
import { useSession } from '../stores/session';

// 仅缓存简单界面值，不保存未提交的编辑内容或请求结果。
type Filter = boolean | string | undefined | null | [string, string];
interface State { page: number; size: number; keyword: string; hidden: string[]; compact: boolean; filters: Record<string, Filter> }
const sessions = new WeakMap<object, Map<string, State>>();

/** 按页面和身份保存分页、已提交搜索及列显隐；业务筛选由传入的 ref 提供，重置恢复初值。 */
export function useListState(name: string, filters: Record<string, Ref<Filter>> = {}) {
  const { currentUser } = useSession();
  const identity = currentUser.value;
  const lists = (identity && sessions.get(identity)) || new Map<string, State>();
  if (identity) sessions.set(identity, lists);
  const saved = lists.get(name);
  const defaults = Object.fromEntries(Object.entries(filters).map(([key, field]) => [key, field.value]));
  for (const [key, field] of Object.entries(filters)) {
    if (saved && key in saved.filters) field.value = saved.filters[key];
  }
  const page = ref(saved?.page ?? 1);
  const size = ref(saved?.size ?? 20);
  const keyword = ref(saved?.keyword ?? '');
  const searchText = ref(keyword.value);
  const hidden = ref<string[]>(saved?.hidden ?? []);
  const compact = ref(saved?.compact ?? false);
  const filtered = computed(() => !!keyword.value.trim() || Object.entries(filters).some(([key, field]) => field.value !== defaults[key]));
  onBeforeUnmount(() => {
    lists.set(name, { page: page.value, size: size.value, keyword: keyword.value, hidden: hidden.value, compact: compact.value,
      filters: Object.fromEntries(Object.entries(filters).map(([key, field]) => [key, field.value])) });
  });
  // 清除查询条件不重置用户的列和行距偏好。
  function clearFilters() {
    page.value = 1;
    keyword.value = searchText.value = '';
    for (const [key, field] of Object.entries(filters)) field.value = defaults[key];
  }
  function resetView() {
    hidden.value = [];
    compact.value = false;
  }
  function resetList() {
    clearFilters();
    size.value = 20;
    resetView();
  }
  return { page, size, keyword, searchText, hidden, compact, filtered, clearFilters, resetView, resetList };
}
