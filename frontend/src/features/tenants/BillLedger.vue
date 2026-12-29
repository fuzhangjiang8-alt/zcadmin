<!-- 单张账单的收退款明细。切换账单重新挂载，保持金额与币种关联。 -->
<template>
  <a-modal open width="850px" :footer="null" :title="t('tenants.ledger') + ' · ' + bill.tenantName + ' · ' + bill.billMonth.slice(0, 7) + ' · ' + bill.currency" @cancel="emit('close')">
    <a-alert v-if="isError" type="warning" :message="t('tenants.billLoadFailed')">
      <template #action><a-button @click="refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-table v-else row-key="id" :loading="isFetching" :data-source="data?.data || []" :columns="columns" :scroll="{ x: 760 }"
      :pagination="{ current: page, pageSize: 10, total: data?.page.total ?? 0, showSizeChanger: false, onChange: turn }" size="small" />
  </a-modal>
</template>
<script setup lang="ts">
import { computed, ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import type { components } from '../../types/api';
import type { PageResult } from '../../types/page';
import type { TenantBillRow } from './types';
import { formatDateTime } from '../../utils/datetime';
const props = defineProps<{ bill: TenantBillRow }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const page = ref(1);
function turn(next: number) { page.value = next; }
const columns = computed(() => [
  { title: t('tenants.colTime'), dataIndex: 'createdAt', customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('tenants.entryType'), dataIndex: 'kind', customRender: ({ text }: { text: string }) => t(text === 'refund' ? 'tenants.refund' : 'tenants.receive') },
  { title: t('tenants.colAmount'), dataIndex: 'amountCents' },
  { title: t('tenants.method'), dataIndex: 'method' },
  { title: t('tenants.reference'), dataIndex: 'reference' },
  { title: t('tenants.colNote'), dataIndex: 'note' },
  { title: t('tenants.entryId'), dataIndex: 'id', width: 140 },
]);
const { data, isFetching, isError, refetch } = useQuery({
  queryKey: computed(() => ['tenant-bills', 'ledger', props.bill.id, page.value] as const),
  queryFn: ({ queryKey: [, , id, n], signal }) => http.get<PageResult<components['schemas']['BillPaymentVo']>>(
    '/api/system/tenants/bills/' + id + '/payments/page?page=' + n + '&size=10', signal),
});
</script>
