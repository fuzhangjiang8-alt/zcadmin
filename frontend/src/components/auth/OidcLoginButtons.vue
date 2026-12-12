<template>
  <!-- 企业 SSO 登录（OIDC）：按租户列出已启用的 IdP，点击整页跳转走授权码流程。 -->
  <div v-if="providers.length > 0" class="oidc-buttons">
    <a-divider>{{ t('login.oidcDivider') }}</a-divider>
    <a-button
      v-for="provider in providers"
      :key="provider.id"
      block
      size="large"
      class="oidc-btn"
      @click="startLogin(provider.id)"
    >
      {{ t('login.oidcLoginWith', { name: provider.name }) }}
    </a-button>
  </div>
</template>

<script setup lang="ts">
import { ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';

interface OidcProvider {
  id: string;
  name: string;
}
interface LoginUrl {
  authorizationUrl: string;
}

const props = defineProps<{ tenant: string }>();
const { t } = useI18n();
const providers = ref<OidcProvider[]>([]);

watch(
  () => props.tenant,
  async (tenant) => {
    const code = tenant.trim();
    if (!code) {
      providers.value = [];
      return;
    }
    try {
      providers.value = await http.get<OidcProvider[]>(
        `/api/auth/oidc/providers?tenant=${encodeURIComponent(code)}`,
      );
    } catch {
      providers.value = [];
    }
  },
  { immediate: true },
);

async function startLogin(providerId: string): Promise<void> {
  const code = props.tenant.trim();
  try {
    const resp = await http.get<LoginUrl>(
      `/api/auth/oidc/login-url?tenant=${encodeURIComponent(code)}&provider=${providerId}`,
    );
    window.location.href = resp.authorizationUrl;
  } catch {
    // 失败静默：用户可继续使用密码登录。
  }
}
</script>

<style scoped>
.oidc-buttons {
  margin-top: 16px;
}
.oidc-btn {
  margin-bottom: 8px;
}
</style>
