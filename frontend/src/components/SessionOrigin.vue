<!-- 展示 UA 所属的会话环境，不把它当作某条业务数据的原始提交端。 -->
<template>
  <!-- PAT 和应用凭据没有登录会话，即使请求声明浏览器也不标成浏览器会话。 -->
  <span v-if="operationSource(detail) === 'api'">—</span>
  <a-tooltip v-else :title="(ua || '—') + ' · ' + t('origin.hint')">
    <span><a-tag :color="colors[source]">{{ t('origin.' + source) }}</a-tag>
    {{ formatUserAgent(ua) }}</span>
  </a-tooltip>
</template>
<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { formatUserAgent, operationSource, sessionSource } from '../utils/user-agent';
const props = defineProps<{ ua?: string | null; detail?: Record<string, unknown> | null }>();
const { t } = useI18n();
const source = computed(() => sessionSource(props.ua));
const colors = { browser: 'blue', desktop: 'purple', mobile: 'cyan', unknown: 'default' };
</script>
