<!-- 设备监测：状态以服务端读数为准，单次采样不代表在线心跳。 -->
<template>
  <a-card :title="t('iot.title')" :bordered="false">
    <template #extra>
      <a-button v-perm="PERMS.DEVICE_ADD" type="primary" @click="start()">{{ t('iot.add') }}</a-button>
    </template>
    <p class="help">{{ t('iot.help') }}</p>
    <div class="tools">
      <a-input-search v-model:value="keyword" allow-clear :maxlength="80" :placeholder="t('iot.search')"
        :enter-button="t('common.search')" @search="search" />
      <a-button v-perm="PERMS.READING_ADD" @click="bridge = {}">{{ t('xiaozhi.title') }}</a-button>
      <a-button @click="center = true">{{ t('iot.center') }}</a-button>
      <a-checkbox v-model:checked="alarms">{{ t('iot.alarms') }}</a-checkbox>
      <a-button :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    </div>
    <div v-if="data && !isError" class="summary">
      <div v-for="(count, state) in counts" :key="state">
        <small>{{ t('iot.' + state) }}</small><strong>{{ count }}</strong>
      </div>
    </div>
    <a-alert v-if="isError" type="error" :message="t('common.loadError')" />
    <a-table :data-source="data?.items ?? []" row-key="id" :pagination="false" :loading="isLoading" :scroll="{ x: 880 }">
      <a-table-column :title="t('iot.name')" key="device">
        <template #default="{ record: d }"><strong>{{ d.name }}</strong><small>{{ d.code }}</small></template>
      </a-table-column>
      <a-table-column :title="t('iot.metric')" key="metric">
        <template #default="{ record: d }">{{ d.metric }}<small>{{ t('iot.upper_limit') }} · {{ d.upper_limit }} {{ d.unit }}</small></template>
      </a-table-column>
      <a-table-column :title="t('iot.latest')" key="last">
        <template #default="{ record: d }">
          <b :class="{ high: d.alarm_id }">{{ d.last_value == null ? '—' : d.last_value + ' ' + d.unit }}</b>
          <small>{{ time(d.last_at) }}</small>
        </template>
      </a-table-column>
      <a-table-column :title="t('iot.status')" key="status">
        <template #default="{ record: d }">
          <a-tag v-if="d.alarm_id" :color="d.ack_at ? 'orange' : 'red'">{{ t(d.ack_at ? 'iot.acknowledged' : 'iot.raised') }}</a-tag>
          <a-tag v-else :color="d.last_at ? 'green' : 'default'">{{ t(d.last_at ? 'iot.normal' : 'iot.empty') }}</a-tag>
          <small v-if="d.raised_at">{{ time(d.raised_at) }}</small>
        </template>
      </a-table-column>
      <a-table-column :title="t('common.actions')" key="actions">
        <template #default="{ record: d }">
          <a-space wrap>
            <a-button size="small" @click="controlled = d">{{ t('control.title') }}</a-button>
            <a-button type="link" size="small" @click="history = d">{{ t('iot.history') }}</a-button>
            <a-button v-if="d.metric === memoryMetric && d.unit === 'B'" v-perm="PERMS.READING_ADD" size="small"
              @click="bridge = { device: d }">{{ t('xiaozhi.attach') }}</a-button>
            <OperationTrail resource-type="iot_device" :resource-id="d.id" />
            <a-button v-perm="PERMS.READING_ADD" size="small" @click="start(d)">{{ t('iot.record') }}</a-button>
            <a-popconfirm v-if="d.alarm_id && !d.ack_at" :key="d.alarm_id" :title="t('iot.ackHint')" @confirm="ack(d)">
              <a-button v-perm="PERMS.ALARM_ACK" size="small" :disabled="saving">{{ t('iot.ack') }}</a-button>
            </a-popconfirm>
          </a-space>
        </template>
      </a-table-column>
    </a-table>
    <div class="pages">
      <a-button :disabled="page === 1" @click="page--">{{ t('iot.prev') }}</a-button>
      {{ page }}
      <a-button :disabled="!data?.has_next || page >= 5000" @click="page++">{{ t('iot.next') }}</a-button>
    </div>
  </a-card>

  <DeviceConsole v-if="controlled" :key="controlled.id" :device="controlled" @close="controlled = undefined" />
  <XiaozhiBridge v-if="bridge" :device="bridge.device" @close="bridge = undefined" />
  <AlarmCenter v-if="center" :saving="saving" @close="center = false" @ack="ackAlarm" />
  <a-modal v-model:open="open" :title="t(target ? 'iot.record' : 'iot.add')" :confirm-loading="saving"
    :ok-button-props="{ disabled: !valid }" :cancel-button-props="{ disabled: saving }" :closable="!saving"
    :mask-closable="false" :keyboard="!saving" @ok="submit">
    <a-form layout="vertical" :disabled="saving">
      <template v-if="!target">
        <a-form-item v-for="(len, field) in limits" :key="field" :label="t('iot.' + field)" required>
          <a-input v-model:value="form[field]" :maxlength="len" :placeholder="field === 'code' ? t('iot.codeHint') : ''" />
        </a-form-item>
      </template>
      <p v-else>{{ target.name }} · {{ target.metric }} ({{ target.unit }})</p>
      <a-form-item :label="t(target ? 'iot.value' : 'iot.upper_limit')" required>
        <a-input-number v-model:value="number" style="width: 100%" :min="-1e12" :max="1e12" />
      </a-form-item>
    </a-form>
  </a-modal>
  <a-drawer :open="!!history" :title="history?.name + ' · ' + t('iot.recent')" :width="'min(450px, 100vw)'" @close="history = undefined">
    <a-alert v-if="historyError" type="error" :message="t('common.loadError')" />
    <a-spin v-else :spinning="historyLoading">
      <ReadingTrend v-if="rows?.length && history" :rows="rows" :unit="history.unit" :limit="history.upper_limit" />
      <a-button :loading="historyLoading" @click="reloadHistory()">{{ t('common.refresh') }}</a-button>
      <a-empty v-if="!rows?.length && !historyLoading" />
      <article v-for="row in rows" :key="row.id">
        <a-tag :color="['high','raised'].includes(row.event) ? 'red' : 'green'">{{ t('iot.' + row.event) }}</a-tag>
        <strong>{{ row.value }} {{ history?.unit }}</strong>
        <small>{{ time(row.created_at) }}</small>
        <OperationTrail resource-type="iot_reading" :resource-id="row.id" />
        <small v-if="row.ack_at">{{ t('iot.acknowledged') }} · {{ time(row.ack_at) }}</small>
      </article>
    </a-spin>
  </a-drawer>
