<template>
  <div class="home">
    <div class="home-hero">
      <div>
        <h2 class="hero-title">{{ t('home.hello', { name: username || '-' }) }}</h2>
        <p class="hero-sub"><CalendarOutlined /> {{ t('workbench.heroSub', { date: today }) }}</p>
      </div>
      <a-space wrap class="hero-actions">
        <a-button v-for="action in actions" :key="action.key" class="hero-action" @click="router.push(action.to)">
          <PlusOutlined v-if="action.to.query?.create" />
          {{ t(action.labelKey) }}
        </a-button>
        <a-button v-if="riskVisible" type="primary" @click="router.push('/system/ops')">
          <DashboardOutlined /> {{ t('home.openOpsScreen') }}
        </a-button>
      </a-space>
    </div>

    <WorkspaceLinks />
    <a-tabs v-if="showOverviewTab" v-model:active-key="tab" class="home-tabs">
      <a-tab-pane key="work" :tab="t('workbench.tabWork')" />
      <a-tab-pane key="overview" :tab="t('workbench.tabOverview')" />
    </a-tabs>

    <a-alert v-if="pluginsQuery.isError.value" type="warning" :message="t(pluginsQuery.data.value ? 'common.staleData' : 'common.loadError')">
      <template #action><a-button @click="pluginsQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="pluginsQuery.isLoading.value" active />
    <template v-else-if="tab === 'work'">
      <a-row v-if="widgets.length > 0" :gutter="[16, 16]">
        <a-col v-for="widget in widgets" :key="widget.key" :xs="24" :xl="widget.span === 'full' ? 24 : 12">
          <component :is="widgetComponents[widget.key]" />
        </a-col>
      </a-row>
      <a-card v-else-if="pluginsQuery.isSuccess.value" :bordered="false">
        <a-empty :description="t('workbench.noWidgets')" />
      </a-card>
    </template>
    <AdminOverviewPanel v-else-if="riskVisible" :risk-visible="riskVisible" :plugins="pluginsQuery.data.value" />
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 首页：我的工作台
//
// 职责：问候 + 快捷操作 + 各业务插件贡献的工作台卡片（待审批、停滞商机、本月经营指标）；
//       管理员可切到「系统概览」查看原自检与登录风控。
// 边界（ADR-0017）：本文件属内核前端，不 import 任何插件组件；卡片来自插件注册表的 widgets，
//       按当前权限与后端启用插件过滤后懒加载渲染。
// =============================================================================

import { computed, defineAsyncComponent, ref, watch } from 'vue';
import type { Component } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import WorkspaceLinks from '../features/home/WorkspaceLinks.vue';
import { CalendarOutlined, DashboardOutlined, PlusOutlined } from '@ant-design/icons-vue';
import type { components } from '../types/api';
import { http } from '../api/client';
import { hasPerm, useSession } from '../stores/session';
import { frontendPlugins } from '../plugins';
import { visibleActions, visibleWidgets } from '../plugins/workbench';
import AdminOverviewPanel from '../features/home/AdminOverviewPanel.vue';

const { t, locale } = useI18n();
const router = useRouter();
const { currentUser } = useSession();

// 与路由守卫共用 enabled-plugins 缓存键，避免重复请求。
const pluginsQuery = useQuery({
  queryKey: ['enabled-plugins'],
  queryFn: ({ signal }) => http.get<components['schemas']['PluginInfoVo'][]>('/api/system/plugins', signal),
});
const enabledIds = computed(() => new Set((pluginsQuery.data.value ?? []).map((p) => p.id)));
// hasPerm 读取会话 ref，身份变化（重新登录/切租户）时以下 computed 自动重算。
const widgets = computed(() => visibleWidgets(frontendPlugins, enabledIds.value, hasPerm));
const actions = computed(() => visibleActions(frontendPlugins, enabledIds.value, hasPerm));

// 异步组件按 key 缓存，避免每次重算都创建新组件导致卡片重挂载、重复请求。
const widgetComponents: Record<string, Component> = {};
watch(
  widgets,
  (list) => {
    for (const widget of list) {
      widgetComponents[widget.key] ??= defineAsyncComponent(widget.component);
    }
  },
  { immediate: true },
);

const username = computed(() => currentUser.value?.username ?? '');
const permissions = computed(() => currentUser.value?.permissions ?? []);
const riskVisible = computed(
  () => permissions.value.includes('*') || permissions.value.includes('system:audit:list'),
);
// 只有管理员需要系统概览页签；无业务卡片的管理员默认落在概览，业务人员只看工作台。
const showOverviewTab = computed(() => riskVisible.value);
const tab = ref<'work' | 'overview'>('work');
watch(
  [widgets, riskVisible, () => pluginsQuery.isSuccess.value],
  ([list, admin, loaded]) => {
    if (loaded && admin && list.length === 0) tab.value = 'overview';
  },
  { immediate: true },
);

// 使用本地日历，避免 UTC 零点前后显示错误日期。
const today = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'full' }).format(new Date()));
</script>

<style scoped>
.home { width: 100%; }
.home-hero {
  display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap;
  position: relative; isolation: isolate; overflow: hidden; padding: 25px 28px; margin-bottom: 14px;
  border-radius: 16px; background: linear-gradient(110deg, #16244a 0%, #303284 63%, #4a44cc);
}
.home-hero::before, .home-hero::after {
  content: ''; position: absolute; width: 350px; height: 350px; border-radius: 72px; border: 1px solid #ffffff25;
  transform: rotate(38deg); right: 12%; top: -225px; box-shadow: 0 0 0 32px #ffffff08, 0 0 0 68px #ffffff06; z-index: -1;
}
.home-hero::after { top: 26px; right: 24%; }
.hero-title { margin: 0; font-size: 24px; font-weight: 650; color: #fff; overflow-wrap: anywhere; }
.hero-sub { display: flex; gap: 8px; align-items: center; margin: 6px 0 0; color: #d3ddff; font-size: 14px; }
.hero-actions :deep(.ant-btn) { height: 36px; color: white; border-color: #ffffff60; background: #ffffff15; }
.hero-actions :deep(.ant-btn:hover) { background: #ffffff30; border-color: #fff; }
.hero-actions :deep(.ant-btn-primary) { background: white; color: var(--ad-color-primary-deep); }
.hero-actions :deep(.ant-btn-primary:hover) { background: #edf0ff; }
.home-tabs { margin-bottom: 4px; }
@media (max-width: 768px) {
  .home-hero { padding: 20px; }
  .hero-title { font-size: 21px; }
}
</style>
