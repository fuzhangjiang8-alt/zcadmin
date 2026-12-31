<template>
  <div class="login-page">
    <div class="login-shell">
      <div class="brand-pane">
        <div class="identity"><BrandMark /><h1>{{ siteTitle }}</h1></div>
        <p>{{ t('layout.access') }}</p>
        <WorkspaceArt class="art" />
      </div>
      <div class="form-pane">
        <div class="form-bar">
          <span class="identity"><BrandMark />{{ siteTitle }}</span>
          <LanguageSwitch />
        </div>
        <div class="login-card">
          <template v-if="!mfaChallenge">
            <h2>{{ t('login.welcome') }}</h2>
            <p class="subtitle">{{ siteSubtitle }}</p>
          </template>
          <MfaChallengePanel
            v-if="mfaChallenge"
            :challenge-token="mfaChallenge.token"
            :setup-required="mfaChallenge.setupRequired"
            @success="finishLogin"
            @back="mfaChallenge = null"
          />
          <a-form v-else :model="form" layout="vertical" @finish="onSubmit">
            <a-form-item
              :label="t('login.username')"
              name="username"
              :rules="[{ required: true, message: t('login.usernameRequired') }]"
            >
              <a-input v-model:value="form.username" size="large" :placeholder="t('login.usernameRequired')" autocomplete="username" autocapitalize="none" spellcheck="false">
                <template #prefix><UserOutlined /></template>
              </a-input>
            </a-form-item>

            <a-form-item
              :label="t('login.password')"
              name="password"
              :rules="[{ required: true, message: t('login.passwordRequired') }]"
            >
              <a-input-password
                v-model:value="form.password"
                size="large"
                :placeholder="t('login.passwordHint')"
                autocomplete="current-password"
                @keydown="detectCaps" @keyup="detectCaps" @blur="caps = false"
              >
                <template #prefix><LockOutlined /></template>
              </a-input-password>
              <div v-if="caps" class="caps" role="status">{{ t('login.capsLock') }}</div>
            </a-form-item>

            <a-form-item :label="t('login.tenant')" name="tenant">
              <a-input v-model:value="form.tenant" size="large" :placeholder="t('login.tenantHint')" autocapitalize="none" spellcheck="false">
                <template #prefix><ApartmentOutlined /></template>
              </a-input>
            </a-form-item>

            <a-form-item
              v-if="captchaRequired"
              :label="t('login.captcha')"
              name="captchaCode"
              :rules="[{ required: true, message: t('login.captchaRequired') }]"
            >
              <div class="captcha-row">
                <a-input
                  v-model:value="form.captchaCode"
                  size="large"
                  class="captcha-input"
                  :maxlength="6"
                  :placeholder="t('login.captchaHint')"
                  autocomplete="off"
                  autocapitalize="characters"
                  spellcheck="false"
                />
                <button type="button" class="captcha-img" :title="t('login.captchaRefresh')" @click="onCaptchaClick()">
                  <img v-if="captcha" :src="captcha.image" :alt="t('login.captchaAlt')" />
                  <span v-else>{{ t('login.captchaRefresh') }}</span>
                </button>
              </div>
            </a-form-item>

            <a-alert v-if="errorMessage" type="error" :message="errorMessage" show-icon class="error" role="alert" />

            <a-button type="primary" html-type="submit" size="large" block :loading="loading" class="submit-btn">
              {{ t('login.submit') }} <ArrowRightOutlined v-if="!loading" />
            </a-button>

            <OidcLoginButtons :tenant="form.tenant" />
          </a-form>
          <p v-if="siteFooter" class="site-footer">{{ siteFooter }}</p>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 登录页（左右分栏：品牌区 + 表单）
//
// 说明：
// - 登录成功后后端会写 HttpOnly Cookie，前端不保存任何令牌；
// - 错误信息来自后端 problem+json 的 detail 字段，前端不重复维护文案。
// =============================================================================