</template>

<script setup lang="ts">
import DeviceConsole from './DeviceConsole.vue';
import XiaozhiBridge from './XiaozhiBridge.vue';
import { memoryMetric } from './xiaozhi';
import ReadingTrend from './ReadingTrend.vue';
import AlarmCenter from './AlarmCenter.vue';
import { computed, ref, watch } from 'vue';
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
type Device = Schema['DeviceView'];
const base = '/api/iot/devices';
const page = ref(1);
const center = ref(false);
const bridge = ref<{ device?: Device }>();
const alarms = ref(false);
const keyword = ref('');
const q = ref('');
const history = ref<Device>();
const controlled = ref<Device>();
const { data, isLoading, isFetching, isError, refetch } = useQuery({
  queryKey: computed(() => ['iot', 'devices', page.value, q.value, alarms.value] as const),
  queryFn: ({ signal, queryKey: [, , current, term, only] }) =>
    http.get<Schema['DeviceList']>(base + '?page=' + current + '&alarms=' + only + '&q=' + encodeURIComponent(term), signal),
  refetchInterval: 30000,
});
// 设备接口没有总数，只统计当前筛选页，不将分页数量当作全网设备数。
const counts = computed(() => {
  const items = data.value?.items ?? [];
  return {
    onPage: items.length,
    pagePending: items.filter(d => d.alarm_id && !d.ack_at).length,
    pageAck: items.filter(d => d.alarm_id && d.ack_at).length,
    pageEmpty: items.filter(d => d.last_value == null).length,
  };
});
const { data: rows, isError: historyError, isFetching: historyLoading, refetch: reloadHistory } = useQuery({
  queryKey: computed(() => ['iot', 'history', history.value?.id] as const),
  enabled: computed(() => !!history.value), staleTime: 0,
  queryFn: ({ queryKey, signal }) => http.get<Schema['ReadingView'][]>(base + '/' + queryKey[2] + '/readings', signal),
});
watch(alarms, () => { page.value = 1; });
function search() { page.value = 1; q.value = keyword.value.trim(); }

