<template>
  <main class="library-shell" @keydown.esc="dismiss">
    <header class="bar">
      <button class="tool" :aria-label="t('docs.catalog')" :title="t('docs.catalog')" :aria-expanded="left && !focus" @click="toggle('left')"><MenuFoldOutlined v-if="left && !focus" /><MenuUnfoldOutlined v-else /></button>
      <button class="brand" @click="open(directory)"><ReadOutlined />{{ t('nav.documents') }}</button>
      <span class="crumb" :title="active?.path">{{ active?.title }}</span>
      <div class="actions">
        <button class="tool" :aria-label="t('docs.search')" :title="t('docs.search') + '  /'" @click="find"><SearchOutlined /></button>
        <button class="tool font" :aria-label="t('docs.font')" :title="t('docs.font')" @click="size = size === 19 ? 15 : size + 2">A<span>a</span></button>
        <button class="tool share" :aria-label="t('docs.share')" :title="t('docs.share')" :disabled="!active" @click="share(current)"><LinkOutlined /></button>
        <button class="tool focus" :aria-label="t(focus ? 'docs.exit' : 'docs.focus')" :title="t(focus ? 'docs.exit' : 'docs.focus')" @click="focus = !focus"><FullscreenExitOutlined v-if="focus" /><FullscreenOutlined v-else /></button>
        <button class="tool" :aria-label="t('docs.outline')" :title="t('docs.outline')" :aria-expanded="right && !focus" @click="toggle('right')"><OrderedListOutlined /></button>
      </div>
      <div class="progress" role="progressbar" :aria-label="t('docs.progress')" :aria-valuenow="progress" :style="{ width: progress + '%' }" />
    </header>
    <div v-if="query.isPending.value" class="state"><a-spin /></div>
    <div v-else-if="query.isError.value" class="state">
      <a-alert type="error" :message="t('common.loadError')" show-icon />
      <a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button>
    </div>
    <a-empty v-else-if="!active" class="state" :description="t('docs.none')" />
    <div v-else class="desk">
      <button v-if="!focus && ((compact && left) || (overlay && right))" class="mask" :aria-label="t('docs.close')" @click="dismiss" />
      <aside v-show="left && !focus" class="files" :class="{ floating: compact }" :aria-label="t('docs.catalog')">
        <div class="find-row">
          <label class="box"><SearchOutlined /><input ref="input" v-model="search" type="search" :placeholder="t('docs.lookup')" :aria-label="t('docs.lookup')"
            maxlength="100" @keydown.enter.prevent="runSearch" @keydown.esc.stop="search ? search = '' : dismiss()" /><kbd v-if="!search">/</kbd></label>
          <button v-if="compact" class="tool" :aria-label="t('docs.close')" @click="dismiss"><CloseOutlined /></button>
        </div>
        <template v-if="text">
          <div class="switcher"><button :aria-pressed="!local" @click="local = false">{{ t('docs.all') }}</button><button :aria-pressed="local" @click="local = true">{{ t('docs.current') }}</button></div>
          <div class="counter"><span aria-live="polite">{{ t('docs.result', { n: hits.length }) }}</span>
            <button class="tool" :disabled="!hits.length" :aria-label="t('docs.previous')" @click="advance(-1)"><UpOutlined /></button>
            <button class="tool" :disabled="!hits.length" :aria-label="t('docs.next')" @click="advance(1)"><DownOutlined /></button>
          </div>
        </template>
        <nav ref="sidebar" class="scroller" :aria-label="t('docs.all')">
          <template v-if="text">
            <div v-if="!hits.length" class="missing"><strong>{{ t('docs.empty') }}</strong><p>{{ t('docs.suggest') }}</p><button @click="search = ''">{{ t('docs.clear') }}</button></div>
            <button v-for="(hit, i) of hits.slice(0, limit)" :key="hit.path + '#' + hit.id" class="hit" :aria-current="cursor === i" @click="select(hit, i)">
              <small v-if="hit.title !== hit.section">{{ hit.title }}</small><strong>{{ hit.section }}</strong><span>{{ hit.excerpt }}</span>
            </button>
            <button v-if="hits.length > limit" class="more" @click="limit += 60">{{ t('common.loadMore') }}</button>
          </template>
          <template v-else>
            <button class="file index" :aria-current="active.path === directory" @click="open(directory)"><BookOutlined />{{ t('docs.catalog') }}<small>{{ t('docs.fileCount', { n: articles.length - Number(paths.has(directory)) }) }}</small></button>
            <details v-for="group in groups" :key="group.name" open>
              <summary>{{ group.name }} <small>{{ group.files.length }}</small></summary>
              <button v-for="file in group.files" :key="file.path" class="file" :title="file.path" :aria-current="active.path === file.path" @click="open(file.path)">
                <ApiOutlined v-if="file.path === apiReference" /><DatabaseOutlined v-else-if="file.path === databaseReference" /><FileTextOutlined v-else />
                <span>{{ file.title }}</span>
              </button>
            </details>
          </template>
        </nav>
      </aside>
      <section ref="content" class="reader" tabindex="0" :aria-label="active.title" :style="{ '--read-size': size + 'px' }" @scroll.passive="scroll">
        <MarkdownReader :key="active.path" :doc="active" :paths="paths" :term="highlight" @open="open" @copy="copy" @share="share" />
      </section>
      <aside v-show="right && !focus" class="outline" :class="{ floating: overlay }" :aria-label="t('docs.outline')">
        <div class="aside-head"><strong>{{ t('docs.outline') }}</strong><small>{{ progress }}%</small><button v-if="overlay" class="tool" :aria-label="t('docs.close')" @click="dismiss"><CloseOutlined /></button></div>
        <label v-if="active.headings.length > 10" class="box"><SearchOutlined /><input v-model="filter" type="search" :placeholder="t('docs.filter')" :aria-label="t('docs.filter')" /></label>
        <nav ref="toc" class="scroller">
          <p v-if="!outline.length" class="missing">{{ t(filter ? 'docs.empty' : 'docs.noOutline') }}</p>
          <button v-for="item of outline" :key="item.id" :aria-current="item.id === current" :title="item.title" :style="{ paddingLeft: (item.level - 1) * 11 + 'px' }" @click="open(active.path, item.id)">{{ item.title }}</button>
        </nav>
        <button class="back" @click="open(active.path)"><ArrowUpOutlined /> {{ t('docs.top') }}</button>
      </aside>
    </div>
  </main>
