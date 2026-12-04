<template>
  <a-select
    v-model:value="selectedId"
    :options="options"
    :disabled="disabled"
    :allow-clear="allowClear"
    :placeholder="placeholder"
    :loading="loading"
    :status="list.isError.value ? 'error' : undefined"
    :filter-option="false"
    show-search
    @dropdown-visible-change="onDropdownVisibleChange"
    @search="search = $event"
    @popup-scroll="loadNextPage"
  >
    <template #notFoundContent>
      <a-spin v-if="loading" size="small" />
      <span v-else-if="list.isError.value">{{ t('crm.loadFailed') }}</span>
      <span v-else>{{ t('common.noData') }}</span>
    </template>
  </a-select>
</template>

<script setup lang="ts">
// CRM 关联选择器按关键字与父客户查询，编辑回显单独按 ID 查询。
import { computed, ref, watch } from 'vue';
import { useInfiniteQuery, useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';

interface Relation {
  id: string;
  name: string;
  contractNo?: string;
}

interface RelationPage {
  data: Relation[];
  page: { page: number; hasNext: boolean };
}

const props = defineProps<{
  resource: 'customers' | 'contracts' | 'opportunities';
  customerId?: string;
  placeholder: string;
  disabled?: boolean;
  allowClear?: boolean;
}>();
const selectedId = defineModel<string>();
const { t } = useI18n();
const open = ref(false);
const search = ref('');
const keyword = ref('');
const path = computed(() => `/api/crm/${props.resource}`);

watch(search, (value, _, onCleanup) => {
  const timer = setTimeout(() => { keyword.value = value.trim(); }, 250);
  onCleanup(() => clearTimeout(timer));
});

const list = useInfiniteQuery({
  queryKey: computed(() => ['crm-relation', path.value, props.customerId, keyword.value] as const),
  enabled: computed(() => open.value && !props.disabled && search.value.trim() === keyword.value),
  initialPageParam: 1,
  queryFn: ({ queryKey: [, endpoint, customerId, term], pageParam, signal }) => {
    const params = new URLSearchParams({ page: String(pageParam), size: '30' });
    if (customerId) params.set('customerId', customerId);
    if (term) params.set('keyword', term);
    return http.get<RelationPage>(`${endpoint}?${params}`, signal);
  },
  getNextPageParam: ({ page }) => page.hasNext ? page.page + 1 : undefined,
});

const results = computed(() => {
  if (search.value.trim() !== keyword.value) return [];
  return list.data.value?.pages.flatMap((page) => page.data) ?? [];
});

const detail = useQuery({
  queryKey: computed(() => ['crm-relation-detail', path.value, selectedId.value] as const),
  enabled: computed(() => !!selectedId.value && !results.value.some((row) => row.id === selectedId.value)),
  queryFn: ({ queryKey: [, endpoint, id], signal }) => http.get<Relation>(`${endpoint}/${id}`, signal),
});

/** 构造关联文案，合同同时显示编号与名称。 */
function toOption(row: Relation) {
  return { value: row.id, label: row.contractNo ? `${row.contractNo} · ${row.name}` : row.name };
}

const options = computed(() => {
  // 翻页时数据可能移动，按 ID 去重并保留当前选择的显示名称。
  const items = new Map(results.value.map((row) => [row.id, toOption(row)]));
  const row = detail.data.value;
  if (row && !items.has(row.id)) items.set(row.id, toOption(row));
  return [...items.values()];
});

const loading = computed(() => open.value && (list.isFetching.value || search.value.trim() !== keyword.value));

/** 关闭后重置查询条件，下次打开从第一页浏览。 */
function onDropdownVisibleChange(visible: boolean): void {
  open.value = visible;
  if (!visible) {
    search.value = '';
    keyword.value = '';
  }
}

/** 滚至末尾后顺序读取下一页，避免重复请求同一页。 */
function loadNextPage(event: UIEvent): void {
  const target = event.target;
  if (!(target instanceof HTMLElement) || loading.value || !list.hasNextPage.value) return;
  if (target.scrollHeight - target.scrollTop - target.clientHeight < 48) {
    void list.fetchNextPage();
  }
}
</script>
