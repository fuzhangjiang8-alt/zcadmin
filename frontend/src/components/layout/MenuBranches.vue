<template>
  <template v-for="item in menus" :key="item.id">
    <a-sub-menu v-if="item.children.length" :key="item.id">
      <template #icon><component :is="resolveMenuIcon(item.icon, item.path)" /></template>
      <template #title>{{ item.title }}</template>
      <MenuBranches :menus="item.children" />
    </a-sub-menu>
    <a-menu-item v-else :key="item.path">
      <template #icon><component :is="resolveMenuIcon(item.icon, item.path)" /></template>
      <span>{{ item.title }}</span>
    </a-menu-item>
  </template>
</template>

<script setup lang="ts">
// 任意深度的分组与叶子共用一套渲染；分组用 ID 展开，只有叶子路径参与跳转。
import { resolveMenuIcon } from './menu-icons';
import type { MenuNode } from './menu';
defineProps<{ menus: MenuNode[] }>();
</script>
