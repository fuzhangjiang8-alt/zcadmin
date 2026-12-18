<template>
  <div class="home">
    <div class="home-hero">
      <div>
        <h2 class="hero-title">{{ t('home.hello', { name: username || '-' }) }}</h2>
        <p class="hero-sub">{{ t('workbench.heroSub', { date: today }) }}</p>
      </div>
      <a-space wrap>
        <a-button v-for="action in actions" :key="action.key" class="hero-action" @click="router.push(action.to)">
          <PlusOutlined v-if="action.to.query?.create" />
          {{ t(action.labelKey) }}
        </a-button>
        <a-button v-if="riskVisible" type="primary" @click="router.push('/system/ops')">
          {{ t('home.openOpsScreen') }}
        </a-button>
      </a-space>
    </div>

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
    <AdminOverviewPanel v-else :risk-visible="riskVisible" />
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
import { PlusOutlined } from '@ant-design/icons-vue';
import { http } from '../api/client';
import { hasPerm, useSession } from '../stores/session';
import { frontendPlugins } from '../plugins';
import { visibleActions, visibleWidgets } from '../plugins/workbench';
import AdminOverviewPanel from '../features/home/AdminOverviewPanel.vue';

const { t } = useI18n();
const router = useRouter();
const { currentUser } = useSession();

// 与路由守卫共用 enabled-plugins 缓存键，避免重复请求。
const pluginsQuery = useQuery({
  queryKey: ['enabled-plugins'],
  queryFn: ({ signal }) => http.get<{ id: string }[]>('/api/system/plugins', signal),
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
const today = new Intl.DateTimeFormat('sv-SE').format(new Date());
</script>

<style scoped>
.home { width: 100%; }
.home-hero {
  display: flex;
  justify-content: space-between;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  padding: 22px 26px;
  margin-bottom: 16px;
  border-radius: var(--ad-radius-md);
  color: #f8fafc;
  /* 单色相渐变：原来靛蓝→青绿的三色渐变会把中间段压成脏灰紫 */
  background: linear-gradient(120deg, #312e81 0%, #4338ca 100%);
  box-shadow: 0 12px 32px -14px rgb(49 46 129 / 55%);
}
.hero-title { margin: 0; font-size: 22px; font-weight: 700; color: #fff; }
.hero-sub { margin: 4px 0 0; font-size: 13px; color: #ccd2fb; }
.hero-action { background: rgb(255 255 255 / 12%); border-color: rgb(255 255 255 / 28%); color: #fff; }
.hero-action:hover { background: rgb(255 255 255 / 22%) !important; color: #fff !important; }
.home-tabs { margin-bottom: 4px; }
</style>
