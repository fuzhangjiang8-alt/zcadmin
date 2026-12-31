<template>
  <a-layout-sider
    :collapsed="collapsed"
    :width="SIDER_WIDTH"
    :collapsed-width="SIDER_COLLAPSED_WIDTH"
    :trigger="null"
    collapsible
    theme="dark"
    class="sider"
  >
    <router-link to="/" class="brand" :class="{ 'brand-collapsed': collapsed }" :aria-label="t('nav.home')" @click="emit('navigate')">
      <BrandMark class="brand-badge" />
      <span v-if="!collapsed" class="brand-text">{{ brandName }}</span>
    </router-link>

    <!-- 只有菜单区滚动：品牌区与折叠宽度都保持稳定，长菜单不会把品牌顶走 -->
    <div class="menu-scroll">
      <nav v-if="favorites.length && !collapsed" class="favorites" :aria-label="t('layout.favorites')">
        <div class="section-label"><StarFilled />{{ t('layout.favorites') }}</div>
        <router-link v-for="item in favorites" :key="item.path" :to="item.path" :title="item.title" @click="emit('navigate')">
          <component :is="resolveMenuIcon(item.icon, item.path)" /><span>{{ item.title }}</span>
        </router-link>
      </nav>
      <a-menu
        mode="inline"
        :inline-indent="17"
        theme="dark"
        :selected-keys="selectedKeys"
        :open-keys="openKeys"
        @click="onSelect"
        @open-change="onOpenChange"
      >
        <MenuBranches :menus="menus" />
      </a-menu>
    </div>
  </a-layout-sider>
</template>

<script setup lang="ts">
// =============================================================================
// 侧边栏：品牌区 + 带图标的多级菜单
//
// 职责：渲染后端下发的菜单树、维护选中/展开状态、菜单点击跳转。
// 边界：不请求菜单（由 LayoutView 加载后传入），不处理会话与退出。
//
// 关键约束：
//   - 菜单文案与图标都来自后端（title / icon），前端不硬编码，避免「前端有菜单、接口 403」；
//   - 子菜单 key 用节点 id（uuid），叶子 key 用 path，因此只有以 `/` 开头的 key 才导航；
//   - 折叠时 antd 会清空 openKeys 改用悬浮弹层，这里同步清空并在展开时恢复，
//     否则受控 openKeys 会和内部状态打架，出现「展开了但箭头不对」。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { StarFilled } from '@ant-design/icons-vue';
import { useWorkspace } from '../../features/system/useWorkspace';
import { siteValue, usePublicSiteConfig } from '../../composables/useSiteConfig';
import { resolveMenuIcon } from './menu-icons';
import BrandMark from './BrandMark.vue';
import MenuBranches from './MenuBranches.vue';
import { findMenuHit } from './menu';
import type { MenuNode } from './menu';

const emit = defineEmits<{ navigate: [] }>();
const props = defineProps<{ menus: MenuNode[]; collapsed: boolean }>();

/** 展开宽度：容纳 4 个汉字的二级菜单项 + 图标。 */
const SIDER_WIDTH = 232;
/** 折叠宽度：图标 16px + 左右内边距。 */
const SIDER_COLLAPSED_WIDTH = 72;

const { t } = useI18n();
const { favorites } = useWorkspace();
const siteConfig = usePublicSiteConfig();
/** 站点标题优先取参数配置 site.title，未配置时回退默认文案。 */
const brandName = computed(() => siteValue(siteConfig.value, 'site.title') ?? t('common.appName'));
const route = useRoute();
const router = useRouter();

const openKeys = ref<string[]>([]);
/** 折叠前的展开状态；antd 折叠时会主动清空 openKeys，恢复时要还回来。 */
const cachedOpenKeys = ref<string[]>([]);

const hit = computed(() => findMenuHit(props.menus, route.path));
const selectedKeys = computed(() => (hit.value ? [hit.value.node.path] : []));

/** 展开当前路由的所有父级，但保留用户手动展开的其他分支。 */
function revealActive(): void {
  // 折叠态下没有「展开的分组」概念，antd 改用悬浮弹层；此时写 openKeys 会直接弹出子菜单
  if (props.collapsed) return;
  const ancestors = hit.value?.ancestors ?? [];
  if (ancestors.length === 0) return;
  const ids = ancestors.map((node) => node.id);
  openKeys.value = Array.from(new Set([...openKeys.value, ...ids]));
}

function onOpenChange(keys: string[]): void {
  // 折叠时仍需让悬浮子菜单可以打开，但不覆盖折叠前的展开记录。
  openKeys.value = keys;
}