</template>

<script setup lang="ts">
// 后台文档工作区。桌面目录与大纲独立滚动，窄屏改为浮层，不重复挂载长文。
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { ApiOutlined, ArrowUpOutlined, BookOutlined, CloseOutlined, DatabaseOutlined, DownOutlined,
  FileTextOutlined, FullscreenExitOutlined, FullscreenOutlined, LinkOutlined, MenuFoldOutlined,
  MenuUnfoldOutlined, OrderedListOutlined, ReadOutlined, SearchOutlined, UpOutlined } from '@ant-design/icons-vue';
import MarkdownReader from '../features/documents/MarkdownReader.vue';
import { directory, apiReference, databaseReference } from '../i18n/document-names';
import { useReader } from '../features/documents/useReader';

const { t } = useI18n();
const { query, articles, paths, groups, active, content, sidebar, toc, current, progress, highlight, search,
  local, limit, filter, text, hits, outline, compact, overlay, left, right, focus, size, cursor,
  dismiss, toggle, scroll, open, select, advance, copy, share } = useReader();
const input = ref<HTMLInputElement>();

/** 展开检索区并选中原关键词，避免用户重复清空。 */
async function find() {
  focus.value = false; left.value = true;
  if (overlay.value) right.value = false;
  await nextTick(); input.value?.select(); input.value?.focus();
}
/** 输入法确认候选词时不跳转。 */
function runSearch(e: KeyboardEvent) {
  if (!e.isComposing) advance(e.shiftKey ? -1 : 1);
}
/** 只在文档页非编辑区捕获斜杠，不接管全局菜单与浏览器查找。 */
function shortcut(e: KeyboardEvent) {
  if (e.key !== '/' || e.ctrlKey || e.metaKey || e.altKey || e.isComposing || e.defaultPrevented) return;
  if ((e.target as Element)?.closest?.('input,textarea,[contenteditable=true],[role=dialog]')) return;
  e.preventDefault(); void find();
}
onMounted(() => window.addEventListener('keydown', shortcut));
onBeforeUnmount(() => window.removeEventListener('keydown', shortcut));
</script>

<style scoped src="../features/documents/workspace.css"></style>
