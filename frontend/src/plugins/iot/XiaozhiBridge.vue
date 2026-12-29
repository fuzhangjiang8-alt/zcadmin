<!-- 串口只读预览。登记和上报分别确认，不存串口日志、不接管小智对话。 -->
<template>
  <a-modal open :mask-closable="false" :title="t('xiaozhi.title')" :footer="null" :width="560" @cancel="emit('close')">
    <a-alert type="info" show-icon :message="t('xiaozhi.hint')" />
    <p v-if="!picker">{{ t('xiaozhi.unsupported') }}</p>
    <a-space v-else wrap class="row">
      <a-button type="primary" :disabled="connecting" @click="connect">{{ t('xiaozhi.connect') }}</a-button>
      <a-button :disabled="!connected" @click="stop">{{ t('xiaozhi.disconnect') }}</a-button>
      <a-tag :color="connected ? 'green' : 'default'">{{ t(connected ? 'xiaozhi.ready' : 'xiaozhi.idle') }}</a-tag>
    </a-space>
    <a-alert v-if="serialIssue" type="warning" :message="serialIssue" />
    <dl>
      <dt>{{ t('xiaozhi.board') }}</dt><dd>{{ sku || '—' }} · {{ chip || '—' }}</dd>
      <dt>{{ t('xiaozhi.memory') }}</dt><dd>{{ free == null ? '—' : free + ' B' }}</dd>
      <dt>{{ t('xiaozhi.received') }}</dt><dd>{{ clock(lastRead) }}</dd>
    </dl>
    <p v-if="connected && !sku">{{ t('xiaozhi.identify') }}</p>
    <p v-if="connected && free == null">{{ t('xiaozhi.wait') }}</p>
    <a-divider />
    <div v-if="!target && hasPerm(PERMS.DEVICE_ADD)">
      <a-form layout="vertical">
        <a-form-item :label="t('iot.code')"><a-input v-model:value="code" :disabled="saving" :maxlength="40" /></a-form-item>
        <a-form-item :label="t('iot.name')"><a-input v-model:value="name" :disabled="saving" :maxlength="80" /></a-form-item>
      </a-form>
      <p>{{ t('xiaozhi.metric') }}</p>
      <a-button :loading="saving" :disabled="!valid" @click="register">{{ t('xiaozhi.register') }}</a-button>
    </div>
    <p v-else-if="!target">{{ t('xiaozhi.existing') }}</p>
    <template v-else>
      <strong>{{ target.name }} · {{ target.code }}</strong>
      <div class="identifier">{{ target.id }}</div>
      <p>{{ t('xiaozhi.uploadHint') }}</p>
      <a-space wrap>
        <a-button type="primary" :disabled="!connected || free == null || busy || active || !!pending" @click="begin">{{ t('xiaozhi.start') }}</a-button>
        <a-button :disabled="!active" @click="active = false">{{ t('xiaozhi.pause') }}</a-button>
        <a-button v-if="pending && !busy" :disabled="!connected" @click="send">{{ t('xiaozhi.retry') }}</a-button>
      </a-space>
      <p>{{ t(active ? 'xiaozhi.running' : 'xiaozhi.paused') }} · {{ t('xiaozhi.sent') }} {{ clock(lastSent) }}</p>
    </template>
    <a-alert v-if="issue" type="error" :message="issue" />
  </a-modal>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useQueryClient } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http, ApiError } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm, useSession } from '../../stores/session';
import type { components } from '../../types/api';
import { requestId } from '../request-id';
import { listen, memoryMetric, sampleInterval, upperLimit, type Observation, type SerialPicker } from './xiaozhi';

type Device = Pick<components['schemas']['DeviceView'], 'id' | 'code' | 'name'>;
const props = defineProps<{ device?: Device }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const client = useQueryClient();
const { currentUser } = useSession();
const identity = currentUser.value;
const picker = window.isSecureContext ? (navigator as Navigator & { serial?: SerialPicker }).serial : undefined;
const connecting = ref(false), connected = ref(false), saving = ref(false), busy = ref(false);
const sku = ref(''), chip = ref(''), serialIssue = ref(''), issue = ref('');
const free = ref<number>(), lastRead = ref(0), lastSent = ref(0);
const code = ref('xiaozhi-01'), name = ref(t('xiaozhi.name'));
const valid = computed(() => /^[a-z0-9._-]{1,40}$/i.test(code.value.trim()) && !!name.value.trim());
const target = ref<Device | undefined>(props.device);
const active = ref(false);
const pending = ref<components['schemas']['RecordReading']>();
const lifetime = new AbortController();
let port: AbortController | undefined;
let upload: AbortController | undefined;
let lastAttempt = 0;
const clock = (at: number) => at ? new Date(at).toLocaleTimeString() : '—';

