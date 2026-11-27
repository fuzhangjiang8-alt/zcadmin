<template>
  <a-modal
    v-model:open="open"
    :title="t('notices.publishTitle')"
    :confirm-loading="submitting"
    :ok-text="t('notices.okPublish')"
    :cancel-text="t('notices.cancel')"
    @ok="submit"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('notices.titleLabel')" name="title">
        <a-input v-model:value="form.title" :placeholder="t('notices.titlePlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('notices.level')" name="level">
        <a-select v-model:value="form.level" :options="levelOptions" />
      </a-form-item>
      <a-form-item :label="t('notices.content')" name="content">
        <a-textarea v-model:value="form.content" :rows="5" :placeholder="t('notices.contentPlaceholder')" />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 发布通知弹窗
//
// 职责：收集标题/级别/正文并提交，成功后通知父级刷新列表。
// 边界：不做列表与权限判断（按钮的 v-perm 在外层）；正文按纯文本提交，前端不渲染 HTML。
// =============================================================================

import { computed, reactive, ref, watch } from 'vue';
import { useMutation, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (event: 'update:open', value: boolean): void }>();

const { t } = useI18n();
const queryClient = useQueryClient();

const open = computed({
  get: () => props.open,
  set: (value: boolean) => emit('update:open', value),
});

const submitting = ref(false);
const formRef = ref<FormInstance>();
const form = reactive({ title: '', level: 'info', content: '' });

const levelOptions = computed(() => [
  { label: t('notices.levelInfo'), value: 'info' },
  { label: t('notices.levelSuccess'), value: 'success' },
  { label: t('notices.levelWarning'), value: 'warning' },
  { label: t('notices.levelError'), value: 'error' },
]);

const rules = {
  title: [{ required: true, max: 200, message: t('notices.titleRule') }],
  content: [{ required: true, message: t('notices.contentRequired') }],
};

const publishMutation = useMutation({
  mutationFn: () =>
    http.post('/api/system/notices', {
      title: form.title.trim(),
      level: form.level,
      content: form.content.trim(),
    }),
  onSuccess: () => {
    message.success(t('notices.published'));
    open.value = false;
    void queryClient.invalidateQueries({ queryKey: ['notices'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('notices.publishFailed'));
  },
  onSettled: () => {
    submitting.value = false;
  },
});

async function submit(): Promise<void> {
  try {
    await formRef.value?.validate();
  } catch {
    return;
  }
  submitting.value = true;
  publishMutation.mutate();
}

// 每次打开都重置表单，避免上一次的正文残留
watch(
  () => props.open,
  (visible) => {
    if (!visible) return;
    form.title = '';
    form.level = 'info';
    form.content = '';
  },
);
</script>
