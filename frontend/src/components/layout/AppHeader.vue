<template>
  <MfaSettingsModal v-model:open="mfaOpen" />
  <a-layout-header class="header">
    <div class="header-left">
      <button
        type="button"
        class="icon-btn"
        :aria-label="t('layout.toggleSider')"
        :title="t('layout.toggleSider')"
        @click="emit('toggle')"
      >
        <MenuUnfoldOutlined v-if="collapsed" />
        <MenuFoldOutlined v-else />
      </button>

      <a-breadcrumb v-if="crumbs.length > 0" class="crumb">
        <a-breadcrumb-item v-for="(item, index) in crumbs" :key="index">{{ item }}</a-breadcrumb-item>
      </a-breadcrumb>
      <button v-if="current" type="button" class="icon-btn star" :aria-pressed="starred"
        :aria-label="starLabel" :title="starLabel" @click="toggleStar">
        <StarFilled v-if="starred" /><StarOutlined v-else />
      </button>
    </div>

    <div class="header-right">
      <QuickJump />
      <LanguageSwitch />
      <NoticePopover />
      <span class="divider" />
      <a-dropdown placement="bottomRight" :trigger="['click']">
        <button type="button" class="user-chip" :aria-label="username" aria-haspopup="menu">
          <span class="user-avatar">{{ userInitial }}</span>
          <span class="username">{{ username }}</span>
          <DownOutlined class="caret" />
        </button>
        <template #overlay>
          <a-menu class="user-menu" @click="onUserMenu">
            <a-menu-item key="password">
              <KeyOutlined />
              <span>{{ t('common.changePassword') }}</span>
            </a-menu-item>
            <a-menu-item key="security">
              <SafetyCertificateOutlined />
              <span>{{ t('common.securitySettings') }}</span>
            </a-menu-item>
            <a-menu-item key="logout" danger>
              <LogoutOutlined />
              <span>{{ t('common.logout') }}</span>
            </a-menu-item>
          </a-menu>
        </template>
      </a-dropdown>
    </div>
  </a-layout-header>
</template>

<script setup lang="ts">
// =============================================================================
// 顶栏：折叠开关 + 面包屑 + 语言/通知/用户菜单
//
// 职责：纯展示与交互转发。
// 边界：不请求菜单、不改会话；「退出」只是 emit，真正的服务端撤销与缓存清理在 LayoutView，
//       这样「撤销失败不得假退出」的规则只有一处实现。
// =============================================================================

import { computed, ref } from 'vue';
import { useRoute } from 'vue-router';
import { useI18n } from 'vue-i18n';
import {
  DownOutlined, StarOutlined, StarFilled,
  KeyOutlined,
  LogoutOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
  SafetyCertificateOutlined,
} from '@ant-design/icons-vue';
import { useSession } from '../../stores/session';
import { findMenuHit } from './menu';
import type { MenuNode } from './menu';
import LanguageSwitch from './LanguageSwitch.vue';
import { useWorkspace } from '../../features/system/useWorkspace';
import QuickJump from '../../features/system/QuickJump.vue';
import NoticePopover from './NoticePopover.vue';
import MfaSettingsModal from './MfaSettingsModal.vue';

const props = defineProps<{ menus: MenuNode[]; collapsed: boolean }>();
const emit = defineEmits<{
  (event: 'toggle'): void;
  (event: 'change-password'): void;
  (event: 'logout'): void;
}>();

const { t } = useI18n();
const { current, starred, toggleStar } = useWorkspace();
const starLabel = computed(() => t(starred.value ? 'layout.unpin' : 'layout.pin'));
const route = useRoute();
const { currentUser } = useSession();

const mfaOpen = ref(false);
const username = computed(() => currentUser.value?.username ?? '');
const userInitial = computed(() => username.value.charAt(0).toUpperCase() || 'U');

/** 面包屑：祖先链 + 当前节点；详情页按前缀归到所属列表页。 */
const crumbs = computed(() => {
  const hit = findMenuHit(props.menus, route.path);
  if (!hit) return route.path === '/' ? [t('nav.home')] : [];
  return [...hit.ancestors.map((node) => node.title), hit.node.title];
});

function onUserMenu({ key }: { key: string }): void {
  if (key === 'password') emit('change-password');
  if (key === 'security') mfaOpen.value = true;
  if (key === 'logout') emit('logout');
}
</script>

<style scoped>
.header {
  height: var(--ad-header-h);
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  padding: 0 20px;
  /* 实色顶栏：内容区在它下方滚动，毛玻璃没有可透的层次，只会显脏 */
  background: var(--ad-color-surface);
  border-bottom: 1px solid var(--ad-border);
  position: relative;
  z-index: 10;
}

.header-left {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

.icon-btn {
  width: 34px;
  height: 34px;
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 9px;
  background: transparent;
  color: var(--ad-color-text-secondary);
  font-size: 16px;
  cursor: pointer;
  transition: background 0.18s ease, color 0.18s ease;
}
.icon-btn:hover {
  background: var(--ad-color-primary-soft);
  color: var(--ad-color-primary);
}
.icon-btn:focus-visible {
  outline: 2px solid rgb(79 70 229 / 50%);
  outline-offset: 1px;
}

.crumb {
  font-size: 13px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.crumb :deep(.ant-breadcrumb li:last-child) {
  font-weight: 600;
  color: var(--ad-color-text);
}

.header-right {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
}

.star[aria-pressed="true"] { color: #b77903; background: #fff8df; }
.crumb :deep(ol) { flex-wrap: nowrap; }
.crumb :deep(li:last-child) { font-weight: 600; }

.divider {
  width: 1px;
  height: 20px;
  background: var(--ad-border);
}

/* ---- 用户胶囊 ---- */
.user-chip {
  display: flex;
  align-items: center;
  gap: 8px;
  height: 34px;
  padding: 0 10px 0 4px;
  border-radius: 999px;
  background: #fff;
  border: 1px solid var(--ad-border);
  box-shadow: 0 1px 2px rgb(16 24 40 / 6%);
  cursor: pointer;
  transition: box-shadow 0.2s ease, border-color 0.2s ease;
}
.user-chip:hover {
  border-color: rgb(79 70 229 / 40%);
  box-shadow: 0 3px 10px rgb(79 70 229 / 15%);
}
.user-avatar {
  width: 26px;
  height: 26px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  font-size: 12px;
  font-weight: 700;
  color: #fff;
  background: linear-gradient(135deg, #6366f1, var(--ad-color-primary-deep));
  /* 内圈白描边让渐变更立体，外圈淡阴影避免「贴」在胶囊上 */
  box-shadow:
    inset 0 0 0 1.5px rgb(255 255 255 / 28%),
    0 1px 4px rgb(79 70 229 / 35%);
}
.username {
  max-width: 120px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
  font-weight: 500;
  color: #334155;
}
.caret {
  font-size: 10px;
  color: #94a3b8;
}

/* 背景层渲染在 body 上，但插槽内容仍属于本组件，scoped 属性照常生效 */
.user-menu {
  min-width: 168px;
}

/* 窄屏：面包屑与用户名让位给操作区（页面标题已在 PageCard 中） */
@media (max-width: 768px) {
  .header {
    padding: 0 10px;
    gap: 8px;
  }
  .crumb,
  .username,
  .divider {
    display: none;
  }
  .header-left { gap: 2px; }
  .header-right {
    gap: 2px;
  }
  .caret { display: none; }
  .user-chip { padding: 3px; }
}
</style>
