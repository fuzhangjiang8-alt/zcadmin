// 系统列表只保留当前登录身份的视图偏好。不复用上次的勾选、待提交操作或服务器数据。
import { computed, reactive, watch, type Ref } from 'vue';
import { useListState } from '../../composables/useListState';
import { localPagination } from '../../components/layout/table';

/** 系统页筛选、列和行距控制。客户端切页不写入服务端查询参数。 */
export function useSystemList(name: string, filters?: Parameters<typeof useListState>[1]) {
  const state = useListState(name, filters);
  const { page, size, keyword, searchText } = state;
  const tools = reactive(state);
  // 连续输入只查最后一次；回车可提前执行，清空、离开页面和输入变化都取消旧计时器。
  watch(searchText, (value, _, cleanup) => {
    if (value.trim() === keyword.value) return;
    const timer = window.setTimeout(() => {
      if (value.trim() !== keyword.value) onSearch();
    }, 400);
    cleanup(() => window.clearTimeout(timer));
  });
  /** 变更搜索条件时回到首页。 */
  function onSearch() {
    page.value = 1;
    keyword.value = searchText.value.trim();
  }
  const pagination = computed(() => ({
    ...localPagination(size.value), current: page.value,
    onChange: (next: number, limit: number) => {
      page.value = limit === size.value ? next : 1;
      size.value = limit;
    },
  }));
  return { ...state, tools, onSearch, pagination };
}

/** 删除末页最后一条或从其他页面返回时，若当前页超界则回到最后一个有效页。 */
export function useValidPage(page: Ref<number>, size: Ref<number>, total: () => number | undefined) {
  watch(total, count => {
    if (count === undefined) return;
    const last = Math.max(1, Math.ceil(count / size.value));
    if (page.value > last) page.value = last;
  }, { immediate: true });
}
