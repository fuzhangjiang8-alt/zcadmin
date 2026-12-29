<!-- 内存切换语言，加载失败保留表单。 -->
<template>
  <button type="button" class="language" :aria-label="t('layout.language')" :title="t('layout.language')"
    :disabled="loading" @click="toggle">
    <GlobalOutlined />{{ chinese ? 'EN' : t('layout.langZh') }}
  </button>
</template>

<script setup lang="ts">
// 登录前后共用同一个内存语言偏好，切换时不重新加载页面或清空表单。
import { computed, ref } from 'vue';
import { switchLanguage } from '../../i18n';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { GlobalOutlined } from '@ant-design/icons-vue';
const { locale, t } = useI18n();
const chinese = computed(() => locale.value === 'zh-CN');
const loading = ref(false);
async function toggle() {
  if (loading.value) return;
  loading.value = true;
  try { await switchLanguage(); }
  catch { message.error(t('common.loadError')); }
  finally { loading.value = false; }
}
</script>

<style scoped>
.language { display: inline-flex; align-items: center; gap: 6px; height: 36px; border: 0; background: transparent;
  padding: 0 9px; color: #475569; font: 600 12px/1 system-ui; border-radius: 8px; cursor: pointer; }
.language :deep(svg) { font-size: 16px; }
.language:hover { color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }
</style>