import { computed, reactive, ref, watch, watchEffect } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../api/client';
import { useLoginCaptcha } from '../composables/useLoginCaptcha';
import { siteValue, useLoginSiteConfig } from '../composables/useSiteConfig';
import { clearSession } from '../stores/session';
import { ApartmentOutlined, ArrowRightOutlined, LockOutlined, UserOutlined } from '@ant-design/icons-vue';
import BrandMark from '../components/layout/BrandMark.vue';
import LanguageSwitch from '../components/layout/LanguageSwitch.vue';
import WorkspaceArt from '../components/auth/WorkspaceArt.vue';
import MfaChallengePanel from '../components/auth/MfaChallengePanel.vue';
import OidcLoginButtons from '../components/auth/OidcLoginButtons.vue';

interface LoginResponse {
  user: { userId: string; username: string; permissions: string[] };
  expiresAt: string;
  requiresMfa: boolean;
  mfaChallengeToken: string | null;
  mfaSetupRequired: boolean;
}

const { t } = useI18n();
const router = useRouter();
const route = useRoute();

const form = reactive({
  username: '',
  password: '',
  tenant: typeof route.query.tenant === 'string' ? route.query.tenant : '',
  captchaCode: '',
});
const loading = ref(false);

// 站点品牌：参数配置 site.* / support.*；未配置时回退 i18n 文案。
const site = useLoginSiteConfig(computed(() => form.tenant));
const siteTitle = computed(() => siteValue(site.value, 'site.title') ?? t('common.appName'));
const siteSubtitle = computed(() => siteValue(site.value, 'site.subtitle') ?? t('login.subtitle'));
const siteFooter = computed(() =>
  [
    siteValue(site.value, 'site.copyright'),
    siteValue(site.value, 'site.icp'),
    siteValue(site.value, 'support.hotline') ? `${t('login.hotline')} ${siteValue(site.value, 'support.hotline')}` : undefined,
    siteValue(site.value, 'support.email') ? `${t('login.email')} ${siteValue(site.value, 'support.email')}` : undefined,
  ]
    .filter(Boolean)
    .join(' · '),
);
watchEffect(() => {
  document.title = siteTitle.value;
});

const errorMessage = ref(route.query.oidcError ? t('login.oidcFailed') : '');
const mfaChallenge = ref<{ token: string; setupRequired: boolean } | null>(null);

/** 验证码开关与图片由组合式函数维护；加载失败才覆盖错误提示。 */
const { captchaRequired, captcha, refreshCaptcha } = useLoginCaptcha(
  () => form.tenant,
  (error) => {
    errorMessage.value = error instanceof ApiError ? error.message : t('login.captchaLoadFailed');
  },
);
// 租户变化后旧验证码与已输入内容不可用。
watch(() => form.tenant, () => { form.captchaCode = ''; });
/** 点击图片刷新验证码，同时清空旧输入。 */
function onCaptchaClick(): void {
  form.captchaCode = '';
  void refreshCaptcha();
}

const caps = ref(false);
/** 只读取键盘锁定状态，不记录按键内容。 */
function detectCaps(event: KeyboardEvent) {
  caps.value = event.getModifierState('CapsLock');
}

/** 登录或二次验证完成后清理旧会话并恢复目标页面。 */
async function finishLogin(): Promise<void> {
  clearSession();
  const redirect = typeof route.query.redirect === 'string' ? route.query.redirect : '/';
  await router.replace(redirect);
}

/** 登录成功后废弃旧身份和查询缓存，再由路由守卫重新确认当前账号。 */
async function onSubmit(): Promise<void> {
  if (loading.value) return;
  loading.value = true;
  errorMessage.value = '';

  try {
    const resp = await http.post<LoginResponse>('/api/auth/login', {
      username: form.username,
      password: form.password,
      tenant: form.tenant.trim() || null,
      captcha: captchaRequired.value && captcha.value
        ? { id: captcha.value.id, code: form.captchaCode.trim() }
        : undefined,
    });
    // MFA 两段式：密码通过但未发会话时切到挑战面板（普通校验或强制 enrollment）。
    if (resp.requiresMfa && resp.mfaChallengeToken) {
      mfaChallenge.value = { token: resp.mfaChallengeToken, setupRequired: resp.mfaSetupRequired };
      return;
    }
    await finishLogin();
  } catch (error) {
    // 验证码一次性消费：无论失败原因，重新拉取并清空输入，避免重复提交失效 id。
    if (captchaRequired.value) {
      form.captchaCode = '';
      void refreshCaptcha();
    }
    // 登录接口的 401 只可能是「凭证不对」或「连续失败被临时锁定」。
    // 后端为了不泄露账号是否存在，统一返回 sys.auth.unauthorized（文案是「未认证或会话已过期」），
    // 直接展示会让人误以为会话过期，这里换成登录场景专属提示。
    if (error instanceof ApiError && error.status === 401) {
      errorMessage.value = t('login.badCredentials');
    } else {
      errorMessage.value =
        error instanceof ApiError ? error.message : t('login.loginFailed');
    }
  } finally {
    loading.value = false;
  }
}
</script>

