<!-- 平台计费操作和回填进度。写入按权限和确认执行，关闭面板不取消后台任务。 -->
<template>
  <div style="margin-block: 12px">
    <a-space wrap>
      <a-button v-perm="PERMS.TENANT_EDIT" :disabled="busy || !month" @click="confirm('generate', '?month=' + month, month)">{{ t('tenants.generate') }}</a-button>
      <a-button v-perm="PERMS.TENANT_EDIT" :disabled="busy" @click="confirm('overdue/scan')">{{ t('tenants.overdueScan') }}</a-button>
      <a-button v-perm="PERMS.TENANT_EDIT" :disabled="busy" @click="confirm('collections/reminders/scan')">{{ t('tenants.promiseScan') }}</a-button>
      <a-button @click="visible = !visible">{{ t('tenants.backfills') }}</a-button>
      <span v-if="!month">{{ t('tenants.pickMonth') }}</span>
    </a-space>
    <template v-if="visible">
      <a-alert type="info" show-icon style="margin-block: 10px" :message="t('tenants.backfillHelp')" />
      <a-space wrap>
        <a-space v-perm="PERMS.TENANT_EDIT">
          <a-input v-model:value="start" type="month" :aria-label="t('tenants.fromMonth')" />
          <a-input v-model:value="end" type="month" :aria-label="t('tenants.toMonth')" />
          <a-button :disabled="busy || !start || !end || start > end || active || isError || isFetching" @click="confirm('backfills', '?from=' + start + '&amp;to=' + end, start + ' — ' + end)">
            {{ t('tenants.backfill') }}
          </a-button>
        </a-space>
        <a-button :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
      </a-space>
      <a-alert v-if="isError" type="warning" :message="t('tenants.billLoadFailed')" />
      <a-table v-else row-key="id" :data-source="data || []" size="small" :pagination="{ pageSize: 4 }" :columns="columns" :scroll="{ x: 760 }">
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'period'">{{ record.startMonth.slice(0,7) }} — {{ record.endMonth.slice(0,7) }}</template>
          <template v-if="column.key === 'state'">{{ t('tenants.job.' + record.status) }}</template>
          <template v-if="column.key === 'next'">{{ record.status === 'succeeded' ? '—' : record.nextMonth.slice(0,7) }}</template>
          <template v-if="column.key === 'updated'">{{ formatDateTime(record.updatedAt) }}</template>
          <a-space v-if="column.key === 'actions'" v-perm="PERMS.TENANT_EDIT">
            <a-button v-if="running(record)" type="link" danger :disabled="busy" @click="control(record, 'cancel')">{{ t('tenants.stop') }}</a-button>
            <a-button v-if="['cancelled','failed'].includes(record.status)" type="link" :disabled="busy || active" @click="control(record, 'retry')">{{ t('tenants.resume') }}</a-button>
          </a-space>
        </template>
      </a-table>
    </template>
  </div>
</template>
<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { components } from '../../types/api';
import { PERMS } from '../../permissions';
import { formatDateTime } from '../../utils/datetime';

type Job = components['schemas']['Backfill'];
const props = defineProps<{ month: string }>();
const { t } = useI18n();
const client = useQueryClient();
const base = '/api/system/tenants/bills/';
const busy = ref(false);
const visible = ref(false);
const start = ref(props.month);
const end = ref(props.month);
const running = (job: Job) => ['pending', 'running'].includes(job.status);
const columns = computed(() => [
  { title: t('tenants.colMonth'), key: 'period' }, { title: t('tenants.colStatus'), key: 'state' },
  { title: t('tenants.nextMonth'), key: 'next' }, { title: t('tenants.generated'), dataIndex: 'generated' },
  { title: t('exports.attempts'), dataIndex: 'attempts' }, { title: t('tenants.colTime'), key: 'updated' },
  { title: t('tenants.colActions'), key: 'actions' },
]);
const { data, isFetching, isError, refetch } = useQuery({
  queryKey: ['tenant-bills', 'backfills'], enabled: visible, staleTime: 0,
  queryFn: ({ signal }) => http.get<Job[]>(base + 'backfills', signal),
  refetchInterval: query => query.state.data?.some(running) ? 5000 : false,
});
const active = computed(() => !!data.value?.some(running));
watch(active, (next, old) => {
  if (old && !next) void client.invalidateQueries({ queryKey: ['tenant-bills'] });
});
function control(job: Job, action: 'cancel' | 'retry') {
  confirm('backfills/' + job.id + '/' + action, '', job.startMonth.slice(0, 7) + ' — ' + job.endMonth.slice(0, 7));
}
/** 确认时冻结路径及范围，防止切换月份后提交错误账期。 */
function confirm(path: string, query = '', scope = '') {
  if (busy.value) return;
  const key = path.endsWith('cancel') ? 'stop' : path.endsWith('retry') ? 'resume' :
    path === 'backfills' ? 'backfill' : path === 'generate' ? 'generate' : path === 'overdue/scan' ? 'overdueScan' : 'promiseScan';
  Modal.confirm({
    title: t('tenants.' + key) + ' ' + scope, content: t('tenants.platformConfirm'),
    onOk: async () => {
      if (busy.value) return;
      busy.value = true;
      try {
        const result = await http.post<{ generated?: number; scanned?: number }>(base + path + query);
        message.success(path.startsWith('backfills') ? t('tenants.jobUpdated') :
          t('tenants.affected', { count: result.generated ?? result.scanned ?? 0 }));
      } catch (error) {
        message.error(error instanceof ApiError ? error.message : t('tenants.billUpdateFailed'));
      } finally {
        busy.value = false;
        void client.invalidateQueries({ queryKey: ['tenant-bills'] });
      }
    },
  });
}
</script>
