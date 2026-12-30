// =============================================================================
// useLoginCaptcha：登录页验证码开关与图片加载
//
// 职责：按租户查询验证码开关、拉取/刷新图形验证码，并用请求代次丢弃过期响应，
//       避免切租户或连点刷新时旧图片回填。
// 边界：不渲染 UI、不提交登录；失败文案由调用方注入的错误回调展示。
// =============================================================================

import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { http } from '../api/client';

interface LoginOptions {
  captchaEnabled: boolean;
}

/** 图文验证码：一次性标识与可直接用于 img src 的 SVG data URI。 */
export interface CaptchaChallenge {
  id: string;
  image: string;
  expiresAt: string;
}

/** 把租户编码拼成查询串；未填写时走后端单租户默认。 */
function tenantQuery(tenantCode: string): string {
  const code = tenantCode.trim();
  return code ? `?tenant=${encodeURIComponent(code)}` : '';
}

/**
 * 管理登录验证码状态。
 *
 * @param tenant 读取当前租户编码的 getter（租户变化会防抖重查开关）
 * @param onError 验证码加载失败回调，由页面映射为界面提示
 */
export function useLoginCaptcha(tenant: () => string, onError: (error: unknown) => void) {
  const captchaRequired = ref(false);
  const captcha = ref<CaptchaChallenge | null>(null);
  let optionsSeq = 0;
  let captchaSeq = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** 拉取一张新验证码；仅开启验证码时才有请求。 */
  async function refreshCaptcha(): Promise<void> {
    if (!captchaRequired.value) return;
    const seq = ++captchaSeq;
    try {
      const data = await http.get<CaptchaChallenge>('/api/auth/captcha' + tenantQuery(tenant()));
      if (seq === captchaSeq) captcha.value = data;
    } catch (error) {
      if (seq !== captchaSeq) return;
      captcha.value = null;
      onError(error);
    }
  }

  /** 查询验证码开关；未填写租户的多租户部署由后端返回错误，此处按关闭处理。 */
  async function loadOptions(): Promise<void> {
    const seq = ++optionsSeq;
    try {
      const options = await http.get<LoginOptions>('/api/auth/login-options' + tenantQuery(tenant()));
      if (seq !== optionsSeq) return;
      captchaRequired.value = !!options?.captchaEnabled;
    } catch {
      if (seq !== optionsSeq) return;
      captchaRequired.value = false;
    }
    if (captchaRequired.value) await refreshCaptcha();
    else {
      captchaSeq++;
      captcha.value = null;
    }
  }

  watch(tenant, () => {
    clearTimeout(timer);
    timer = setTimeout(() => void loadOptions(), 300);
  });
  onMounted(() => void loadOptions());
  onBeforeUnmount(() => clearTimeout(timer));

  return { captchaRequired, captcha, refreshCaptcha };
}
