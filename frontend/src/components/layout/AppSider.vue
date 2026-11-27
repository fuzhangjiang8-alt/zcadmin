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
    <div class="brand" :class="{ 'brand-collapsed': collapsed }">
      <span class="brand-badge">Z</span>
      <span v-if="!collapsed" class="brand-text">{{ t('common.appName') }}</span>
    </div>

    <!-- 只有菜单区滚动：品牌区与折叠宽度都保持稳定，长菜单不会把品牌顶走 -->
    <div class="menu-scroll">
      <a-menu
        mode="inline"
        theme="dark"
        :selected-keys="selectedKeys"
        :open-keys="openKeys"
        @click="onSelect"
        @open-change="onOpenChange"
      >
        <template v-for="item in menus" :key="item.id">
          <a-sub-menu v-if="item.children.length > 0" :key="item.id">
            <template #icon>
              <component :is="resolveMenuIcon(item.icon, item.path)" />
            </template>
            <template #title>{{ item.title }}</template>
            <a-menu-item v-for="child in item.children" :key="child.path">
              <template #icon>
                <component :is="resolveMenuIcon(child.icon, child.path)" />
              </template>
              <span>{{ child.title }}</span>
            </a-menu-item>
          </a-sub-menu>
          <a-menu-item v-else :key="item.path">
            <template #icon>
              <component :is="resolveMenuIcon(item.icon, item.path)" />
            </template>
            <span>{{ item.title }}</span>
          </a-menu-item>
        </template>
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
import { resolveMenuIcon } from './menu-icons';
import { findMenuHit } from './menu';
import type { MenuNode } from './menu';

const props = defineProps<{ menus: MenuNode[]; collapsed: boolean }>();

/** 展开宽度：容纳 4 个汉字的二级菜单项 + 图标。 */
const SIDER_WIDTH = 232;
/** 折叠宽度：图标 16px + 左右内边距。 */
const SIDER_COLLAPSED_WIDTH = 72;

const { t } = useI18n();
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
  // 折叠态下由 antd 主动清空，这里只记录，不覆盖缓存
  if (props.collapsed) return;
  openKeys.value = keys;
}

function onSelect({ key }: { key: string }): void {
  if (key.startsWith('/')) {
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
  height: 100vh;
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
.brand-badge {
  width: 32px;
  height: 32px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 9px;
  font-size: 15px;
  font-weight: 700;
  color: #fff;
  /* 单色相渐变：原来靛蓝→青绿的双色标记和品牌色打架 */
  background: linear-gradient(135deg, #6366f1, var(--ad-color-primary-deep));
  box-shadow: 0 4px 10px rgb(79 70 229 / 35%);
}
.brand-text {
  font-size: 15px;
  font-weight: 600;
  color: #e9edf5;
  letter-spacing: 0.4px;
}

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
  font-size: 13.5px;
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
  background: var(--ad-color-primary);
  box-shadow: 0 4px 12px rgb(79 70 229 / 30%);
}
/* 折叠态：antd 用 50% 内边距居中图标，这里保证与折叠宽度对齐 */
.sider :deep(.ant-menu-inline-collapsed) {
  width: auto;
}
</style>
