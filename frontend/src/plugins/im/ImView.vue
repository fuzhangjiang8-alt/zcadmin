<!-- 站内单聊：历史只读，回执只提交当前页面展示的入站消息。 -->
<template>
  <a-card :title="t('im.title')" :bordered="false">
    <template #extra><a-button :loading="loading || fetching" @click="refresh">{{ t('common.refresh') }}</a-button></template>
    <div class="chat" :class="{ opened: !!peer }">
      <aside>
        <a-radio-group v-if="hasPerm(PERMS.MESSAGE_SEND)" v-model:value="directory" button-style="solid">
          <a-radio-button :value="false">{{ t('im.recent') }}</a-radio-button>
          <a-radio-button :value="true">{{ t('im.directory') }}</a-radio-button>
        </a-radio-group>
        <a-checkbox v-if="!directory" v-model:checked="unreadOnly">{{ t('im.unreadOnly') }}</a-checkbox>
        <a-input-search v-model:value="keyword" allow-clear :maxlength="64" :placeholder="t('im.search')" @search="search" />
        <a-alert v-if="peerError" type="error" :message="t('common.loadError')" />
        <a-spin :spinning="loading">
          <a-empty v-if="!peers?.items.length && !loading" :description="t(directory || unreadOnly || q || !hasPerm(PERMS.MESSAGE_SEND) ? 'common.noData' : 'im.empty')" />
          <div class="people">
            <button v-for="p in peers?.items" :key="p.id" class="person" :class="{ selected: p.id === peer?.id }"
              :disabled="busy" @click="select(p)">
              <span><b>{{ p.name }}</b><small>{{ p.username }}</small><small v-if="p.last_at">{{ time(p.last_at) }}</small></span>
              <a-badge :count="p.unread" />
            </button>
          </div>
        </a-spin>
        <a-space v-if="page > 1 || peers?.has_next">
          <a-button size="small" :disabled="page === 1" @click="page--">{{ t('im.prev') }}</a-button>
          {{ page }}
          <a-button size="small" :disabled="!peers?.has_next || page >= 5000" @click="page++">{{ t('im.next') }}</a-button>
        </a-space>
      </aside>
      <section v-if="peer">
        <header>
          <a-button class="back" :disabled="busy" @click="back">{{ t('im.back') }}</a-button>
          <div><strong>{{ peer.name }}</strong> · {{ peer.username }}</div>
          <a-button v-if="!historyError && pending.length" v-perm="PERMS.MESSAGE_READ" :loading="busy" size="small" @click="mark">
            {{ t('im.mark') }} ({{ pending.length }})
          </a-button>
        </header>
        <div class="paging">
          <a-input v-model:value="findText" allow-clear :maxlength="80" :placeholder="t('im.findPage')" />
          <a-button v-if="history?.has_next" type="link" @click="earlier">{{ t('im.older') }}</a-button>
          <a-button v-if="before" type="link" @click="before = undefined">{{ t('im.latest') }}</a-button>
        </div>
        <a-alert v-if="historyError" type="error" :message="t('common.loadError')" />
        <div v-else ref="scroll" class="stream" tabindex="0">
          <a-spin v-if="loadingHistory" />
          <a-empty v-else-if="!matches.length" />
          <article v-for="m in matches" :key="m.id" :class="{ mine: m.mine }">
            <small v-if="m.recalled_at">{{ t('im.recalled') }}</small>
            <div v-else class="bubble">{{ m.body }}</div>
            <small>{{ time(m.created_at) }}
              <span v-if="m.mine && !m.recalled_at"> · {{ t(m.read_at ? 'im.read' : 'im.sent') }}</span>
              <b v-else-if="!m.recalled_at && !m.read_at"> · {{ t('im.unread') }}</b>
              <OperationTrail resource-type="im_message" :resource-id="m.id" />
              <a-popconfirm v-if="m.mine && !m.recalled_at && now - Date.parse(m.created_at) < 120000"
                :title="t('im.recallHint')" @confirm="write('recall', m.id)">
                <a-button v-perm="PERMS.MESSAGE_RECALL" type="link" size="small" :disabled="busy">{{ t('im.recall') }}</a-button>
              </a-popconfirm>
            </small>
          </article>
        </div>
        <a-alert v-if="!peer.active" type="info" :message="t('im.closed')" />
        <footer v-else-if="!historyError && hasPerm(PERMS.MESSAGE_SEND)">
          <a-textarea v-model:value="draft" :placeholder="t('im.hint')" :maxlength="2000" :disabled="busy"
            :auto-size="{ minRows: 2, maxRows: 5 }" @keydown.ctrl.enter.prevent="send" />
          <a-button v-perm="PERMS.MESSAGE_SEND" type="primary" :disabled="!draft.trim()" :loading="busy" @click="send">
            {{ t('im.send') }}
          </a-button>
        </footer>
      </section>
      <div v-else class="intro"><a-empty :description="t('im.help')" /></div>
    </div>
  </a-card>