/** 建档与采样分开确认，设备编号用于后续直接上报。 */
async function register() {
  if (saving.value || !valid.value || !hasPerm(PERMS.DEVICE_ADD) || currentUser.value !== identity) return;
  const fields = { code: code.value.trim(), name: name.value.trim() };
  issue.value = '';
  saving.value = true;
  try {
    const id = await http.post<string>('/api/iot/devices',
      { ...fields, metric: memoryMetric, unit: 'B', upper_limit: upperLimit }, lifetime.signal);
    if (lifetime.signal.aborted) return;
    target.value = { ...fields, id };
    void client.invalidateQueries({ queryKey: ['iot', 'devices'] });
  } catch (e) {
    if (!lifetime.signal.aborted) issue.value = e instanceof ApiError ? e.message : t('iot.failed');
  } finally { saving.value = false; }
}

/** 只上传当前值和幂等请求号，异常时暂停，手动重试沿用原值和请求号。 */
async function send() {
  const d = target.value;
  if (!connected.value || !d || lifetime.signal.aborted || busy.value || currentUser.value !== identity || !hasPerm(PERMS.READING_ADD)) return;
  if (!pending.value) {
    if (free.value == null || Date.now() - lastRead.value > sampleInterval) {
      issue.value = t('xiaozhi.wait');
      return;
    }
    pending.value = { request_id: requestId(), value: free.value };
  }
  const attempt = new AbortController();
  upload = attempt;
  lastAttempt = Date.now();
  busy.value = true;
  issue.value = '';
  const timeout = setTimeout(() => attempt.abort(), 15000);
  try {
    await http.post('/api/iot/devices/' + d.id + '/readings', pending.value, attempt.signal);
    if (upload !== attempt || attempt.signal.aborted) return;
    pending.value = undefined;
    lastSent.value = Date.now();
    void client.invalidateQueries({ queryKey: ['iot'] });
  } catch (e) {
    if (upload !== attempt) return;
    active.value = false;
    issue.value = e instanceof ApiError ? e.message : t('iot.failed');
  } finally {
    clearTimeout(timeout);
    if (upload === attempt) { busy.value = false; upload = undefined; }
  }
}

/** 每次连接均要求重新开启。暂停再启动不加速采样。 */
function begin() {
  issue.value = '';
  active.value = true;
  if (!lastAttempt || Date.now() - lastAttempt >= sampleInterval) void send();
}

/** 只有新日志可触发后续上传，断流时不会重复发送上一次的数值。 */
function observe(item: Observation) {
  if (item.chip) chip.value = item.chip;
  if (item.sku) sku.value = item.sku;
  if (item.free == null) return;
  free.value = item.free;
  lastRead.value = Date.now();
  if (active.value && lastRead.value - lastAttempt >= sampleInterval && !pending.value) void send();
}

/** 每次都弹出系统端口选择器，取消授权和实际读错分别处理。 */
async function connect() {
  if (!picker || connecting.value || lifetime.signal.aborted) return;
  const session = new AbortController();
  port = session;
  connecting.value = true;
  serialIssue.value = '';
  free.value = undefined;
  lastRead.value = lastSent.value = lastAttempt = 0;
  sku.value = chip.value = '';
  try {
    await listen(picker, session.signal, () => { connected.value = true; }, observe);
    if (!session.signal.aborted) serialIssue.value = t('xiaozhi.unplugged');
  } catch (e) {
    if (!session.signal.aborted && !(e instanceof DOMException && e.name === 'NotFoundError')) {
      serialIssue.value = t('xiaozhi.failed');
    }
  } finally {
    stop();
    connecting.value = false;
  }
}

/** 停止串口和上传，禁止旧身份或不同端口续传上次的读数。 */
function stop() {
  active.value = connected.value = busy.value = false;
  port?.abort();
  upload?.abort();
  upload = pending.value = undefined;
  issue.value = '';
}
function dispose() { lifetime.abort(); stop(); }
watch(currentUser, () => { dispose(); emit('close'); }, { flush: 'sync' });
onBeforeUnmount(dispose);
</script>

<style scoped>
.row { margin: 16px 0; }
dl { display: grid; grid-template-columns: auto 1fr; gap: 8px 20px; margin: 16px 0; }
dd { margin: 0; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
.identifier { font-family: monospace; overflow-wrap: anywhere; }
</style>
