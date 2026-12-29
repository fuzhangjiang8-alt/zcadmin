<template>
  <a-layout class="layout">
    <a class="skip" href="#workspace-main" @click.prevent="content?.focus()">{{ t('layout.skip') }}</a>
    <AppSider v-if="!narrow" :menus="menus" :collapsed="collapsed" />
    <a-drawer v-else :open="!collapsed" placement="left" :closable="false" :width="232"
      :body-style="{ padding: 0, background: 'var(--ad-sider-bg)' }" @close="collapsed = true">
      <AppSider :menus="menus" :collapsed="false" @navigate="collapsed = true" />
    </a-drawer>

    <a-layout class="main">
      <AppHeader
        :menus="menus"
        :collapsed="collapsed"
        @toggle="collapsed = !collapsed"
        @change-password="pwdOpen = true"
        @logout="onLogout"
      />

      <a-layout-content class="content">
        <a-alert v-if="menusQuery.isError.value" type="warning" show-icon :message="t('systemUi.navError')">
          <template #action><a-button size="small" @click="menusQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
        </a-alert>
        <div id="workspace-main" ref="content" tabindex="-1" class="content-inner" :class="{ 'system-page': route.path.startsWith('/system/') }">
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

import { provideWorkspace } from '../features/system/useWorkspace';
import { useNarrow } from '../composables/useNarrow';
import { computed, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import { clearSession, loadSession, useSession } from '../stores/session';
import '../features/system/system-pages.css';
import AppHeader from '../components/layout/AppHeader.vue';
import AppSider from '../components/layout/AppSider.vue';
import ChangePasswordModal from '../components/layout/ChangePasswordModal.vue';
import type { MenuNode } from '../components/layout/menu';
import { localizeMenuTree } from '../components/layout/menu-i18n';

const { t } = useI18n();
const router = useRouter();
const route = useRoute();
const { currentUser } = useSession();

// 窄屏导航改为抽屉，主内容不再永久让出图标栏宽度。
const content = ref<HTMLElement>();
const narrow = useNarrow();
const collapsed = ref(narrow.value);
watch(narrow, value => { collapsed.value = value; });
watch(
  () => route.path,
  () => {
    if (narrow.value) collapsed.value = true;
    content.value?.parentElement?.scrollTo(0, 0);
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
provideWorkspace(menus);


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
  height: 100dvh;
  background: var(--ad-color-bg);
  overflow: hidden;
}

/* 右侧主区允许收缩，避免宽表格把侧边栏挤变形 */
.skip { position: absolute; z-index: 99; top: 8px; left: 8px; transform: translateY(-160%); padding: 8px; background: white; }
.skip:focus { transform: none; }
.content-inner:focus { outline: none; }
.main {
  background: transparent;
  min-width: 0;
}

/* 唯一的滚动容器：顶栏因此天然固定，无需 sticky */
.content {
  min-height: 0;
  overflow-y: auto;
  padding: 20px 22px 22px;
}

/* 自适应铺满可用宽度：不再设最大宽度，避免宽屏下内容区两侧留白 */
.content-inner {
  width: 100%;
}

@media (max-width: 768px) {
  .content {
    padding: 14px 12px 24px;
  }
}
</style>
