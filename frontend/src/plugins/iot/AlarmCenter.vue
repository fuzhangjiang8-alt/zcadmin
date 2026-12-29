<!-- 历史告警按首次超限分页；已恢复和已确认是两个独立时间点。 -->
<template>
  <a-drawer open :title="t('iot.center')" width="min(550px, 100vw)" @close="emit('close')">
    <a-space wrap>
      <a-select v-model:value="status" style="min-width: 150px">
        <a-select-option v-for="s in statuses" :key="s" :value="s">{{ t('iot.' + s) }}</a-select-option>
      </a-select>
      <a-button :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    </a-space>
    <a-alert v-if="isError" type="error" :message="t('common.loadError')" />
    <a-spin v-else :spinning="isLoading">
      <a-empty v-if="!isLoading && !data?.items.length" />
      <article v-for="a in data?.items" :key="a.alarm_id">
        <a-tag :color="!a.active ? 'green' : a.ack_at ? 'orange' : 'red'">
          {{ t(!a.active ? 'iot.cleared' : a.ack_at ? 'iot.acknowledged' : 'iot.pending') }}
        </a-tag>
        <strong>{{ a.name }}</strong> · {{ a.code }}
        <p>{{ a.metric }} · {{ a.value }} {{ a.unit }} &gt; {{ a.upper_limit }} {{ a.unit }}</p>
        <div>{{ t('iot.trigger') }} · {{ time(a.raised_at) }}</div>
        <div v-if="a.ack_at">{{ t('iot.acknowledged') }} · {{ time(a.ack_at) }}</div>
        <div v-if="a.cleared_at">{{ t('iot.cleared') }} · {{ time(a.cleared_at) }}</div>
        <OperationTrail resource-type="iot_reading" :resource-id="a.alarm_id" />
        <a-popconfirm v-if="a.active && !a.ack_at" :title="t('iot.ackHint')" @confirm="emit('ack', a.device_id, a.alarm_id)">
          <a-button v-perm="PERMS.ALARM_ACK" :disabled="saving" size="small">{{ t('iot.ack') }}</a-button>
        </a-popconfirm>
      </article>
    </a-spin>
    <a-space v-if="page > 1 || data?.has_next">
      <a-button :disabled="page === 1" @click="page--">{{ t('iot.prev') }}</a-button>
      {{ page }}
      <a-button :disabled="!data?.has_next || page >= 5000" @click="page++">{{ t('iot.next') }}</a-button>
    </a-space>
  </a-drawer>
</template>
<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';
import OperationTrail from '../../components/OperationTrail.vue';
import { PERMS } from '../../permissions';
import type { components } from '../../types/api';

defineProps<{ saving: boolean }>();
const emit = defineEmits<{ close: []; ack: [device: string, alarm: string] }>();
const { t, locale } = useI18n();
const time = (value: string) => new Date(value).toLocaleString(locale.value);
const statuses = ['all', 'pending', 'acknowledged', 'cleared'];
const status = ref('all');
const page = ref(1);
watch(status, () => { page.value = 1; });
const { data, isLoading, isFetching, isError, refetch } = useQuery({
  queryKey: computed(() => ['iot', 'alarms', status.value, page.value] as const),
  queryFn: ({ signal, queryKey: [, , filter, current] }) =>
    http.get<components['schemas']['AlarmPage']>('/api/iot/alarms?status=' + filter + '&page=' + current, signal),
  refetchInterval: 30000,
  staleTime: 0,
});
</script>
<style scoped>
article { padding: 16px 0; border-bottom: 1px solid #e8edf3; line-height: 1.9; overflow-wrap: anywhere; }
p { margin: 4px 0; }
</style>
