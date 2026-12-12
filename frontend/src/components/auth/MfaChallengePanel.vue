<template>
  <!--
    登录第二段：普通 MFA 校验，或策略强制时的 enrollment。
    边界：只处理挑战令牌对应的这一段登录；成功后由父页面统一收尾（清会话缓存并跳转）。
  -->
  <div>
    <h2 class="form-title">{{ t('mfa.title') }}</h2>
    <p class="form-subtitle">{{ setupRequired ? t('mfa.setupRequired') : t('mfa.subtitle') }}</p>

    <template v-if="setupRequired && stage === 'intro'">
      <p class="hint">{{ t('mfa.setupIntro') }}</p>
      <a-button type="primary" size="large" block :loading="busy" @click="startSetup">
        {{ t('mfa.startSetup') }}
      </a-button>
    </template>

    <template v-else-if="setupRequired && stage === 'confirm'">
      <a-form layout="vertical">
        <a-form-item :label="t('mfa.secretLabel')">
          <a-input-group compact>
            <a-input v-model:value="secret" readonly style="width: calc(100% - 64px)" />
            <a-button @click="copy(secret)">{{ t('mfa.copy') }}</a-button>
          </a-input-group>
        </a-form-item>
        <a-form-item :label="t('mfa.otpauthLabel')">
          <a-textarea v-model:value="otpauthUrl" readonly :rows="2" />
        </a-form-item>
        <a-form-item :label="t('mfa.codeLabel')">
          <a-input
            v-model:value="code"
            size="large"
            :placeholder="t('mfa.codePlaceholder')"
            autocomplete="one-time-code"
            inputmode="numeric"
            @press-enter="confirmSetup"
          />
        </a-form-item>
      </a-form>
      <a-alert v-if="errorMessage" type="error" :message="errorMessage" show-icon class="error" />
      <a-button type="primary" size="large" block :loading="busy" @click="confirmSetup">
        {{ t('mfa.confirmEnable') }}
      </a-button>
    </template>

    <template v-else-if="setupRequired && stage === 'recovery'">
      <a-alert type="warning" show-icon :message="t('mfa.recoveryHint')" class="error" />
      <a-typography-paragraph class="recovery-box">
        <span v-for="c in recoveryCodes" :key="c" class="recovery-code">{{ c }}</span>
      </a-typography-paragraph>
      <a-button type="primary" size="large" block @click="emit('back')">
        {{ t('mfa.savedRecovery') }}
      </a-button>
    </template>

    <template v-else>
      <a-form layout="vertical">
        <a-form-item :label="t('mfa.codeLabel')">
          <a-input
            v-model:value="code"
            size="large"
            :placeholder="t('mfa.codePlaceholder')"
            autocomplete="one-time-code"
            @press-enter="submitVerify"
          />
        </a-form-item>
      </a-form>
      <a-alert v-if="errorMessage" type="error" :message="errorMessage" show-icon class="error" />
      <a-button type="primary" size="large" block :loading="busy" @click="submitVerify">
        {{ t('mfa.verify') }}
      </a-button>
    </template>

    <a-button type="link" block class="back-btn" @click="emit('back')">
      {{ t('mfa.backToLogin') }}
    </a-button>
  </div>
</template>

<script setup lang="ts">
import { ref } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';

interface EnrollStartResponse {
  secret: string;
  otpauthUrl: string;
}
interface EnrollConfirmResponse {
  recoveryCodes: string[];
}

const props = defineProps<{ challengeToken: string; setupRequired: boolean }>();
const emit = defineEmits<{ (e: 'success'): void; (e: 'back'): void }>();

const { t } = useI18n();
const stage = ref<'intro' | 'confirm' | 'recovery' | 'verify'>(props.setupRequired ? 'intro' : 'verify');
const busy = ref(false);
const code = ref('');
const secret = ref('');
const otpauthUrl = ref('');
const recoveryCodes = ref<string[]>([]);
const errorMessage = ref('');

function failure(error: unknown, fallbackKey: string): string {
  if (error instanceof ApiError && error.status === 401) return t('mfa.invalidCode');
  return error instanceof ApiError ? error.message : t(fallbackKey);
}

async function copy(text: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    message.success(t('mfa.copied'));
  } catch {
    // Clipboard API 不可用时忽略，用户可手动选中复制。
  }
}

async function startSetup(): Promise<void> {
  busy.value = true;
  errorMessage.value = '';
  try {
    const resp = await http.post<EnrollStartResponse>('/api/auth/mfa/enroll/start-setup', {
      challengeToken: props.challengeToken,
    });
    secret.value = resp.secret;
    otpauthUrl.value = resp.otpauthUrl;
    stage.value = 'confirm';
  } catch (error) {
    errorMessage.value = failure(error, 'mfa.setupFailed');
  } finally {
    busy.value = false;
  }
}

async function confirmSetup(): Promise<void> {
  busy.value = true;
  errorMessage.value = '';
  try {
    const resp = await http.post<EnrollConfirmResponse>('/api/auth/mfa/enroll/confirm-setup', {
      challengeToken: props.challengeToken,
      code: code.value.trim(),
    });
    recoveryCodes.value = resp.recoveryCodes;
    code.value = '';
    stage.value = 'recovery';
  } catch (error) {
    errorMessage.value = failure(error, 'mfa.setupFailed');
  } finally {
    busy.value = false;
  }
}

async function submitVerify(): Promise<void> {
  busy.value = true;
  errorMessage.value = '';
  try {
    await http.post('/api/auth/mfa/verify', {
      challengeToken: props.challengeToken,
      code: code.value.trim(),
    });
    emit('success');
  } catch (error) {
    errorMessage.value = failure(error, 'mfa.verifyFailed');
  } finally {
    busy.value = false;
  }
}
</script>

<style scoped>
.hint {
  color: var(--ad-color-text-secondary);
  font-size: 13px;
  line-height: 1.7;
}
.error {
  margin-bottom: 16px;
}
.back-btn {
  margin-top: 8px;
}
.recovery-box {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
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
