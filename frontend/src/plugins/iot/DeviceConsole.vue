<!-- 操作员控制台。设备回执决定最终结果，语音仅创建待审核申请。 -->
<template>
  <a-drawer open :title="device.name + ' · ' + t('control.title')" :width="'min(660px,100vw)'"
    :mask-closable="!saving" :closable="!saving" :keyboard="!saving" @close="emit('close')">
    <a-space wrap>
      <a-tag :color="h?.online ? 'green' : 'default'">{{ t('control.' + (h?.online ? 'online' : h?.heartbeat_at ? 'offline' : 'unseen')) }}</a-tag>
      {{ device.code }}
      <a-tag :color="connected ? 'blue' : 'default'">{{ t(connected ? 'control.push' : 'control.poll') }}</a-tag>
      <a-button size="small" :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    </a-space>
    <a-alert v-if="isError" type="error" :message="t('common.loadError')" />
    <a-spin v-if="isLoading" />
    <template v-if="data && h">
      <dl>
        <div><dt>{{ t('control.battery') }}</dt><dd>{{ h.battery == null ? '—' : h.battery + '%' }}</dd></div>
        <div><dt>Wi-Fi</dt><dd>{{ h.rssi == null ? '—' : h.rssi + ' dBm' }}</dd></div>
        <div><dt>{{ t('control.board') }}</dt><dd>{{ h.board || '—' }}</dd></div>
        <div><dt>{{ t('control.firmware') }}</dt><dd>{{ h.firmware || '—' }}</dd></div>
      </dl>
      <small>{{ t('control.last') }} {{ time(h.heartbeat_at) }}</small>
      <p>{{ t('control.heartbeat') }}</p>
      <a-alert v-if="!h.capabilities.length" type="info" :message="t('control.noSkills')" />
      <a-space wrap>
        <a-tag v-for="k in h.capabilities" :key="k">{{ label(k) }}</a-tag>
      </a-space>
      <template v-if="options.length">
        <h3>{{ t('control.actions') }}</h3>
        <a-space wrap>
          <a-select v-model:value="kind" :aria-label="t('control.actions')" :options="options" style="min-width:145px" :disabled="saving" />
          <a-input-number v-if="numeric" v-model:value="number" :aria-label="t('control.value')" :min="0" :max="100" :precision="0" />
          <a-select v-else-if="binary" v-model:value="toggle" style="min-width:100px"
            :options="['on','off'].map(value => ({ value, label: t('control.' + value) }))" />
          <a-input v-else v-model:value="resource" :maxlength="64" :placeholder="t('control.key')" />
          <a-button type="primary" :disabled="blocked || !valid" @click="command(kind, argument)">{{ t('control.send') }}</a-button>
        </a-space>
        <p v-if="!numeric && !binary">{{ t('control.keys') }}</p>
      </template>
      <template v-if="hasPerm(PERMS.FIRMWARE_MANAGE)">
        <h3>{{ t('control.ota') }}</h3>
        <p>{{ t('control.signed') }}</p>
        <a-space wrap>
          <a-input v-model:value="version" :maxlength="64" :placeholder="t('control.target')" />
          <a-input v-model:value="digest" :maxlength="64" placeholder="SHA-256" />
          <a-button :disabled="!h.board || !validKey(version) || !/^[0-9a-f]{64}$/.test(digest) || saving || isError"
            @click="register">{{ t('control.register') }}</a-button>
        </a-space>
        <article v-for="f in data.releases" :key="f.id">
          <div>{{ f.board }} · <b>{{ f.target }}</b> <small>{{ f.digest }}</small></div>
          <a-button size="small" :disabled="blocked || !h.capabilities.includes('ota') || h.board !== f.board || f.target === h.firmware"
            @click="command('ota', f.id, f.target)">{{ t('control.upgrade') }}</a-button>
        </article>
      </template>
      <h3>{{ t('control.history') }}</h3>
      <a-empty v-if="!data.jobs.length" :description="t('control.none')" />
      <article v-for="j in data.jobs" :key="j.id">
        <div>
          <a-tag v-if="j.voice" color="purple">{{ t('control.voice') }}</a-tag>
          <b>{{ label(j.kind) }} · {{ j.target || j.argument }}</b>
          <small>{{ time(j.created_at) }} {{ j.result || '' }}</small>
        </div>
        <a-space wrap>
          <a-tag :color="color(j.status)">{{ t('control.' + j.status) }}</a-tag>
          <template v-if="allowed(j.kind) && ['review','queued'].includes(j.status)">
            <a-button v-if="j.status === 'review'" size="small" :disabled="!h.online || saving || isError" @click="decide(j, true)">{{ t('control.approve') }}</a-button>
            <a-button size="small" danger :disabled="saving || isError" @click="decide(j, false)">{{ t('control.cancel') }}</a-button>
          </template>
        </a-space>
      </article>
    </template>
  </a-drawer>
</template>
<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { Modal, message } from 'ant-design-vue';
import { http, ApiError } from '../../api/client';
import { runWithStepUp } from '../../composables/useStepUp';
import { hasPerm, useSession } from '../../stores/session';
import { PERMS } from '../../permissions';
import type { components } from '../../types/api';
import { useDeviceEvents } from './useDeviceEvents';
import { requestId } from '../request-id';

