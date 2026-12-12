<template>
  <a-layout class="layout">
    <AppSider :menus="menus" :collapsed="collapsed" />

    <a-layout class="main">
      <AppHeader
        :menus="menus"
        :collapsed="collapsed"
        @toggle="collapsed = !collapsed"
        @change-password="pwdOpen = true"
        @logout="onLogout"
      />

      <a-layout-content class="content">
        <div class="content-inner">
          <router-view />
        </div>
      </a-layout-content>
    </a-layout>
  </a-layout>

  <ChangePasswordModal v-model:open="pwdOpen" :must-change="mustChange" />
</template>

<script setup lang="ts">
// =============================================================================
// 后台布局外壳（侧边栏 + 顶栏 + 内容区）
//
// 关键设计：
//   - 菜单来自后端 `/api/system/menus`，前端不硬编码；后端已按用户权限过滤，
//     前端只负责渲染，避免「前端有菜单、接口 403」的错位；
//   - 本文件只做装配与会话编排：侧栏在 components/layout/AppSider，
//     顶栏在 components/layout/AppHeader，改视觉不必碰会话逻辑；
//   - 退出必须等服务端撤销成功后才清理本地身份，失败保留当前页面，避免假退出。
// =============================================================================

import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import { clearSession, loadSession, useSession } from '../stores/session';
import AppHeader from '../components/layout/AppHeader.vue';
import AppSider from '../components/layout/AppSider.vue';
import ChangePasswordModal from '../components/layout/ChangePasswordModal.vue';
import type { MenuNode } from '../components/layout/menu';
import { localizeMenuTree } from '../components/layout/menu-i18n';

const { t } = useI18n();
const router = useRouter();
const route = useRoute();
const { currentUser } = useSession();

// 窄屏（≤768px）默认折叠为图标栏：展开的 232px 侧栏在手机上会把内容区挤到 ~130px。
// 视口跨越断点时自动切换；窄屏下切换路由后自动收起，避免展开的侧栏遮挡新页面。
const narrowQuery = window.matchMedia('(max-width: 768px)');
const collapsed = ref(narrowQuery.matches);
function onViewportChange(event: MediaQueryListEvent): void {
  collapsed.value = event.matches;
}
narrowQuery.addEventListener('change', onViewportChange);
onBeforeUnmount(() => narrowQuery.removeEventListener('change', onViewportChange));
watch(
  () => route.path,
  () => {
    if (narrowQuery.matches) collapsed.value = true;
  },
);
const pwdOpen = ref(false);

const mustChange = computed(() => currentUser.value?.mustChangePassword ?? false);
watch(
  currentUser,
  (user) => {
    if (user?.mustChangePassword) pwdOpen.value = true;
  },
  { immediate: true },
);

// 菜单走 vue-query（与其他服务端数据同一缓存与取消语义）；
// 身份仍由 loadSession 负责（守卫已加载时为命中缓存的空操作）。
const menusQuery = useQuery({
  queryKey: ['session-menus'],
  queryFn: ({ signal }) => http.get<MenuNode[]>('/api/system/menus', signal),
});
const menus = computed(() => localizeMenuTree(menusQuery.data.value ?? [], t));
watch(menusQuery.error, (error) => {
  if (error) message.error(t('layout.menuLoadFailed'));
});

async function load(): Promise<void> {
  try {
    await loadSession();
  } catch {
    // 守卫会处理未登录跳转；此处仅保留 mustChange 弹窗依赖的身份加载。
  }
}

/** 服务端撤销成功后才清理身份；失败保留当前页面并提示重试，避免假退出。 */
async function onLogout(): Promise<void> {
  try {
    await http.post('/api/auth/logout');
    clearSession();
    await router.replace('/login');
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('common.logoutFailed'));
  }
}

onMounted(load);
</script>

<style scoped>
/* 整页锁定视口高度：侧边栏与顶栏固定，只有内容区滚动 */
.layout {
  height: 100vh;
  overflow: hidden;
}

/* 右侧主区允许收缩，避免宽表格把侧边栏挤变形 */
.main {
  min-width: 0;
}

/* 唯一的滚动容器：顶栏因此天然固定，无需 sticky */
.content {
  height: calc(100vh - var(--ad-header-h));
  overflow-y: auto;
  padding: 20px 24px 32px;
}

/* 超宽屏下限制阅读宽度并居中，避免表格被拉成一条长线 */
.content-inner {
  width: 100%;
  max-width: 1600px;
  margin: 0 auto;
}

@media (max-width: 768px) {
  .content {
    padding: 14px 12px 24px;
  }
}
</style>
