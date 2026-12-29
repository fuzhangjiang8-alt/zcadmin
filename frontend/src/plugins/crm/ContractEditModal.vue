<template>
  <a-modal
    :open="open"
    :title="contract ? t('crm.editContract') : t('crm.newContract')"
    :mask-closable="false" :closable="!submitting" :keyboard="!submitting" :cancel-button-props="{ disabled: submitting }"
    :confirm-loading="submitting"
    @ok="submit"
    @update:open="emit('update:open', $event)"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('crm.customer')" name="customerId">
        <RelationSelect
          v-if="open"
          v-model="form.customerId"
          resource="customers"
          :disabled="!!contract"
          :placeholder="t('crm.customerPlaceholder')"
          @update:model-value="form.opportunityId = undefined"
        />
      </a-form-item>
      <a-form-item :label="t('crm.linkedOpportunity')" name="opportunityId">
        <RelationSelect
          v-if="open"
          v-model="form.opportunityId"
          resource="opportunities"
          :disabled="!form.customerId"
          :placeholder="t('crm.opportunityPlaceholder')"
          :key="form.customerId"
          :customer-id="form.customerId"
          :allow-clear="!contract?.opportunityId"
        />
      </a-form-item>
      <a-form-item :label="t('crm.contractNo')" name="contractNo">
        <a-input v-model:value="form.contractNo" :placeholder="t('crm.contractNoPlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('crm.contractName')" name="name">
        <a-input v-model:value="form.name" :placeholder="t('crm.contractNamePlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('crm.amountYuan')" name="amount">
        <a-input-number v-model:value="form.amount" :min="0" :precision="2" style="width: 200px" />
      </a-form-item>
      <a-form-item :label="t('crm.status')" name="status">
        <a-select v-model:value="form.status" :options="statusOptions" />
      </a-form-item>
      <a-form-item :label="t('crm.signedAt')">
        <a-date-picker v-model:value="form.signedAt" show-time value-format="YYYY-MM-DDTHH:mm:ssZ" :allow-clear="!contract?.signedAt" />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
import { DatePicker as ADatePicker } from 'ant-design-vue';
// =============================================================================
// 合同新建/编辑弹窗
//
// 编辑时保留所属客户，商机选择器只查询该客户下可见的商机。
// =============================================================================

import { computed, reactive, ref, watch } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import RelationSelect from './RelationSelect.vue';

interface ContractVo {
  id: string;
  customerId: string;
  opportunityId?: string | null;
  contractNo: string;
  name: string;
  amountCents: number;
  status: string;
  signedAt?: string | null;
}

const props = defineProps<{ open: boolean; contract: ContractVo | null; customerId?: string }>();
const emit = defineEmits<{
  (e: 'update:open', v: boolean): void;
  (e: 'saved'): void;
}>();

const { t } = useI18n();
const submitting = ref(false);
const formRef = ref<FormInstance>();

const statusOptions = computed(() => [
  { label: t('crm.statusDraft'), value: 'draft' },
  { label: t('crm.statusActive'), value: 'active' },
  { label: t('crm.statusCompleted'), value: 'completed' },
  { label: t('crm.statusVoid'), value: 'void' },
]);

const form = reactive({
  customerId: undefined as string | undefined,
  opportunityId: undefined as string | undefined,
  contractNo: '',
  name: '',
  amount: 0,
  status: 'draft',
  signedAt: undefined as string | undefined,
});

const rules = {
  customerId: [{ required: true, message: t('crm.selectCustomer') }],
  contractNo: [{ required: true, max: 64, message: t('crm.contractNoRule') }],
  name: [{ required: true, max: 128, message: t('crm.oppNameRule') }],
};

// 校验也属于提交过程，防止连续点击产生两次创建或更新。
async function submit(): Promise<void> {
  if (submitting.value || !formRef.value) return;
  submitting.value = true;
  try {
    await formRef.value.validate();
  } catch {
    submitting.value = false;
    return;
  }
  try {
    if (props.contract) {
      await http.patch(`/api/crm/contracts/${props.contract.id}`, {
        opportunityId: form.opportunityId ?? null,
        contractNo: form.contractNo.trim(),
        name: form.name.trim(),
        amountCents: Math.round(form.amount * 100),
        status: form.status,
        signedAt: form.signedAt || undefined,
      });
    } else {
      await http.post('/api/crm/contracts', {
        customerId: form.customerId,
        opportunityId: form.opportunityId ?? null,
        contractNo: form.contractNo.trim(),
        name: form.name.trim(),
        amountCents: Math.round(form.amount * 100),
        status: form.status,
        signedAt: form.signedAt || undefined,
      });
    }
    message.success(t('crm.saved'));
    emit('update:open', false);
    emit('saved');
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('crm.saveFailed'));
  } finally {
    submitting.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    form.customerId = props.contract?.customerId ?? props.customerId;
    form.signedAt = props.contract?.signedAt ?? undefined;
    form.opportunityId = props.contract?.opportunityId ?? undefined;
    form.contractNo = props.contract?.contractNo ?? '';
    form.name = props.contract?.name ?? '';
    form.amount = props.contract ? props.contract.amountCents / 100 : 0;
    form.status = props.contract?.status ?? 'draft';
  },
);
</script>
