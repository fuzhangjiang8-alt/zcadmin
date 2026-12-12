<template>
  <!--
    个人安全设置：MFA 状态、enrollment、关闭与恢复码重生。
    边界：敏感动作（关闭/重生）先走密码 step-up；恢复码明文只在本弹窗展示一次。
  -->
  <a-modal
    :open="open"
    :title="t('mfa.enrollTitle')"
    :footer="null"
    width="560"
    @update:open="emit('update:open', $event)"
    @after-open-change="(v: boolean) => { if (v) void refetch(); }"
  >
    <a-skeleton v-if="loading" active :paragraph="{ rows: 3 }" />
    <template v-else-if="status">
      <a-descriptions :column="2" size="small" bordered>
        <a-descriptions-item :label="t('mfa.title')">
          <a-tag :color="status.enabled ? 'green' : status.required ? 'orange' : 'default'">
            {{ status.enabled ? t('mfa.enabled') : status.required ? t('mfa.required') : t('mfa.disabled') }}
          </a-tag>
          <a-tag v-if="status.setupPending" color="blue">{{ t('mfa.pending') }}</a-tag>
        </a-descriptions-item>
        <a-descriptions-item :label="t('mfa.remainingCodes')">
          {{ status.recoveryCodesRemaining }}
        </a-descriptions-item>
        <a-descriptions-item v-if="status.enrolledAt" :label="t('mfa.enrolledAt')" :span="2">
          {{ formatDateTime(status.enrolledAt) }}
        </a-descriptions-item>
      </a-descriptions>

      <!-- 未启用：enrollment -->
      <template v-if="!status.enabled">
        <p class="hint">{{ t('mfa.enrollIntro') }}</p>
        <div v-if="enrollSecret" class="enroll-box">
          <a-form-item :label="t('mfa.secretLabel')">
            <a-input v-model:value="enrollSecret" readonly />
          </a-form-item>
          <a-form-item :label="t('mfa.otpauthLabel')">
            <a-textarea v-model:value="enrollUrl" readonly :rows="2" />
          </a-form-item>
          <a-form-item :label="t('mfa.codeLabel')">
            <a-input v-model:value="confirmCode" :placeholder="t('mfa.codePlaceholder')" autocomplete="one-time-code" />
          </a-form-item>
          <a-button type="primary" block :loading="busy" @click="confirmEnroll">
            {{ t('mfa.enable') }}
          </a-button>
        </div>
        <a-button v-else type="primary" block :loading="busy" @click="startEnroll">
          {{ t('mfa.startSetup') }}
        </a-button>
      </template>

      <!-- 已启用：敏感动作（先密码 step-up） -->
      <template v-else>
        <a-form-item :label="t('mfa.passwordForSensitive')" class="sensitive-form">
          <a-input-password
            v-model:value="stepPassword"
            :placeholder="t('mfa.stepUpFirst')"
            autocomplete="current-password"
          />
        </a-form-item>
        <a-space wrap>
          <a-button :loading="busy" @click="regenerate">{{ t('mfa.regenerate') }}</a-button>
          <a-popconfirm :title="t('mfa.disableConfirm')" @confirm="disableMfa">
            <a-button danger :loading="busy">{{ t('mfa.disable') }}</a-button>
          </a-popconfirm>
        </a-space>
      </template>

      <template v-if="recoveryCodes.length > 0">
        <a-alert type="warning" show-icon :message="t('mfa.recoveryHint')" class="recovery-alert" />
        <a-typography-paragraph class="recovery-box">
          <span v-for="c in recoveryCodes" :key="c" class="recovery-code">{{ c }}</span>
        </a-typography-paragraph>
      </template>
    </template>
  </a-modal>
</template>

<script setup lang="ts">
import { ref } from 'vue';
import { formatDateTime } from '../../utils/datetime';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';

interface MfaStatus {
  enabled: boolean;
  setupPending: boolean;
  enrolledAt: string | null;
  required: boolean;
  recoveryCodesRemaining: number;
}
interface EnrollStartResponse {
  secret: string;
  otpauthUrl: string;
}

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: 'update:open', v: boolean): void }>();

const { t } = useI18n();
const busy = ref(false);
const enrollSecret = ref('');
const enrollUrl = ref('');
const confirmCode = ref('');
const stepPassword = ref('');
const recoveryCodes = ref<string[]>([]);

const { data: status, isFetching: loading, refetch } = useQuery({
  queryKey: ['mfa-status'],
  queryFn: ({ signal }) => http.get<MfaStatus>('/api/auth/mfa/status', signal),
  enabled: () => props.open,
});

function failure(error: unknown): void {
  message.error(error instanceof ApiError ? error.message : t('mfa.actionFailed'));
}

async function stepUp(): Promise<boolean> {
  if (!stepPassword.value.trim()) {
    message.warning(t('mfa.stepUpFirst'));
    return false;
  }
  await http.post('/api/auth/step-up', { password: stepPassword.value });
  return true;
}

async function startEnroll(): Promise<void> {
  busy.value = true;
  try {
    const resp = await http.post<EnrollStartResponse>('/api/auth/mfa/enroll/start');
    enrollSecret.value = resp.secret;
    enrollUrl.value = resp.otpauthUrl;
    confirmCode.value = '';
  } catch (error) {
    failure(error);
  } finally {
    busy.value = false;
  }
}

async function confirmEnroll(): Promise<void> {
  busy.value = true;
  try {
    const resp = await http.post<{ recoveryCodes: string[] }>('/api/auth/mfa/enroll/confirm', {
      code: confirmCode.value.trim(),
    });
    recoveryCodes.value = resp.recoveryCodes;
    enrollSecret.value = '';
    confirmCode.value = '';
    await refetch();
  } catch (error) {
    failure(error);
  } finally {
    busy.value = false;
  }
}

async function regenerate(): Promise<void> {
  busy.value = true;
  try {
    if (!(await stepUp())) return;
    const resp = await http.post<{ recoveryCodes: string[] }>('/api/auth/mfa/recovery/regenerate');
    recoveryCodes.value = resp.recoveryCodes;
    message.success(t('mfa.regenerated'));
    await refetch();
  } catch (error) {
    failure(error);
  } finally {
    busy.value = false;
  }
}

async function disableMfa(): Promise<void> {
  busy.value = true;
  try {
    if (!(await stepUp())) return;
    await http.post('/api/auth/mfa/disable');
    recoveryCodes.value = [];
    stepPassword.value = '';
    await refetch();
  } catch (error) {
    failure(error);
  } finally {
    busy.value = false;
  }
}
</script>

<style scoped>
.hint {
  margin: 16px 0 12px;
  color: var(--ad-color-text-secondary);
  font-size: 13px;
  line-height: 1.7;
}
.enroll-box {
  margin-top: 16px;
}
.sensitive-form {
  margin-top: 16px;
}
.recovery-alert {
  margin-top: 16px;
}
.recovery-box {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-top: 12px;
  padding: 12px;
  border: 1px solid var(--ad-border);
  border-radius: 10px;
  background: var(--ad-color-bg-layout, #f8fafc);
}
.recovery-code {
  font-family: Consolas, monospace;
  font-size: 14px;
  letter-spacing: 0.04em;
}
</style>
