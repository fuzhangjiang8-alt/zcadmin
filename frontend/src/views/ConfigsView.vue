<template>
  <div class="page">
    <PageCard :title="t('configs.title')" :description="t('pages.configs')">
      <template #filters>
        <a-select
          v-model:value="moduleFilter"
          :options="moduleFilterOptions"
          style="width: 190px"
          :aria-label="t('configs.colModule')"
          @change="onModuleChange"
        />
        <a-input-search
          v-model:value="searchText"
          :placeholder="t('configs.searchPlaceholder')"
          allow-clear
          style="width: 240px"
          @search="onSearch"
        />
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
          :stale="!!query.data.value" :total="query.data.value?.page.total" @refresh="query.refetch()" />
      </template>
      <template #actions>
        <a-button v-perm="PERMS.CONFIG_EDIT" type="primary" @click="openCreate">
          {{ t('configs.new') }}
        </a-button>
      </template>

      <a-table v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
        :data-source="configs"
        :loading="loading"
        row-key="id"
        :pagination="{
          current: page,
          pageSize: size,
          total,
          showSizeChanger: true,
          showTotal: (total: number) => t('configs.total', { n: total }),
        }"
        @change="onTableChange"
      >
        <template #emptyText>
          <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'module'">
            <a-tag color="geekblue">{{ moduleLabel(t, record.module, moduleNames[record.module]) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'value'">
            <span class="value-cell" :title="record.value">{{ record.value || '—' }}</span>
          </template>
          <template v-else-if="column.key === 'isPublic'">
            <a-tag :color="record.isPublic ? 'blue' : 'default'">
              {{ record.isPublic ? t('configs.public') : t('configs.backendOnly') }}
            </a-tag>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button v-perm="PERMS.CONFIG_EDIT" type="link" size="small" @click="openEdit(record)">
                {{ t('configs.edit') }}
              </a-button>
              <a-tooltip v-if="record.isSystem" :title="t('configs.builtinHint')">
                <a-tag>{{ t('configs.builtin') }}</a-tag>
              </a-tooltip>
              <a-popconfirm v-else :title="t('configs.deleteConfirm')" @confirm="onDelete(record)">
                <a-button v-perm="PERMS.CONFIG_EDIT" type="link" danger size="small">
                  {{ t('configs.delete') }}
                </a-button>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>

    <ConfigEditModal
      v-model:open="editOpen"
      :editing="editing"
      :default-module="moduleFilter !== 'all' ? moduleFilter : 'system'"
      :modules="modules"
      @saved="query.refetch()"
    />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { useCreateEntry } from '../features/system/createEntry';
import ConfigEditModal from '../features/system/ConfigEditModal.vue';
import { moduleLabel, type ConfigModuleVo, type ConfigVo } from '../features/system/configTypes';
import { PERMS } from '../permissions';
// =============================================================================
// 参数配置
//
// 按模块分组的键值对参数：内置参数（isSystem）由后端配置目录维护，可改值不可删；
// 自定义参数可增删改。模块筛选与计数来自 /api/system/configs/modules，编辑表单在
// features/system/ConfigEditModal.vue。isPublic 控制是否通过公开接口下发。
// =============================================================================

import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { TablePaginationConfig } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../components/layout/table';
import type { PageResult } from '../types/page';
import { formatDateTime } from '../utils/datetime';

const { t } = useI18n();
const queryClient = useQueryClient();

const { tools, page, size, keyword, searchText, onSearch } = useSystemList('Configs');
const moduleFilter = ref<string>('all');

const modulesQuery = useQuery({
  queryKey: computed(() => ['config-modules'] as const),
  queryFn: ({ signal }) => http.get<ConfigModuleVo[]>('/api/system/configs/modules', signal),
});
const modules = computed(() => modulesQuery.data.value ?? []);
const moduleNames = computed(() => Object.fromEntries(modules.value.map(m => [m.code, m.name])));
const moduleFilterOptions = computed(() => [
  { value: 'all', label: t('configs.allModules') },
  ...modules.value.map(m => ({ value: m.code, label: `${moduleLabel(t, m.code, m.name)}（${m.count}）` })),
]);

const query = useQuery({
  queryKey: computed(() => ['configs', page.value, size.value, keyword.value, moduleFilter.value] as const),
  queryFn: async ({ signal }) => {
    const params = new URLSearchParams({ page: String(page.value), size: String(size.value) });
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    if (moduleFilter.value !== 'all') params.set('module', moduleFilter.value);
    return http.get<PageResult<ConfigVo>>(`/api/system/configs?${params.toString()}`, signal);
  },
  // 仅同条件翻页沿用旧行，切换筛选时不显示上次的操作对象。
  placeholderData: (previous, previousQuery) =>
    previousQuery?.queryKey[3] === keyword.value && previousQuery?.queryKey[4] === moduleFilter.value ? previous : undefined,
});

const configs = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);

useValidPage(page, size, () => query.isPlaceholderData.value ? undefined : query.data.value?.page.total);

function onModuleChange(): void {
  page.value = 1;
}

const columns = computed(() => [
  { title: t('configs.colModule'), dataIndex: 'module', key: 'module', width: 130 },
  { title: t('configs.colKey'), dataIndex: 'key', key: 'key', width: 230 },
  { title: t('configs.colName'), dataIndex: 'name', key: 'name', width: 170 },
  { title: t('configs.colValue'), dataIndex: 'value', key: 'value', width: 210 },
  { title: t('configs.colVisible'), dataIndex: 'isPublic', key: 'isPublic', width: 100 },
  { title: t('configs.colUpdated'), dataIndex: 'updatedAt', key: 'updatedAt', width: 185, customRender: ({ text }: { text: string | null }) => formatDateTime(text) },
  { title: t('configs.colActions'), key: 'actions', width: 150, fixed: 'right' as const },
]);

function onTableChange(pagination: TablePaginationConfig): void {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}

const editOpen = ref(false);
const editing = ref<ConfigVo | null>(null);

function openCreate(): void {
  editing.value = null;
  editOpen.value = true;
}

function openEdit(vo: ConfigVo): void {
  editing.value = vo;
  editOpen.value = true;
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/configs/${id}`),
  onSuccess: () => {
    message.success(t('configs.deleted'));
    void queryClient.invalidateQueries({ queryKey: ['configs'] });
    void queryClient.invalidateQueries({ queryKey: ['config-modules'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('configs.deleteFailed'));
  },
});

function onDelete(vo: ConfigVo): void {
  deleteMutation.mutate(vo.id);
}
useCreateEntry('/system/configs', openCreate);
</script>

<style scoped>
.value-cell {
  display: inline-block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  vertical-align: bottom;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12px;
}
</style>
