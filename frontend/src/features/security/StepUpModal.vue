<template>
  <a-modal
    v-model:open="visible"
    :title="t('stepUp.title')"
    :confirm-loading="submitting"
    :mask-closable="false"
    @ok="submit"
    @cancel="cancelStepUp"
  >
    <p class="step-up-desc">{{ t('stepUp.description') }}</p>
    <a-form layout="vertical" @submit.prevent="submit">
      <a-form-item :label="t('stepUp.password')">
        <a-input-password
          v-model:value="password"
          autocomplete="current-password"
          @press-enter="submit"
        />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// 全局二次验证弹窗：仅做密码校验并通过 useStepUp 报告结果，重执逻辑在调用方编排。
import { ref, watch } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { cancelStepUp, completeStepUp, stepUpVisible } from '../../composables/useStepUp';

const { t } = useI18n();
const visible = stepUpVisible;
const password = ref('');
const submitting = ref(false);

watch(visible, (open) => {
  if (open) password.value = '';
});

async function submit(): Promise<void> {
  if (!password.value.trim()) return;
  submitting.value = true;
  try {
    await http.post('/api/auth/step-up', { password: password.value });
    password.value = '';
    completeStepUp();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('stepUp.failed'));
  } finally {
    submitting.value = false;
  }
}
</script>

<style scoped>
.step-up-desc {
  color: var(--text-secondary, #666);
  margin-bottom: 16px;
}
</style>
