<template>
  <!-- 根组件只做路由出口 + 按当前语言切换的 AntD locale + 主题令牌，不放业务逻辑。
       auto-insert-space-in-button=false：AntD 默认给两字中文按钮插空格（「导 出」「刷 新」），
       与同排四字按钮视觉不一致，统一关闭。 -->
  <a-config-provider :locale="antdLocale" :theme="theme" :auto-insert-space-in-button="false">
    <router-view />
    <StepUpModal />
  </a-config-provider>
</template>

<script setup lang="ts">
// Ant Design Vue 默认 locale 是英文，分页「Go to / Page」、日期选择器月份、
// 空状态「No Data」等都会显示英文。按 i18n 当前语言注入对应 locale：
// 切到英文时分页/日期/空态同步英文，dayjs 同步切换（语言包在 main.ts 引入）。
import { computed, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import zhCN from 'ant-design-vue/es/locale/zh_CN';
import enUS from 'ant-design-vue/es/locale/en_US';
import dayjs from 'dayjs';
import { theme } from './theme';
import StepUpModal from './features/security/StepUpModal.vue';

// 主题令牌见 theme.ts：组件级配色统一在那里，避免只改按钮导致两种蓝紫混用。
const { locale } = useI18n();
const antdLocale = computed(() => (locale.value === 'en-US' ? enUS : zhCN));

watch(
  locale,
  (value) => {
    document.documentElement.lang = value;
    dayjs.locale(value === 'en-US' ? 'en' : 'zh-cn');
  },
  { immediate: true },
);
</script>
