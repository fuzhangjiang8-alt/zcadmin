<template>
  <article class="prose" :class="{ library: doc.path === directory }">
    <Content />
  </article>
</template>

<script setup lang="ts">
// 严格使用 Vue 文本节点与固定标签；不注入 Markdown HTML，不自动下载图片或执行图表脚本。
import { computed, h, type VNodeChild } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { CopyOutlined, LinkOutlined, ArrowRightOutlined } from '@ant-design/icons-vue';
import { directory } from '../../i18n/document-names';
import { destination, plain, type Article, type Block } from './markdown';

const props = defineProps<{ doc: Article; paths: Set<string>; term: string }>();
const emit = defineEmits<{ open: [path: string, id: string]; copy: [text: string]; share: [id: string] }>();
const { t } = useI18n();
const router = useRouter();
const tick = String.fromCharCode(96);
const inlinePattern = new RegExp('(' + tick + '[^' + tick + ']+' + tick + '|!?\\[([^\\]]+)\\]\\(([^)]+)\\)|\\*\\*[^*]+\\*\\*|~~[^~]+~~|\\*[^*\\n]+\\*)', 'g');

// 只把查询当作字面量，用户输入不会构造正则，也不会变成 HTML。
function mark(value: string): VNodeChild {
  const term = props.term.toLowerCase();
  if (!term) return value;
  const lower = value.toLowerCase();
  const out: VNodeChild[] = [];
  let pos = 0, index = lower.indexOf(term);
  while (index >= 0) {
    out.push(value.slice(pos, index), h('mark', value.slice(index, index + term.length)));
    pos = index + term.length;
    index = lower.indexOf(term, pos);
  }
  out.push(value.slice(pos));
  return out;
}

// 站内链接使用真实路由，可在新标签打开；非文档的源码引用只展示相对路径。
function reference(label: string, href: string): VNodeChild {
  const dest = destination(props.doc.path, href, props.paths);
  const name = mark(plain(label));
  if (dest) {
    const url = router.resolve({ name: 'system-documents', query: { doc: dest.path }, hash: dest.id ? '#' + dest.id : '' });
    return h('a', { href: url.href, onClick: (e: MouseEvent) => {
      if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey || e.button !== 0) return;
      e.preventDefault(); emit('open', dest.path, dest.id);
    } }, [name, props.doc.path === directory ? h(ArrowRightOutlined) : null]);
  }
  if (/^https?:\/\/[^\s]+$/i.test(href)) return h('a', { href, target: '_blank', rel: 'noopener noreferrer' }, [name]);
  return h('span', { class: 'source', title: t('docs.outside') + ': ' + href }, [name]);
}

// 有界解析行内代码、链接和强调，标签名和属性不取自原文。
function inline(value: string, depth = 0): VNodeChild[] {
  const out: VNodeChild[] = [];
  let start = 0;
  for (const match of value.matchAll(inlinePattern)) {
    const token = match[0];
    out.push(mark(plain(value.slice(start, match.index))));
    if (token.startsWith(tick)) out.push(h('code', [mark(token.slice(1,-1))]));
    else if (match[2] && match[3]) out.push(reference(match[2], match[3]));
    else {
      const n = token.startsWith('**') || token.startsWith('~~') ? 2 : 1;
      const body = token.slice(n, -n);
      out.push(h(token.startsWith('~~') ? 'del' : n === 2 ? 'strong' : 'em', depth ? [mark(plain(body))] : inline(body, 1)));
    }
    start = match.index + token.length;
  }
  out.push(mark(plain(value.slice(start))));
  return out;
}

// 表格独立横向滚动，复制代码使用原始文本而非带高亮的 DOM。
function block(b: Block): VNodeChild {
  switch (b.kind) {
    case 'heading': return h('h' + b.level, { 'data-section': b.id }, [mark(b.title),
      h('button', { 'aria-label': t('docs.share'), title: t('docs.share'), onClick: () => emit('share', b.id) }, [h(LinkOutlined)])]);
    case 'table': return h('div', { class: 'wide', tabindex: 0 }, [h('table', [
      h('thead', [h('tr', b.rows[0].map(cell => h('th', inline(cell))))]),
      h('tbody', b.rows.slice(1).map(row => h('tr', row.map(cell => h('td', inline(cell))))))])]);
    case 'code': return h('div', { class: 'snippet' }, [
      h('div', [b.language || 'text', h('button', { onClick: () => emit('copy', b.text) }, [h(CopyOutlined), t('docs.copy')])]),
      h('pre', [h('code', [mark(b.text)])])]);
    case 'rule': return h('hr');
    case 'list': return h(b.ordered ? 'ol' : 'ul', b.items.map(item => h('li', inline(item))));
    case 'quote': return h('blockquote', inline(b.text));
    default: return h('p', inline(b.text));
  }
}

// 长文只在文档、已选关键词或语言变化时重建；滚动和大纲选中不会重新解析。
const content = computed(() => props.doc.blocks.map(block));
const Content = () => content.value;
</script>

<style scoped src="./reader.css"></style>