type Schema = components['schemas'];
const props = defineProps<{ device: Schema['DeviceView'] }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const { currentUser } = useSession();
const identity = currentUser.value;
const path = '/api/iot/devices/' + props.device.id;
const { data, isFetching, isLoading, isError, refetch } = useQuery({
  queryKey: ['iot', 'console', props.device.id], staleTime: 0, refetchInterval: 10000,
  queryFn: ({ signal }) => http.get<Schema['DeviceConsole']>(path + '/console', signal),
});
const connected = useDeviceEvents(path, () => {
  if (currentUser.value === identity) void refetch();
});
const h = computed(() => data.value?.health);
const saving = ref(false), kind = ref(''), number = ref<number>(30), toggle = ref('off');
const resource = ref(''), version = ref(''), digest = ref('');
const numeric = computed(() => ['volume','screen'].includes(kind.value));
const binary = computed(() => ['light','relay'].includes(kind.value));
const argument = computed(() => numeric.value ? String(number.value) : binary.value ? toggle.value : resource.value.trim());
const validKey = (s: string) => /^[a-z0-9][a-z0-9._-]{0,63}$/i.test(s) && !s.includes('..');
const valid = computed(() => numeric.value ? Number.isInteger(number.value) && number.value >= 0 && number.value <= 100 : validKey(argument.value));
const time = (at?: string | null) => at ? new Date(at).toLocaleString() : '—';
const label = (k: string) => t('control.' + k);
const color = (s: string) => s === 'succeeded' ? 'green' : ['failed','unknown'].includes(s) ? 'red' : 'default';
const allowed = (k: string) => hasPerm(k === 'ota' ? PERMS.FIRMWARE_MANAGE :
  ['boot_image','logo','expression','wake_word','persona'].includes(k) ? PERMS.DEVICE_CUSTOMIZE : PERMS.DEVICE_CONTROL);
const options = computed(() => (h.value?.capabilities ?? []).filter(k => k !== 'ota' && allowed(k))
  .map(value => ({ value, label: label(value) })));
watch(options, list => {
  if (!list.some(item => item.value === kind.value)) kind.value = list[0]?.value || '';
}, { immediate: true });
watch(kind, () => { resource.value = ''; toggle.value = 'off'; });
const blocked = computed(() => !h.value?.online || saving.value || isError.value ||
  data.value?.jobs.some(j => ['review','queued','sent'].includes(j.status)));
const life = new AbortController();
let prompt: ReturnType<typeof Modal.confirm> | undefined;
let pending: Schema['DeviceAction'] | undefined;
onBeforeUnmount(() => { life.abort(); prompt?.destroy(); });

/** 冻结所选设备及参数。二次认证后仍须保持原身份，失败不会自动重放。 */
function confirmWrite(title: string, url: string, body: unknown, success: () => void) {
  if (saving.value || prompt) return;
  prompt = Modal.confirm({
    title: props.device.name + ' · ' + title, content: t('control.confirm'), maskClosable: false,
    afterClose: () => { prompt = undefined; },
    async onOk() {
      if (saving.value) return;
      saving.value = true;
      try {
        await runWithStepUp(() => {
          if (currentUser.value !== identity || life.signal.aborted) throw new Error('session');
          return http.post(path + url, body, life.signal);
        });
        if (!life.signal.aborted) { success(); message.success(t('control.accepted')); }
      } catch (e) {
        if (!life.signal.aborted) message.error(e instanceof ApiError ? e.message : t('iot.failed'));
      } finally {
        saving.value = false;
        if (!life.signal.aborted) void refetch();
      }
    },
  });
}

/** 同一操作在响应丢失后由用户手动重试，保留请求号。 */
function command(k: string, value: string, display = value) {
  if (blocked.value || !allowed(k) || !h.value?.capabilities.includes(k)) return;
  if (!pending || pending.kind !== k || pending.argument !== value) pending = { request_id: requestId(), kind: k, argument: value };
  confirmWrite(label(k) + ' · ' + display, '/commands', pending, () => { pending = undefined; });
}
function decide(j: Schema['DeviceJob'], approve: boolean) {
  const title = t(approve ? 'control.approve' : 'control.cancel') + ' · ' + label(j.kind) + ' · ' + (j.target || j.argument);
  confirmWrite(title, '/commands/' + j.id + '/decision?approve=' + approve, {}, () => { pending = undefined; });
}
function register() {
  const manifest = { board: h.value?.board, target: version.value, digest: digest.value };
  confirmWrite(t('control.register') + ' · ' + version.value, '/firmware', manifest, () => { version.value = digest.value = ''; });
}
</script>
<style scoped>
dl{display:grid;grid-template-columns:repeat(auto-fit,minmax(120px,1fr));gap:12px}
dl div{padding:10px;background:rgba(95,130,170,.08);border-radius:8px}
dd{font-size:17px;font-weight:600;margin:0;overflow-wrap:anywhere}
article{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;border-bottom:1px solid #8997aa33;padding:12px 0}
h3{margin:22px 0 10px}
small,p,dt{color:var(--text-secondary,#65758b)}
small{display:block;overflow-wrap:anywhere}
article>div{min-width:0;overflow-wrap:anywhere}
</style>
