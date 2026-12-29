<!-- 一次收退款操作对应一个弹窗实例；失败保留输入和请求编号，不自动重放。 -->
<template>
  <a-modal open :title="t(refund ? 'tenants.refundTitle' : 'tenants.paymentTitle')" :confirm-loading="saving"
    :closable="!saving" :mask-closable="false" :keyboard="!saving" :cancel-button-props="{ disabled: saving }"
    :ok-button-props="{ disabled: !valid }" @cancel="!saving && emit('close')" @ok="save">
    <a-alert type="info" :message="t('tenants.billBalance', { tenant: bill.tenantName, month: bill.billMonth.slice(0, 7),
      currency: bill.currency, total: bill.totalCents, paid: bill.paidCents, due: bill.totalCents - bill.paidCents })" />
    <a-form layout="vertical" :disabled="saving">
      <a-form-item :label="t(refund ? 'tenants.refundAmount' : 'tenants.paymentAmount')" required>
        <a-input-number v-model:value="amount" :min="1" :max="limit" :precision="0" style="width: 100%" />
      </a-form-item>
      <a-form-item v-if="refund" :label="t('tenants.refundReason')" required><a-input v-model:value="reason" /></a-form-item>
      <template v-else>
        <a-form-item :label="t('tenants.method')">
          <a-select v-model:value="method">
            <a-select-option value="bank">{{ t('tenants.methodBank') }}</a-select-option>
            <a-select-option value="cash">{{ t('tenants.methodCash') }}</a-select-option>
            <a-select-option value="other">{{ t('tenants.methodOther') }}</a-select-option>
          </a-select>
        </a-form-item>
        <a-form-item :label="t('tenants.reference')"><a-input v-model:value="reference" /></a-form-item>
      </template>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { entryLimit, newEntryId } from './bill-entry';
import type { TenantBillRow } from './types';

const props = defineProps<{ bill: TenantBillRow; refund: boolean }>();
const emit = defineEmits<{ close: []; saved: [] }>();
const { t } = useI18n();
const limit = entryLimit(props.bill, props.refund);
const amount = ref(limit);
const method = ref('bank');
const reference = ref('');
const reason = ref('');
const saving = ref(false);
const requestId = newEntryId();
const valid = computed(() => Number.isSafeInteger(amount.value) && amount.value > 0 && amount.value <= limit
  && (!props.refund || !!reason.value.trim()));

/** 同一次操作无论重试多少次均使用原请求编号，冲突时不擅自创建第二笔流水。 */
async function save() {
  if (saving.value) return;
  if (!valid.value) return message.warning(t('tenants.billInvalid'));
  saving.value = true;
  try {
    const fields = props.refund ? { reason: reason.value.trim() } : { method: method.value, reference: reference.value.trim() || null };
    await http.post(`/api/system/tenants/bills/${props.bill.id}/${props.refund ? 'refunds' : 'payments'}`,
      { requestId, amountCents: amount.value, ...fields });
    message.success(t(props.refund ? 'tenants.refundSaved' : 'tenants.paymentSaved'));
    emit('saved');
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t(props.refund ? 'tenants.refundFailed' : 'tenants.paymentFailed'));
  } finally {
    saving.value = false;
  }
}
</script>
