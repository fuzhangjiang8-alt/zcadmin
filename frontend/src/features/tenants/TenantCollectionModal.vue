<!-- 独立账单的催收记录。卸载取消查询，保存期间锁定弹窗。 -->
<template>
  <a-modal
    :open="open"
    :title="t('tenants.collectionTitle')"
    :confirm-loading="saving" :closable="!saving" :mask-closable="false" :keyboard="!saving"
    :cancel-button-props="{ disabled: saving }" :ok-button-props="{ disabled: !form.note.trim() || isError || loading }"
    @ok="save"
    @update:open="emit('update:open', $event)"
  >
    <a-form layout="vertical" :disabled="saving">
      <a-form-item :label="t('tenants.collectionNote')" required>
        <a-textarea v-model:value="form.note" :rows="3" />
      </a-form-item>
      <a-form-item :label="t('tenants.promisedAmount')">
        <a-input-number v-model:value="form.promisedAmountCents" :min="0" :precision="0" style="width: 100%" />
      </a-form-item>
      <a-form-item :label="t('tenants.promisedDate')">
        <a-input v-model:value="form.promisedDate" type="date" />
      </a-form-item>
    </a-form>
    <a-divider />
    <div class="section-title">{{ t('tenants.history') }}</div>
    <a-alert v-if="isError" type="warning" :message="t('tenants.billLoadFailed')">
      <template #action><a-button size="small" @click="refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-table v-else
      :data-source="collections"
      :columns="columns"
      :loading="loading"
      size="small"
      :pagination="{ pageSize: 8 }"
      row-key="id"
    />
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 账单催收记录弹窗（新增 + 历史）
//
// 每次打开都重新拉取该账单的催收历史，避免展示过期数据。
// =============================================================================

import { computed, reactive, ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { BillCollection } from './types';
import { formatDateTime } from '../../utils/datetime';

const props = defineProps<{ open: boolean; billId: string }>();
const emit = defineEmits<{ (e: 'update:open', v: boolean): void }>();

const { t } = useI18n();

const saving = ref(false);
const { data: collections, isFetching: loading, isError, refetch } = useQuery({
  queryKey: computed(() => ['tenant-bills', 'collections', props.billId] as const),
  enabled: computed(() => props.open && !!props.billId),
  queryFn: ({ queryKey, signal }) => http.get<BillCollection[]>('/api/system/tenants/bills/' + queryKey[2] + '/collections', signal),
  staleTime: 0,
});
const form = reactive({ note: '', promisedAmountCents: 0, promisedDate: '' });

const columns = computed(() => [
  { title: t('tenants.colStatus'), dataIndex: 'resolution', customRender: ({ text }: { text?: string }) => text ? t('tenants.' + text) : '—' },
  { title: t('tenants.colTime'), dataIndex: 'createdAt', key: 'createdAt', width: 180, customRender: ({ text }: { text: string | null }) => formatDateTime(text) },
  { title: t('tenants.colNote'), dataIndex: 'note', key: 'note' },
  { title: t('tenants.colPromisedAmount'), dataIndex: 'promisedAmountCents', key: 'promisedAmountCents', width: 110 },
  { title: t('tenants.colPromisedDate'), dataIndex: 'promisedDate', key: 'promisedDate', width: 110 },
]);

async function save(): Promise<void> {
  if (saving.value || isError.value || loading.value || !form.note.trim()) return;
  saving.value = true;
  try {
    await http.post(`/api/system/tenants/bills/${props.billId}/collections`, {
      note: form.note,
      promisedAmountCents: form.promisedAmountCents || null,
      promisedDate: form.promisedDate || null,
    });
    message.success(t('tenants.collectionSaved'));
    form.note = '';
    form.promisedAmountCents = 0;
    form.promisedDate = '';
    await refetch();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('tenants.saveFailed'));
  } finally {
    saving.value = false;
  }
}

</script>