<style scoped>
.login-page {
  min-height: 100vh; min-height: 100dvh; display: grid; place-items: center; padding: 32px;
  background: radial-gradient(ellipse at 10% 12%, #e1e9ff, transparent 53%), #f2f5fc;
}
.login-shell {
  display: grid; grid-template-columns: 1fr 1fr; width: min(1020px, 100%); background: white;
  box-shadow: 0 26px 74px -30px #15255b50, 0 1px 5px #1e325915; border-radius: 24px; overflow: hidden;
}
.brand-pane { padding: 64px 0 20px; overflow: hidden; display: flex; flex-direction: column;
  background: radial-gradient(ellipse at 85% 85%, #3734a8, transparent 68%), linear-gradient(140deg, #101d3c, #1d2963); }
.identity { display: flex; align-items: center; gap: 12px; font-size: 16px; font-weight: 650; }
.identity svg { font-size: 36px; flex: none; }
.brand-pane .identity { color: white; margin: 0 48px; }
.brand-pane .identity svg { font-size: 44px; }
h1, h2 { font-size: 28px; font-weight: 700; line-height: 1.3; color: inherit; margin: 0; }
.brand-pane p { margin: 18px 48px 0; font-size: 16px; color: #c4d6ff; letter-spacing: .06em; }
.art { width: 100%; margin: auto; }
.form-pane { padding: 26px clamp(36px, 4.8vw, 72px) 60px; min-width: 0; }
.form-bar { display: flex; align-items: center; justify-content: flex-end; margin-bottom: 30px; }
.form-bar .identity { display: none; }
.subtitle { margin: 8px 0 28px; color: var(--ad-color-text-secondary); }
.site-footer { margin: 18px 0 0; font-size: 12px; color: var(--ad-color-text-tertiary, #94a3b8); text-align: center; word-break: break-word; }
.login-card :deep(.ant-input-prefix) { margin-right: 10px; color: #73819d; }
.login-card :deep(.ant-input-affix-wrapper) { min-height: 46px; font-size: 14px; }
.login-card :deep(.ant-form-item) { margin-bottom: 21px; }
.login-card :deep(.ant-form-item-label label) { font-weight: 500; }
.error { margin-bottom: 16px; }
.caps { color: #9c5409; font-size: 13px; }
.captcha-row { display: flex; align-items: center; gap: 10px; }
.captcha-row :deep(.ant-input) { height: 46px; }
.captcha-img { flex: none; width: 120px; height: 46px; padding: 0; border: 1px solid var(--ad-border-strong, #d8dde6);
  border-radius: 8px; background: #f2f5fc; overflow: hidden; cursor: pointer; display: grid; place-items: center; }
.captcha-img img { width: 100%; height: 100%; display: block; }
.captcha-img span { padding: 0 6px; color: var(--ad-color-text-secondary, #667085); font-size: 12px; line-height: 1.3; }
.submit-btn { height: 46px; margin-top: 6px; font-weight: 600; box-shadow: 0 6px 16px #4f46e524; }
@media (max-width: 830px) {
  .login-page { padding: 20px; }
  .login-shell { display: block; max-width: 460px; }
  .brand-pane { display: none; }
  .form-bar { justify-content: space-between; gap: 6px; }
  .form-bar .identity { display: flex; }
  .form-pane { padding: 30px 32px 42px; }
}
@media (max-width: 500px) {
  .login-page { padding: 0; background: white; align-items: start; }
  .login-shell { box-shadow: none; }
  .form-pane { padding: 26px 22px; }
  .form-bar { margin-bottom: 52px; }
}
</style>
