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

import { computed, onMounted, ref, watch } from 'vue';
import { useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { message } from 'ant-design-vue';
import { ApiError, http } from '../api/client';
import { clearSession, loadSession, useSession } from '../stores/session';
import AppHeader from '../components/layout/AppHeader.vue';
import AppSider from '../components/layout/AppSider.vue';
import ChangePasswordModal from '../components/layout/ChangePasswordModal.vue';
import type { MenuNode } from '../components/layout/menu';

const { t } = useI18n();
const router = useRouter();
const { currentUser } = useSession();

const menus = ref<MenuNode[]>([]);
const collapsed = ref(false);
const pwdOpen = ref(false);

const mustChange = computed(() => currentUser.value?.mustChangePassword ?? false);
watch(
  currentUser,
  (user) => {
    if (user?.mustChangePassword) pwdOpen.value = true;
  },
  { immediate: true },
);

async function load(): Promise<void> {
  try {
    const [, menuTree] = await Promise.all([
      loadSession(),
      http.get<MenuNode[]>('/api/system/menus'),
    ]);
    menus.value = menuTree;
  } catch {
    message.error(t('layout.menuLoadFailed'));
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
