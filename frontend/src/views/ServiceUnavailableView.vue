<template>
  <div class="unavailable-page">
    <a-result status="warning" :title="t('serviceUnavailable.title')"
      :sub-title="t(disconnected ? 'serviceUnavailable.disconnected' : 'serviceUnavailable.description')">
      <template #extra>
        <a-button type="primary" @click="reload">{{ t('serviceUnavailable.retry') }}</a-button>
      </template>
    </a-result>
  </div>
</template>

<script setup lang="ts">
// 服务暂不可用页（5xx/网络异常）：不误踢会话（会话 Cookie 仍可能在服务端有效）。
import { useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';

const { t } = useI18n();
const router = useRouter();
const disconnected = window.history.state?.disconnected === true;
/** 只重试原页面的访问守卫，不重新提交登录或其他写操作。 */
function reload(): void {
  const target = window.history.state?.retryPath;
  void router.replace(typeof target === 'string' && target.startsWith('/') && !target.startsWith('//') ? target : '/');
}
</script>

<style scoped>
.unavailable-page {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100vh;
}
</style>
