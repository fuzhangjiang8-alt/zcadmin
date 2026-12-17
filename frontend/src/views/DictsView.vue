<template>
  <div class="page">
    <PageCard :title="t('dicts.title')" :description="t('pages.dicts')">
      <template #filters>
        <a-input-search
          v-model:value="keyword"
          :placeholder="t('dicts.searchPlaceholder')"
          allow-clear
          style="width: 240px"
        />
      </template>
      <template #actions>
        <a-button v-perm="PERMS.DICT_ADD" type="primary" @click="openCreateType">
          {{ t('dicts.new') }}
        </a-button>
      </template>

      <a-table
        v-bind="TABLE_PROPS"
        :columns="typeColumns"
        :data-source="filteredTypes"
        :loading="loading"
        row-key="id"
        :pagination="pagination"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'itemCount'">
            <a-tag>{{ t('dicts.itemsCount', { n: record.itemCount }) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-button type="link" size="small" @click="openItems(record)">{{ t('dicts.items') }}</a-button>
            <a-button v-perm="PERMS.DICT_EDIT" type="link" size="small" @click="openEditType(record)">
              {{ t('dicts.edit') }}
            </a-button>
            <a-popconfirm :title="t('dicts.deleteTypeConfirm')" @confirm="deleteType(record)">
              <a-button v-perm="PERMS.DICT_EDIT" type="link" danger size="small">{{ t('dicts.delete') }}</a-button>
            </a-popconfirm>
          </template>
        </template>
      </a-table>
    </PageCard>

    <!-- 新建 / 编辑字典类型 -->
    <a-modal
      v-model:open="typeOpen"
      :title="editingType ? t('dicts.editTitle') : t('dicts.createTitle')"
      :confirm-loading="typeSaving"
      @ok="submitType"
    >
      <a-form ref="typeFormRef" :model="typeForm" :rules="typeRules" layout="vertical">
        <a-form-item :label="t('dicts.code')" name="code">
          <a-input v-model:value="typeForm.code" :placeholder="t('dicts.codePlaceholder')" :disabled="!!editingType" />
        </a-form-item>
        <a-form-item :label="t('dicts.name')" name="name">
          <a-input v-model:value="typeForm.name" :placeholder="t('dicts.namePlaceholder')" />
        </a-form-item>
        <a-form-item :label="t('dicts.remark')" name="remark">
          <a-textarea v-model:value="typeForm.remark" :rows="2" />
        </a-form-item>
      </a-form>
    </a-modal>

    <DictItemsDrawer v-model:open="itemOpen" :dict-type="activeType" />
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 字典管理（类型 CRUD + 打开字典项抽屉）
//
// 价值：把枚举值从代码里搬到数据库，运营可维护。
// 边界：字典项的增删改在 features/dicts/DictItemsDrawer.vue，本页只管字典类型。
// =============================================================================

import { computed, reactive, ref, watch } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import { PERMS } from '../permissions';
import DictItemsDrawer from '../features/dicts/DictItemsDrawer.vue';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS, localPagination } from '../components/layout/table';
import type { components } from '../types/api';

type DictTypeVo = components['schemas']['DictTypeVo'];

const { t } = useI18n();
/** 客户端分页：字典类型数据一次取全，单页时隐藏分页条。 */
const pagination = localPagination();
const queryClient = useQueryClient();
const query = useQuery({
  queryKey: ['dicts'],
  queryFn: ({ signal }) => http.get<DictTypeVo[]>('/api/system/dicts', signal),
});
const dictTypes = computed(() => query.data.value ?? []);
const loading = computed(() => query.isFetching.value);
const keyword = ref('');
/** 客户端过滤字典类型：数据一次取全，按编码/名称/备注模糊匹配。 */
const filteredTypes = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  if (!kw) return dictTypes.value;
  return dictTypes.value.filter((row) =>
    [row.code, row.name, row.remark ?? ''].some((text) => text.toLowerCase().includes(kw)),
  );
});
watch(query.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('dicts.loadFailed'));
});

const typeColumns = computed(() => [
  { title: t('dicts.colCode'), dataIndex: 'code', key: 'code', width: 200 },
  { title: t('dicts.colName'), dataIndex: 'name', key: 'name', width: 180 },
  { title: t('dicts.colRemark'), dataIndex: 'remark', key: 'remark' },
  { title: t('dicts.colCount'), dataIndex: 'itemCount', key: 'itemCount', width: 100 },
  { title: t('dicts.colActions'), key: 'actions', width: 170, fixed: 'right' as const },
]);

const typeOpen = ref(false);
const editingType = ref<DictTypeVo | null>(null);
const typeSaving = ref(false);
const typeFormRef = ref<FormInstance>();
const typeForm = reactive({ code: '', name: '', remark: '' });
const typeRules = {
  code: [{ required: true, min: 2, max: 64, message: t('dicts.codeRule') }],
  name: [{ required: true, message: t('dicts.nameRequired') }],
};

const itemOpen = ref(false);
const activeType = ref<DictTypeVo | null>(null);

function openItems(type: DictTypeVo): void {
  activeType.value = type;
  itemOpen.value = true;
}

function invalidateDict(code?: string): void {
  void queryClient.invalidateQueries({ queryKey: ['dicts'] });
  if (code) {
    void queryClient.invalidateQueries({ queryKey: ['system-dict', code] });
  }
}

function openEditType(record: DictTypeVo): void {
  editingType.value = record;
  typeForm.code = record.code;
  typeForm.name = record.name;
  typeForm.remark = record.remark ?? '';
  typeOpen.value = true;
}

function openCreateType(): void {
  editingType.value = null;
  Object.assign(typeForm, { code: '', name: '', remark: '' });
  typeOpen.value = true;
}

async function deleteType(row: DictTypeVo): Promise<void> {
  try {
    await http.delete(`/api/system/dicts/${row.code}`);
    message.success(t('dicts.deleted'));
    invalidateDict(row.code);
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('dicts.deleteFailed'));
  }
}

async function submitType(): Promise<void> {
  try {
    await typeFormRef.value?.validate();
  } catch {
    return;
  }
  typeSaving.value = true;
  try {
    if (editingType.value) {
      await http.put<DictTypeVo>(`/api/system/dicts/${editingType.value.code}`, {
        name: typeForm.name.trim(),
        remark: typeForm.remark.trim() || null,
      });
      message.success(t('dicts.saved'));
    } else {
      await http.post<DictTypeVo>('/api/system/dicts', {
        code: typeForm.code.trim(),
        name: typeForm.name.trim(),
        remark: typeForm.remark.trim() || null,
      });
      message.success(t('dicts.created'));
    }
    typeOpen.value = false;
    invalidateDict(editingType.value?.code ?? typeForm.code.trim());
  } catch (error) {
    message.error(
      error instanceof ApiError
        ? error.message
        : editingType.value
          ? t('dicts.saveFailed')
          : t('dicts.createFailed'),
    );
  } finally {
    typeSaving.value = false;
  }
}
</script>
