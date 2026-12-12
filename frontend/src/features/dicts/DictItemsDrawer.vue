<template>
  <a-drawer
    :open="open"
    :title="t('dicts.drawerTitle', { name: dictType?.name ?? '' })"
    width="620"
    @update:open="emit('update:open', $event)"
  >
    <a-form layout="inline" :model="itemForm" class="item-form">
      <a-form-item :label="t('dicts.label')">
        <a-input v-model:value="itemForm.label" :placeholder="t('dicts.labelPlaceholder')" style="width: 140px" />
      </a-form-item>
      <a-form-item :label="t('dicts.value')">
        <a-input v-model:value="itemForm.value" :placeholder="t('dicts.valuePlaceholder')" style="width: 140px" />
      </a-form-item>
      <a-form-item :label="t('dicts.sort')">
        <a-input-number v-model:value="itemForm.sort" :min="0" style="width: 90px" />
      </a-form-item>
      <a-form-item>
        <a-button v-perm="PERMS.DICT_ADD" type="primary" :loading="itemSaving" @click="submitItem">
          {{ t('dicts.add') }}
        </a-button>
      </a-form-item>
    </a-form>

    <a-table
      v-bind="TABLE_PROPS"
      :columns="itemColumns"
      :data-source="items"
      :loading="itemLoading"
      row-key="id"
      size="small"
      :pagination="false"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'actions'">
          <a-space>
            <a-button v-perm="PERMS.DICT_EDIT" type="link" size="small" @click="openEditItem(record)">
              {{ t('dicts.edit') }}
            </a-button>
            <a-popconfirm :title="t('dicts.deleteConfirm')" @confirm="deleteItem(record)">
              <a-button v-perm="PERMS.DICT_EDIT" type="link" danger size="small">
                {{ t('dicts.delete') }}
              </a-button>
            </a-popconfirm>
          </a-space>
        </template>
      </template>
    </a-table>

    <DictItemEditModal
      v-model:open="itemEditOpen"
      :code="dictType?.code ?? ''"
      :item="editingItem"
      @saved="invalidateBoth"
    />
  </a-drawer>
</template>

<script setup lang="ts">
// =============================================================================
// 字典项管理抽屉（独立于字典类型列表，控制单文件 ≤ 300 行）
//
// 列表读取共用 `['system-dict', code]` 缓存键（与 useDict 相同），
// 增删改后同时失效 `['system-dict', code]` 与 `['dicts']`，保证全站下拉立即同步。
// =============================================================================

import { computed, reactive, ref, watch } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { TABLE_PROPS } from '../../components/layout/table';
import type { components } from '../../types/api';
import DictItemEditModal from './DictItemEditModal.vue';

type DictTypeVo = components['schemas']['DictTypeVo'];
type DictItemVo = components['schemas']['DictItemVo'];

const props = defineProps<{
  open: boolean;
  dictType: DictTypeVo | null;
}>();

const emit = defineEmits<{
  (e: 'update:open', v: boolean): void;
}>();

const { t } = useI18n();
const queryClient = useQueryClient();
const itemSaving = ref(false);
const itemEditOpen = ref(false);
const editingItem = ref<DictItemVo | null>(null);
const itemForm = reactive({ label: '', value: '', sort: 0 });

const code = computed(() => props.dictType?.code ?? '');

const itemsQuery = useQuery({
  queryKey: computed(() => ['system-dict', code.value] as const),
  queryFn: ({ signal }) =>
    http.get<DictItemVo[]>(`/api/system/dicts/${encodeURIComponent(code.value)}/items`, signal),
  enabled: computed(() => props.open && code.value.length > 0),
  staleTime: Infinity,
});

const items = computed(() => itemsQuery.data.value ?? []);
const itemLoading = computed(() => itemsQuery.isFetching.value);

watch(itemsQuery.error, (error) => {
  if (error) {
    message.error(error instanceof ApiError ? error.message : t('dicts.itemLoadFailed'));
  }
});

const itemColumns = computed(() => [
  { title: t('dicts.colLabel'), dataIndex: 'label', key: 'label' },
  { title: t('dicts.colValue'), dataIndex: 'value', key: 'value' },
  { title: t('dicts.colSort'), dataIndex: 'sort', key: 'sort', width: 80 },
  { title: t('dicts.colActions'), key: 'actions', width: 140, fixed: 'right' as const },
]);

function invalidateBoth(): void {
  if (code.value) {
    void queryClient.invalidateQueries({ queryKey: ['system-dict', code.value] });
  }
  void queryClient.invalidateQueries({ queryKey: ['dicts'] });
}

function openEditItem(item: DictItemVo): void {
  editingItem.value = item;
  itemEditOpen.value = true;
}

async function deleteItem(item: DictItemVo): Promise<void> {
  if (!code.value) return;
  try {
    await http.delete(`/api/system/dicts/${encodeURIComponent(code.value)}/items/${item.id}`);
    message.success(t('dicts.deleted'));
    invalidateBoth();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('dicts.deleteFailed'));
  }
}

async function submitItem(): Promise<void> {
  if (!code.value) return;
  if (!itemForm.label.trim() || !itemForm.value.trim()) {
    message.warning(t('dicts.labelValueRequired'));
    return;
  }
  itemSaving.value = true;
  try {
    await http.post<DictItemVo>(`/api/system/dicts/${encodeURIComponent(code.value)}/items`, {
      label: itemForm.label.trim(),
      value: itemForm.value.trim(),
      sort: itemForm.sort,
    });
    message.success(t('dicts.added'));
    itemForm.label = '';
    itemForm.value = '';
    itemForm.sort = 0;
    invalidateBoth();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('dicts.addFailed'));
  } finally {
    itemSaving.value = false;
  }
}
</script>

<style scoped>
.item-form {
  margin-bottom: 16px;
}
</style>