</template>

<script setup lang="ts">
import { hasPerm } from '../../stores/session';
import { computed, nextTick, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import OperationTrail from '../../components/OperationTrail.vue';
import { PERMS } from '../../permissions';
import type { components } from '../../types/api';
import { requestId } from '../request-id';

type Schema = components['schemas'];
const { t, locale } = useI18n();
const client = useQueryClient();
const time = (value?: string | null) => value ? new Date(value).toLocaleString(locale.value) : '—';
type Peer = Schema['ImPeer'];
const base = '/api/im/peers';
const page = ref(1);
const keyword = ref('');
const q = ref('');
const unreadOnly = ref(false);
const directory = ref(false);
const chosen = ref<Peer>();
const before = ref<number>();
const scroll = ref<HTMLElement>();
const busy = ref(false);
const draft = ref('');
let key = '';
const { data: peers, isLoading: loading, isError: peerError } = useQuery({
  queryKey: computed(() => ['im', 'peers', page.value, q.value, directory.value, unreadOnly.value] as const),
  queryFn: ({ queryKey: [, , current, term, dir, unread], signal }) =>
    http.get<Schema['ImPeers']>(base + '?page=' + current + '&directory=' + dir + '&unread_only=' + unread + '&q=' + encodeURIComponent(term), signal),
  refetchInterval: computed(() => directory.value ? false : chosen.value ? 15000 : 5000),
  gcTime: 0,
});
const peer = computed(() => peers.value?.items.find(p => p.id === chosen.value?.id) ?? chosen.value);
const { data: history, dataUpdatedAt: now, isLoading: loadingHistory, isFetching: fetching, isError: historyError } = useQuery({
  queryKey: computed(() => ['im', 'history', chosen.value?.id, before.value] as const),
  enabled: computed(() => !!chosen.value),
  queryFn: ({ queryKey: [, , id, cursor], signal }) =>
    http.get<Schema['DirectHistory']>(base + '/' + id + '/messages' + (cursor ? '?before=' + cursor : ''), signal),
  // 翻阅历史页仍需更新撤回状态，降低频率，切回前台立即核对。
  refetchInterval: computed(() => before.value ? 30000 : 5000),
  refetchIntervalInBackground: false,
  refetchOnWindowFocus: 'always',
  gcTime: 0,
});
// 搜索只作用于已加载的会话页；被隐藏或撤回的内容不参与已读提交。
const findText = ref('');
const matches = computed(() => {
  const term = findText.value.trim().toLowerCase();
  return (history.value?.items ?? []).filter(m => !term || (!m.recalled_at && m.body.toLowerCase().includes(term)));
});
const pending = computed(() => matches.value.filter(m => !m.mine && !m.read_at && !m.recalled_at).map(m => m.id) ?? []);
watch(unreadOnly, () => { page.value = 1; });
watch(directory, () => { unreadOnly.value = false; page.value = 1; q.value = ''; keyword.value = ''; });
watch(draft, () => { key = ''; });
// 只在首次展示或原本处于底部时跟随新消息，阅读旧记录时不抢滚动位置。
watch(() => history.value?.items.at(-1)?.id, async (id, old) => {
  const el = scroll.value;
  if (!id || !el || (old && el.scrollHeight - el.scrollTop - el.clientHeight > 60)) return;
  await nextTick();
  el.scrollTop = el.scrollHeight;
});
function search() { page.value = 1; q.value = keyword.value.trim(); }
function refresh() { return client.invalidateQueries({ queryKey: ['im'] }); }
function earlier() { before.value = history.value?.items[0]?.seq; }
// 切换会话不沿用草稿或请求号，防止把文本误发给其他人。
function back() {
  if (busy.value) return;
  chosen.value = undefined;
  before.value = undefined;
  findText.value = draft.value = key = '';
}
function select(p: Peer) {
  if (busy.value || chosen.value?.id === p.id) return;
  findText.value = '';
  chosen.value = p;
  before.value = undefined;
  draft.value = '';
  key = '';
}

// 成功后再清空草稿；网络异常时不自动重放，手动重试复用客户端编号。
async function write(action: 'messages' | 'read' | 'recall', payload: string | Schema['SendDirect'] | Schema['MarkDirectRead']) {
  if (!peer.value || busy.value) return;
  busy.value = true;
  try {
    if (action === 'recall') await http.post('/api/im/messages/' + payload + '/recall');
    else await http.post(base + '/' + peer.value.id + '/' + action, payload);
    if (action === 'messages') {
      findText.value = '';
      draft.value = '';
      key = '';
      before.value = undefined;
      directory.value = false;
      unreadOnly.value = false;
      page.value = 1;
      q.value = keyword.value = '';
    }
    await refresh();
  } catch (e) {
    message.error(e instanceof ApiError ? e.message : t('im.failed'));
  } finally { busy.value = false; }
}
function send() {
  if (!draft.value.trim() || !peer.value?.active || busy.value) return;
  key ||= requestId();
  return write('messages', { body: draft.value.trim(), client_id: key });
}
function mark() {
  if (pending.value.length) return write('read', { ids: pending.value });
}
</script>

<style scoped>
.chat { display: grid; grid-template-columns: minmax(230px, 28%) minmax(0, 1fr); gap: 24px; }
aside, section { display: flex; flex-direction: column; min-width: 0; gap: 12px; }
.people { max-height: 55vh; overflow-y: auto; }
.person, header, footer { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
.person { width: 100%; padding: 12px; border: 0; color: inherit; background: none; text-align: left; cursor: pointer; border-radius: 8px; }
.person:hover, .selected { background: rgba(36, 118, 236, 0.1); }
.person, header, .bubble { overflow-wrap: anywhere; }
.intro { display: grid; place-items: center; min-height: 260px; }
.back { display: none; }
.paging { display:flex; gap: 8px; align-items:center; flex-wrap:wrap; }
.paging > :first-child { flex: 1 1 160px; }
.person { border-bottom: 1px solid rgba(112,132,160,.12); }
.selected { box-shadow: inset 3px 0 #306ae8; }
.stream { height: 48vh; overflow-y: auto; padding: 16px; background: rgba(112, 132, 160, 0.07); border-radius: 12px; }
article { display: flex; flex-direction: column; align-items: flex-start; margin-bottom: 14px; }
.mine { align-items: flex-end; }
.bubble { padding: 9px 14px; max-width: 82%; border-radius: 12px 12px 12px 2px; background: #e6edf7; color: #17283e; white-space: pre-wrap; }
.mine .bubble { background: #1d5fbd; color: white; border-radius: 12px 12px 2px; }
small { display: block; color: var(--text-secondary, #65758b); margin-top: 4px; }
@media (max-width: 760px) {
  .chat { grid-template-columns: 1fr; }
  .opened aside, .intro { display:none; }
  .back { display:inline-block; }
  .people { max-height: 62vh; }
  header { flex-wrap: wrap; }
  .stream { height: 45dvh; }
}
</style>
