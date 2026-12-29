<template>
  <nav v-if="links.length" class="shortcuts" :aria-label="t('layout.shortcuts')">
    <strong>{{ t('layout.shortcuts') }}</strong>
    <router-link v-for="item in links" :key="item.path" :to="item.path" :title="item.title">
      <component :is="resolveMenuIcon(item.icon, item.path)" />
      <span class="name">{{ item.title }}</span>
      <StarFilled v-if="pinned.has(item.path)" class="gold" :aria-label="t('layout.favorites')" />
    </router-link>
    <a-tooltip :title="t('layout.pinHint')">
      <button type="button" :aria-label="t('layout.pinHint')"><QuestionCircleOutlined /></button>
    </a-tooltip>
  </nav>
</template>

<script setup lang="ts">
// 首页只从当前授权导航中选取入口，优先使用星标，再按最近访问与菜单顺序补齐。
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { QuestionCircleOutlined, StarFilled } from '@ant-design/icons-vue';
import { useWorkspace } from '../system/useWorkspace';
import { resolveMenuIcon } from '../../components/layout/menu-icons';
const { t } = useI18n();
const { favorites, pages, recent } = useWorkspace();
const pinned = computed(() => new Set(favorites.value.map(item => item.path)));
const links = computed(() => {
  const available = new Map(pages.value.map(item => [item.path, item]));
  available.delete('/');
  const paths = new Set([...pinned.value, ...recent.value, ...available.keys()]);
  return [...paths].flatMap(path => available.get(path) ?? []).slice(0, 5);
});
</script>

<style scoped>
.shortcuts { display: flex; align-items: center; flex-wrap: wrap; gap: 8px 14px; margin-bottom: 16px;
  padding: 12px 18px; border: 1px solid var(--ad-border); border-radius: var(--ad-radius-md); background: white; }
.shortcuts strong { padding-right: 12px; border-right: 1px solid var(--ad-border); }
a, button { display: flex; align-items: center; gap: 9px; color: var(--ad-color-text); padding: 8px 10px;
  background: transparent; border: none; border-radius: 8px; max-width: 100%; }
.name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
a :deep(.anticon) { color: var(--ad-color-primary); font-size: 17px; }
a .gold { color: #c77b07; font-size: 12px; }
button { margin-left: auto; color: var(--ad-color-text-secondary); cursor: help; }
a:hover, button:hover { color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }
@media (max-width: 768px) {
  .shortcuts { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px; padding: 8px 12px; }
  .shortcuts strong { border: none; padding-left: 8px; }
  button { grid-area: 1 / 2; }
}
</style>
