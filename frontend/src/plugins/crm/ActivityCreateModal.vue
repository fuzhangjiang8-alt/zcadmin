<template>
  <a-modal
    :open="open"
    :title="t('crm.newActivity')"
    :confirm-loading="submitting"
    :ok-text="t('crm.create')"
    :cancel-text="t('crm.cancel')"
    :mask-closable="false"
    @ok="submit"
    @update:open="emit('update:open', $event)"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('crm.activityType')" name="activityType">
        <a-select v-model:value="form.activityType" :options="activityTypeOptions" />
      </a-form-item>
      <a-form-item :label="t('crm.activitySubject')" name="subject">
        <a-input v-model:value="form.subject" :placeholder="t('crm.activitySubjectPlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('crm.activityContent')" name="content">
        <a-textarea v-model:value="form.content" :rows="4" :placeholder="t('crm.optional')" />
      </a-form-item>
      <a-form-item :label="t('crm.nextActionAt')" name="nextActionAt">
        <a-date-picker
          v-model:value="form.nextActionAt"
          show-time
          value-format="YYYY-MM-DDTHH:mm:ssZ"
          :placeholder="t('crm.nextActionAtPlaceholder')"
          allow-clear
          style="width: 100%"
        />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch } from 'vue';
import { message } from 'ant-design-vue';
import type { FormInstance } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { requestId } from '../request-id';

const props = defineProps<{ open: boolean; customerId: string }>();
const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
  (e: 'saved'): void;
}>();

const { t } = useI18n();
const formRef = ref<FormInstance>();
const submitting = ref(false);
const form = reactive({
  activityType: 'phone',
  subject: '',
  content: '',
  nextActionAt: undefined as string | undefined,
  idempotencyKey: '',
});
const activityTypeOptions = computed(() => [
  { label: t('crm.activityPhone'), value: 'phone' },
  { label: t('crm.activityVisit'), value: 'visit' },
  { label: t('crm.activityEmail'), value: 'email' },
  { label: t('crm.activityMeeting'), value: 'meeting' },
  { label: t('crm.activityNote'), value: 'note' },
]);
const rules = {
  activityType: [{ required: true, message: t('crm.activityTypeRequired') }],
  subject: [{ required: true, max: 128, message: t('crm.activitySubjectRule') }],
  content: [{ max: 4000, message: t('crm.activityContentRule') }],
};

function reset(): void {
  form.activityType = 'phone';
  form.subject = '';
  form.content = '';
  form.nextActionAt = undefined;
  form.idempotencyKey = requestId();
}

// 载荷变化时换新幂等键：只有"同一次提交的重复重试"才复用，避免改完内容却命中旧记录。
watch(
  () => [form.activityType, form.subject, form.content, form.nextActionAt],
  () => {
    form.idempotencyKey = requestId();
  },
);

async function submit(): Promise<void> {
  if (submitting.value) return;
  try {
    await formRef.value?.validate();
  } catch {
    return;
  }
  submitting.value = true;
  try {
    await http.post('/api/crm/activities', {
      customerId: props.customerId,
      activityType: form.activityType,
      subject: form.subject.trim(),
      content: form.content.trim(),
      nextActionAt: form.nextActionAt || null,
      idempotencyKey: form.idempotencyKey,
    });
    message.success(t('crm.activityCreated'));
    emit('update:open', false);
    emit('saved');
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('crm.activityCreateFailed'));
  } finally {
    submitting.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) reset();
  },
);
</script>