const open = ref(false);
const target = ref<Device>();
const number = ref<number>();
const limits = { code: 40, name: 80, metric: 40, unit: 16 } as const;
const empty = () => ({ name: '', metric: '', code: '', unit: '' });
const form = ref(empty());
const saving = ref(false);
const valid = computed(() => Number.isFinite(number.value) && (!!target.value ||
  (Object.values(form.value).every(s => s.trim()) && /^[a-z0-9._-]+$/i.test(form.value.code.trim()))));
let key = '';
// 修改读数才重置请求号；超时重试保留原号。
watch(number, () => { key = ''; });
function start(device?: Device) {
  target.value = device;
  number.value = undefined;
  form.value = empty();
  key = '';
  open.value = true;
}

// 成功后同时刷新历史和列表，过期告警冲突时取回最新状态。
async function write(path: string, payload?: Schema['RecordReading'] | Schema['RegisterDevice']) {
  if (saving.value) return;
  saving.value = true;
  try {
    await http.post(path, payload);
    open.value = false;
    message.success(t('iot.saved'));
    await client.invalidateQueries({ queryKey: ['iot'] });
  } catch (e) {
    message.error(e instanceof ApiError ? e.message : t('iot.failed'));
    if (e instanceof ApiError && e.status === 409) await client.invalidateQueries({ queryKey: ['iot'] });
  } finally { saving.value = false; }
}
function submit() {
  if (!valid.value || number.value == null) return;
  if (!target.value) return write(base, { ...form.value, upper_limit: number.value });
  key ||= requestId();
  return write(base + '/' + target.value.id + '/readings', { value: number.value, request_id: key });
}
// 绑定弹出确认时的实例 ID，避免误确认下一轮告警。
function ackAlarm(device: string, alarm: string) {
  return write(base + '/' + device + '/alarms/' + alarm + '/ack');
}
function ack(d: Device) {
  if (d.alarm_id) return ackAlarm(d.id, d.alarm_id);
}
</script>

<style scoped>
/* 工具栏自行 flex 布局：a-space 的 wrap 会写内联负 margin-bottom，块级间距会被吃掉并与统计卡片重叠。 */
.tools { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; margin-bottom: 18px; }
.tools :deep(.ant-input-search) { width: 260px; max-width: 100%; }
.summary { display: grid; grid-template-columns: repeat(auto-fit, minmax(130px, 1fr)); gap: 12px; margin: 0 0 18px; }
.summary div { display: flex; flex-direction: column; gap: 2px; background: rgba(96,142,230,.07); padding: 10px 16px; border-radius: 12px; }
.summary small { margin-top: 0; line-height: 1.3; }
.summary strong { font-size: 23px; line-height: 1.25; font-variant-numeric: tabular-nums; }
.summary div:nth-child(2) strong { color: #ce4343; }
.help, small { color: var(--text-secondary, #65758b); }
small { display: block; margin-top: 4px; }
.high { color: #cf3030; }
.pages { margin-top: 16px; display: flex; justify-content: flex-end; align-items: center; gap: 12px; }
article { padding: 14px 0; border-bottom: 1px solid #e8edf3; }
</style>