function onSelect({ key }: { key: string }): void {
  if (key.startsWith('/')) {
    emit('navigate');
    void router.push(key);
  }
}

watch(hit, () => revealActive(), { immediate: true });

watch(
  () => props.collapsed,
  (collapsed) => {
    if (collapsed) {
      cachedOpenKeys.value = openKeys.value;
      openKeys.value = [];
      return;
    }
    openKeys.value = cachedOpenKeys.value;
    revealActive();
  },
  // immediate：以折叠态首次渲染时也要清空，否则会直接弹出悬浮子菜单
  { immediate: true },
);
</script>

<style scoped>
/* ---- 侧边栏：深色品牌主题 ---- */
.sider {
  background: var(--ad-sider-bg);
  box-shadow: 1px 0 0 var(--ad-border);
  z-index: 20;
}
.sider :deep(.ant-layout-sider-children) {
  display: flex;
  flex-direction: column;
  height: 100dvh;
}

/* ---- 品牌区：固定高度，不随菜单滚动 ---- */
.brand {
  height: var(--ad-header-h);
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 16px;
  overflow: hidden;
  white-space: nowrap;
  border-bottom: 1px solid rgb(255 255 255 / 6%);
}
.brand-collapsed {
  justify-content: center;
  padding: 0;
}
.brand-badge { font-size: 34px; flex: none; }
.brand-text { font-size: 16px; font-weight: 650; color: white; text-overflow: ellipsis; overflow: hidden; }
.favorites { border-bottom: 1px solid #ffffff20; padding-bottom: 12px; margin-bottom: 10px; }
.section-label, .favorites a { display: flex; gap: 10px; align-items: center; padding: 0 17px; }
.section-label { color: #b1bed4; height: 32px; font-size: 12px; }
.section-label :deep(svg) { color: #ffd16a; }
.favorites a { color: #dce5f6; height: 36px; border-radius: 8px; }
.favorites a:hover, .favorites .router-link-exact-active { color: white; background: var(--ad-sider-item-hover-bg); }
.favorites a span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

/* ---- 菜单区：唯一的滚动容器 ---- */
.menu-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 10px 10px 18px;
  /* 隐藏滚动条避免占位，滚轮/键盘滚动仍可用 */
  scrollbar-width: none;
}
.menu-scroll::-webkit-scrollbar {
  display: none;
}

/* ---- 菜单皮肤 ----
   选择器统一带上 .ant-menu-dark：antd 的组件样式在运行时注入，同权重时后注入者胜出，
   多带一层类名才能稳定覆盖内置的深色菜单规则。 */
.sider :deep(.ant-menu-dark) {
  background: transparent;
  border-inline-end: none;
  font-size: 14px;
}
/* 子菜单容器默认用近黑的 --colorSubItemBg，与侧栏底色不同会切出一块深色方块 */
.sider :deep(.ant-menu-dark .ant-menu-sub),
.sider :deep(.ant-menu-dark .ant-menu-submenu > .ant-menu) {
  background: transparent;
}
.sider :deep(.ant-menu-dark .ant-menu-item),
.sider :deep(.ant-menu-dark .ant-menu-submenu-title) {
  height: 40px;
  line-height: 40px;
  margin: 3px 0;
  width: 100%;
  border-radius: 10px;
  color: var(--ad-sider-item);
  transition: background 0.18s ease, color 0.18s ease;
}
.sider :deep(.ant-menu-dark .ant-menu-item .anticon),
.sider :deep(.ant-menu-dark .ant-menu-submenu-title .anticon) {
  font-size: 16px;
  color: inherit;
}
.sider :deep(.ant-menu-dark .ant-menu-item:hover),
.sider :deep(.ant-menu-dark .ant-menu-submenu-title:hover) {
  color: #e9edf5;
  background: var(--ad-sider-item-hover-bg);
}
.sider :deep(.ant-menu-dark .ant-menu-submenu-open > .ant-menu-submenu-title) {
  color: #e9edf5;
}
.sider :deep(.ant-menu-dark .ant-menu-submenu-arrow) {
  color: var(--ad-sider-item);
}
.sider :deep(.ant-menu-dark .ant-menu-item-selected),
.sider :deep(.ant-menu-dark .ant-menu-item-selected:hover) {
  color: #fff;
  /* 实心品牌色：渐变胶囊在深底上过亮，也和 antd 选中态不是一套语言 */
  background: #493fd1;
  font-weight: 600;
}
/* 折叠态：antd 用 50% 内边距居中图标，这里保证与折叠宽度对齐 */
.sider :deep(.ant-menu-inline-collapsed) {
  width: auto;
}
</style>
