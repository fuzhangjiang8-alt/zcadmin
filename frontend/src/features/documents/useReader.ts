// 基于 URL 的文档和章节定位；搜索词与阅读进度仅保留在页面内，不进入地址或持久化存储。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { http } from '../../api/client';
import type { components } from '../../types/api';
import { article, categories, searchArticles, type Hit } from './markdown';
import { directory } from '../../i18n/document-names';

// 仅滚动侧栏，不改变页面外层的滚动位置。
function reveal(container: HTMLElement | undefined) {
  const selected = container?.querySelector<HTMLElement>('[aria-current=true]');
  if (!selected || !container) return;
  const rect = selected.getBoundingClientRect(), box = container.getBoundingClientRect();
  if (rect.top < box.top || rect.bottom > box.bottom) container.scrollTop += rect.top - box.top - box.height / 3;
}

/** 读取平台版本快照，在当前页面内派生文档树、检索结果及可分享的定位链接。 */
export function useReader() {
  const { t } = useI18n();
  const router = useRouter(), route = useRoute();
  const query = useQuery({
    queryKey: ['system-documents'],
    queryFn: ({ signal }) => http.get<components['schemas']['SystemDocument'][]>('/api/system/documents', signal),
    staleTime: Infinity, gcTime: 0, retry: false,
  });
  const articles = computed(() => (query.data.value ?? []).map(article));
  const paths = computed(() => new Set(articles.value.map(d => d.path)));
  const groups = computed(() => categories(articles.value, t('docs.other'), directory));
  const active = computed(() => articles.value.find(d => d.path === route.query.doc)
    ?? articles.value.find(d => d.path === directory) ?? articles.value[0]);
  const content = ref<HTMLElement>(), sidebar = ref<HTMLElement>(), toc = ref<HTMLElement>();
  const current = ref(''), progress = ref(0), highlight = ref('');
  const search = ref(''), local = ref(false), limit = ref(60), filter = ref('');
  const text = computed(() => search.value.trim());
  const hits = computed(() => searchArticles(local.value && active.value ? [active.value] : articles.value, text.value));
  const outline = computed(() => (active.value?.headings ?? []).filter(h => h.level > 1
    && h.title.toLowerCase().includes(filter.value.trim().toLowerCase())));
  const compact = ref(false), overlay = ref(false), left = ref(true), right = ref(true), focus = ref(false);
  const size = ref(15), cursor = ref(-1);
  const sections: HTMLElement[] = [];
  let frame = 0;

  // 依据可用宽度切换到互斥抽屉，保留当前文档和当前位置。
  function resize() {
    const small = window.innerWidth < 1000, medium = window.innerWidth < 1320;
    if (small !== compact.value || medium !== overlay.value) {
      compact.value = small; overlay.value = medium;
      left.value = !small; right.value = !medium;
    }
    scroll();
  }
  function dismiss() {
    if (compact.value) left.value = false;
    if (overlay.value) right.value = false;
  }
  function toggle(side: 'left' | 'right') {
    focus.value = false;
    if (side === 'left') { left.value = !left.value; if (overlay.value) right.value = false; }
    else { right.value = !right.value; if (compact.value) left.value = false; }
  }
  // 滚动按动画帧合并；长接口文档通过二分定位当前标题。
  function scroll() {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      const el = content.value;
      if (!el) return;
      const distance = el.scrollHeight - el.clientHeight;
      progress.value = distance > 0 ? Math.min(100, Math.round(100 * el.scrollTop / distance)) : 100;
      let low = 0, high = sections.length;
      while (low < high) {
        const mid = (low + high) >>> 1;
        if (sections[mid].offsetTop <= el.scrollTop + 40) low = mid + 1;
        else high = mid;
      }
      current.value = sections[Math.max(0, low - 1)]?.dataset.section ?? '';
    });
  }
  // 从当前 DOM 重新定位锚点；缺失的旧链接安全回到开头，不将 URL 拼入 CSS 选择器。
  async function locate(id: string) {
    await nextTick();
    const el = content.value;
    if (!el || !active.value) return;
    sections.splice(0, sections.length, ...el.querySelectorAll<HTMLElement>('[data-section]'));
    const target = sections.find(item => item.dataset.section === id);
    if ((id && !target) || (route.query.doc && route.query.doc !== active.value.path)) message.info(t('docs.missing'));
    el.scrollTop = target ? Math.max(0, target.offsetTop - 18) : 0;
    if (highlight.value) {
      let node: Element | null = target ?? el.querySelector('article')?.firstElementChild ?? null;
      while (node) {
        const found = node.querySelector('mark');
        if (found) { found.scrollIntoView({ block: 'nearest', inline: 'nearest' }); break; }
        node = node.nextElementSibling;
        if (node?.hasAttribute('data-section')) break;
      }
    }
    scroll(); reveal(sidebar.value);
  }
  // 同一链接重复点击也重新定位；不同链接入历史栈，可以浏览器前进、后退。
  function open(path: string, id = '', fromSearch = false) {
    dismiss(); filter.value = '';
    if (!fromSearch) { highlight.value = ''; cursor.value = -1; }
    const target = { name: 'system-documents', query: { doc: path }, hash: id ? '#' + id : '' };
    if (router.resolve(target).fullPath === route.fullPath) void locate(id);
    else void router.push(target);
  }
  function select(hit: Hit, index: number) {
    cursor.value = index; highlight.value = text.value;
    open(hit.path, hit.id, true);
    void nextTick(() => reveal(sidebar.value));
  }
  function advance(delta: number) {
    const count = hits.value.length;
    if (!count) return;
    const next = cursor.value < 0 ? (delta > 0 ? 0 : count - 1) : (cursor.value + delta + count) % count;
    limit.value = Math.max(limit.value, next + 1);
    select(hits.value[next], next);
  }
  async function copy(value: string) {
    try { await navigator.clipboard.writeText(value); message.success(t('docs.copied')); }
    catch { message.warning(t('docs.fail')); }
  }
  function share(id: string) {
    const url = router.resolve({ name: 'system-documents', query: { doc: active.value.path }, hash: id ? '#' + id : '' });
    void copy(new URL(url.href, location.href).href);
  }
  watch([text, local], () => {
    cursor.value = -1; limit.value = 60; highlight.value = '';
    if (sidebar.value) sidebar.value.scrollTop = 0;
  });
  watch([active, () => route.hash], () => {
    filter.value = ''; void locate(route.hash.slice(1));
  }, { flush: 'post', immediate: true });
  watch([current, right], () => reveal(toc.value), { flush: 'post' });
  watch([left, focus], () => reveal(sidebar.value), { flush: 'post' });
  watch([size, left, right, focus], scroll, { flush: 'post' });
  onMounted(() => { resize(); window.addEventListener('resize', resize); });
  onBeforeUnmount(() => { window.removeEventListener('resize', resize); cancelAnimationFrame(frame); });
  return { query, articles, paths, groups, active, content, sidebar, toc, current, progress, highlight, search,
    local, limit, filter, text, hits, outline, compact, overlay, left, right, focus, size, cursor,
    dismiss, toggle, scroll, open, select, advance, copy, share };
}
