<template>
  <div class="unavailable-page">
    <a-result status="warning" :title="t('serviceUnavailable.title')" :sub-title="t('serviceUnavailable.description')">
      <template #extra>
        <a-button type="primary" @click="reload">{{ t('serviceUnavailable.retry') }}</a-button>
      </template>
    </a-result>
  </div>
</template>

<script setup lang="ts">
// 服务暂不可用页（5xx/网络异常）：不误踢会话（会话 Cookie 仍可能在服务端有效）。
import { useI18n } from 'vue-i18n';

const { t } = useI18n();
function reload(): void {
  window.location.reload();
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
