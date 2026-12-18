<template>
  <button type="button" class="jump" :aria-label="t('systemUi.jump')" aria-haspopup="dialog" @click="show">
    <SearchOutlined /><span>{{ t('systemUi.jump') }}</span><kbd>{{ shortcut }}</kbd>
  </button>
  <a-modal v-model:open="open" :title="t('systemUi.jumpLabel')" :width="550" :footer="null" :body-style="{ paddingTop: '6px' }">
    <input ref="field" v-model="input" class="find" :aria-label="t('systemUi.jump')" :placeholder="t('systemUi.hint')"
      role="combobox" aria-expanded="true" aria-controls="quick-results" :aria-activedescendant="rows.length ? 'jump-' + active : undefined"
      autocomplete="off" @keydown="onKey" />
    <div id="quick-results" role="listbox" :aria-label="t('systemUi.results')" class="results">
      <template v-for="(row, index) in rows" :key="row.item.path + !!row.item.create">
        <div v-if="rows[index - 1]?.group !== row.group" class="label" role="presentation">{{ t('systemUi.' + row.group) }}</div>
        <button :id="'jump-' + index" role="option" type="button" tabindex="-1" :aria-selected="active === index"
          class="target" @mousemove="active = index" @click="go(row.item)">
          <PlusOutlined v-if="row.item.create" /><component :is="resolveMenuIcon(row.item.icon, row.item.path)" v-else />
          <span>{{ row.item.title }}</span>
          <small>{{ row.item.parent }}</small><EnterOutlined v-if="active === index" />
        </button>
      </template>
      <p v-if="!rows.length" class="empty">{{ t('systemUi.none') }}</p>
    </div>
    <div class="keys">{{ t('systemUi.keys') }}</div>
  </a-modal>
</template>

<script setup lang="ts">
// 本地快捷导航：历史只保存本次会话的菜单路径；权限/语言变化后从最新菜单重建结果。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute, useRouter } from 'vue-router';
import { EnterOutlined, PlusOutlined, SearchOutlined } from '@ant-design/icons-vue';
import { resolveMenuIcon } from '../../components/layout/menu-icons';
import type { MenuNode } from '../../components/layout/menu';
import { hasPerm, useSession } from '../../stores/session';
import { createLabel } from './createEntry';
import { searchPages } from '../../i18n/menu-search';
import { menuPages, relatedPaths, type Destination } from './navigation';

const props = defineProps<{ menus: MenuNode[] }>();
const { t } = useI18n();
const { currentUser } = useSession();
const route = useRoute();
const router = useRouter();
const open = ref(false);
const field = ref<HTMLInputElement>();
const input = ref('');
const active = ref(0);
const recent = ref<string[]>([]);
const shortcut = /Mac/.test(navigator.platform) ? '⌘ K' : 'Ctrl K';
const pages = computed(() => menuPages(props.menus).filter(item => {
  if (!item.path.startsWith('/') || item.path.startsWith('//')) return false;
  const dest = router.resolve(item.path);
  const perm = dest.meta.perm;
  return !!dest.name && (typeof perm !== 'string' || hasPerm(perm));
}));
watch(currentUser, () => { recent.value = []; open.value = false; });
watch([pages, () => route.path], ([items, path]) => {
  const available = recent.value.filter(p => p !== path && items.some(item => item.path === p));
  recent.value = (items.some(item => item.path === path) ? [path, ...available] : available).slice(0, 5);
}, { immediate: true });

// 最近访问和相关功能不重复；没有输入时仍能浏览其余可用页面和当前页面的新建操作。
const rows = computed(() => {
  const actions = pages.value.flatMap(item => {
    const label = createLabel(item.path);
    return label ? [{ ...item, title: t(label), parent: item.title, create: true }] : [];
  });
  if (input.value.trim()) return searchPages([...pages.value, ...actions], input.value).map(item => ({ item, group: 'results' }));
  const remaining = new Map(pages.value.map(item => [item.path, item]));
  remaining.delete(route.path);
  const list: { item: Destination; group: string }[] = actions.filter(item => item.path === route.path)
    .map(item => ({ item, group: 'current' }));
  for (const [group, paths] of [['recent', recent.value], ['related', relatedPaths(route.path)]] as const) {
    for (const path of paths) {
      const item = remaining.get(path);
      if (item) { list.push({ item, group }); remaining.delete(path); }
    }
  }
  return list.concat([...remaining.values()].map(item => ({ item, group: 'pages' })));
});
watch(rows, () => { active.value = 0; document.getElementById('quick-results')?.scrollTo(0, 0); });

/** 必改密码或正在编辑弹窗时不抢占焦点。 */
function show() {
  if (currentUser.value?.mustChangePassword) return;
  const overlays = document.querySelectorAll<HTMLElement>('.ant-modal-wrap, .ant-drawer-open');
  if (Array.from(overlays).some(el => el.getClientRects().length)) return;
  input.value = '';
  active.value = 0;
  open.value = true;
  void nextTick(() => field.value?.focus());
}
function go(item: Destination) {
  open.value = false;
  void router.push({ path: item.path, query: item.create ? { create: '1' } : {} });
}
/** 输入法确认候选词时不能误触跳转。 */
function onKey(e: KeyboardEvent) {
  if (e.isComposing || !rows.value.length) return;
  if (e.key === 'Enter') { e.preventDefault(); go(rows.value[active.value].item); return; }
  if (!['ArrowDown', 'ArrowUp'].includes(e.key)) return;
  e.preventDefault();
  const n = rows.value.length;
  active.value = (active.value + (e.key === 'ArrowDown' ? 1 : -1) + n) % n;
  document.getElementById('jump-' + active.value)?.scrollIntoView({ block: 'nearest' });
}
function shortcutKey(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== 'k' || e.isComposing) return;
  e.preventDefault();
  if (!open.value) show();
}
onMounted(() => window.addEventListener('keydown', shortcutKey));
onBeforeUnmount(() => window.removeEventListener('keydown', shortcutKey));
</script>

<style scoped>
.jump, .target { display: flex; align-items: center; gap: 10px; cursor: pointer; color: var(--ad-color-text-secondary); border: 0; font: inherit; }
.jump { line-height: 20px; background: var(--ad-color-bg); padding: 6px 10px; border-radius: 8px; font-size: 13px; white-space: nowrap; }
.jump:hover, .jump:focus-visible { color: var(--ad-color-primary); background: var(--ad-color-primary-soft); }
kbd { background: white; border: 1px solid var(--ad-border); border-radius: 4px; padding: 0 5px; font: 11px/18px system-ui; }
.find { width: 100%; padding: 10px 12px; border: 1px solid var(--ad-border-strong); border-radius: 8px; font: inherit; }
.find:focus { outline: 2px solid var(--ad-color-primary-soft); border-color: var(--ad-color-primary); }
.results { max-height: min(48dvh, 390px); overflow: auto; margin: 10px 0; }
.label, .keys, .empty { color: var(--ad-color-text-secondary); font-size: 12px; padding: 8px; }
.keys { border-top: 1px solid var(--ad-border); padding-bottom: 0; }
.target { color: var(--ad-color-text); width: 100%; padding: 10px; border-radius: 7px; background: transparent; text-align: left; }
.target[aria-selected="true"] { background: var(--ad-color-primary-soft); color: var(--ad-color-primary-deep); }
small { margin-left: auto; max-width: 46%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; color: var(--ad-color-text-secondary); }
@media (max-width: 960px) { .jump span:not(.anticon), kbd { display: none; } .jump { font-size: 16px; background: transparent; } }
@media (max-width: 600px) { .keys { display: none; } }
</style>
