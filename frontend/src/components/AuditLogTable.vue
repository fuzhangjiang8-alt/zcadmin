<template>
  <PageCard :title="t('audit.logTitle')" :description="t('pages.audit')">
    <template #filters>
      <a-select
        v-model:value="resourceType"
        :options="resourceOptions"
        allow-clear
        :placeholder="t('audit.resourcePlaceholder')"
        style="width: 160px"
      />
      <a-select
        v-model:value="action"
        :options="actionOptions"
        show-search option-filter-prop="label"
        allow-clear
        :placeholder="t('audit.actionPlaceholder')"
        style="width: 240px"
      />
      <a-select v-model:value="requestOrigin" allow-clear :placeholder="t('origin.request')" style="width: 155px"
        :options="operationKinds.map(value => ({ value, label: t('origin.' + value) }))" />
      <a-input v-model:value="resourceId" allow-clear :maxlength="128" :placeholder="t('origin.resourceId')" style="width: 200px" @press-enter="applyFilters" />
      <a-range-picker
        :value="timeRange ?? undefined" @update:value="timeRange = $event ? [String($event[0]), String($event[1])] : null" value-format="YYYY-MM-DD HH:mm:ss"
        show-time
        allow-clear
        style="width: 340px"
      />
      <a-input v-model:value="ipFilter" allow-clear :placeholder="t('audit.ipPlaceholder')" style="width: 140px" @press-enter="applyFilters" />
      <a-auto-complete v-model:value="uaFilter" allow-clear :placeholder="t('origin.lookup')" style="width: 210px"
        :options="['ZcMobile/', 'ZcDesktop/', 'Mozilla/'].map((value, i) => ({ value, label: t('origin.' + ['mobile','desktop','browser'][i]) + ' · ' + value }))" />
      <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
        :stale="!!query.data.value" :total="query.data.value?.page.total" @refresh="reload" />
    </template>
    <template #actions>
      <slot name="actions" />
    </template>
    <a-alert v-if="actionsQuery.isError.value || statsQuery.isError.value || alertsQuery.isError.value"
      type="warning" show-icon :message="t('systemUi.auditExtras')">
      <template #action><a-button @click="loadExtras">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <AuditStatsBar v-if="stats" :stats="stats" :alert-stats="alertStats" :delivery-stats="deliveryStats" />
    <a-alert v-for="al in alerts" :key="al.id" type="warning" show-icon style="margin-bottom: 8px">
      <template #message>
        {{ t('audit.alertBanner', { action: label(al.action), user: al.username ? t('audit.alertUserSuffix', { name: al.username }) : '', count: al.count }, al.count) }}
      </template>
      <template #action>
        <a-button v-perm="PERMS.AUDIT_ALERT" size="small" @click="ackAlert(al)">{{ t('audit.handle') }}</a-button>
      </template>
    </a-alert>
    <a-alert
      type="info"
      show-icon
      :message="t('audit.logHint')" :description="t('origin.hint')"
      style="margin-bottom: 16px"
    />
    <a-table
      v-bind="TABLE_PROPS"
      :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
      :data-source="logs"
      :loading="loading"
      row-key="id"
      :pagination="{
        current: page,
        pageSize: size,
        total,
        showSizeChanger: true,
        showTotal: (total: number) => t('audit.totalCount', { n: total }),
      }"
      @change="onTableChange"
    >
      <template #emptyText>
        <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
      </template>
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'result'">
          <a-tag :color="record.result === 'success' ? 'green' : 'red'">
            {{ record.result === 'success' ? t('audit.resultSuccess') : record.result === 'failed' ? t('audit.resultFailed') : record.result }}
          </a-tag>
        </template>
        <template v-else-if="column.key === 'userAgent'">
          <SessionOrigin :ua="record.userAgent" :detail="record.detail" />
        </template>
        <template v-else-if="column.key === 'action'">
          <a-tooltip :title="record.action">{{ label(record.action) }}</a-tooltip>
        </template>
        <template v-else-if="column.key === 'resourceType'">
          <a-tooltip :title="record.resourceType">{{ resourceLabel(record.resourceType) }}</a-tooltip>
        </template>
        <template v-else-if="column.key === 'detail'">
          <span class="detail">{{ compact(record.detail) }}</span>
          <a-button type="link" size="small" class="detail-link" @click="emit('detail', record)">{{ t('audit.detail') }}</a-button>
        </template>
      </template>
    </a-table>
  </PageCard>
</template>
<script setup lang="ts">
import { RangePicker as ARangePicker } from 'ant-design-vue';
// =============================================================================
// 审计日志表格（筛选 + 统计 + 告警横幅 + 列表）
//
// 只负责「读」；打开的弹窗由父页面通过 #actions 插槽提供。
// 对外暴露 reload()，供导入/回滚后刷新。
// =============================================================================
import { computed, ref, watch } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { TablePaginationConfig } from 'ant-design-vue';
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList, useValidPage } from '../features/system/useSystemList';
import { ApiError, http } from '../api/client';
import { PERMS } from '../permissions';
import PageCard from './layout/PageCard.vue';
import AuditStatsBar from './AuditStatsBar.vue';
import { TABLE_PROPS } from './layout/table';
import { formatDateTime } from '../utils/datetime';
import { operationKinds, operationSource } from '../utils/user-agent';
import SessionOrigin from './SessionOrigin.vue';
import { summarizeDetail } from '../utils/audit-detail';
import { useAuditActionLabel } from '../composables/useAuditActionLabel';
import type { AuditAlert, AuditLogVo, AuditStats, AlertStats, DeliveryStats } from '../types/audit';
import type { PageResult } from '../types/page';
const emit = defineEmits<{ (e: 'detail', record: AuditLogVo): void }>();
const { t } = useI18n();
/** 动作码 → 可读标签（未收录回落原码；原码保留在 tooltip / title 中）。 */
const { label, resourceLabel, fieldLabels } = useAuditActionLabel();
const queryClient = useQueryClient();
const action = ref<string | undefined>(undefined);
const resourceType = ref<string | undefined>(undefined);
const requestOrigin = ref<string>();
const resourceId = ref('');
const ipFilter = ref('');
const uaFilter = ref('');
// 界面只记本地日期字符串；提交时沿用原来的 UTC ISO 时间契约。
const timeRange = ref<[string, string] | null>(null);
const { tools, page, size } = useSystemList('AuditLogs', { action, resourceType, resourceId, requestOrigin, ipFilter, uaFilter, timeRange });
const applied = ref(filters());
watch([action, resourceType, requestOrigin, timeRange], applyFilters);
watch([ipFilter, uaFilter, resourceId], (_, __, cleanup) => {
  const timer = window.setTimeout(applyFilters, 400);
  cleanup(() => window.clearTimeout(timer));
});
const query = useQuery({
  queryKey: computed(() => ['audit-logs', page.value, size.value, applied.value] as const),
  queryFn: ({ signal }) => {
    const params = new URLSearchParams({ page: String(page.value), size: String(size.value) });
    if (applied.value.requestOrigin) params.set('requestOrigin', applied.value.requestOrigin);
    if (applied.value.resourceId) params.set('resourceId', applied.value.resourceId);
    if (applied.value.action) params.set('action', applied.value.action);
    if (applied.value.ip) params.set('ip', applied.value.ip);
    if (applied.value.ua) params.set('userAgent', applied.value.ua);
    if (applied.value.from) params.set('from', applied.value.from);
    if (applied.value.to) params.set('to', applied.value.to);
    if (applied.value.resourceType) params.set('resourceType', applied.value.resourceType);
    return http.get<PageResult<AuditLogVo>>(`/api/system/audit-logs?${params.toString()}`, signal);
  },
});
const logs = computed(() => query.data.value?.data ?? []);
const total = computed(() => query.data.value?.page.total ?? 0);
const loading = computed(() => query.isFetching.value);
useValidPage(page, size, () => query.data.value?.page.total);
const actionsQuery = useQuery({
  queryKey: ['audit-actions'],
  queryFn: ({ signal }) => http.get<string[]>('/api/system/audit-logs/actions', signal),
});
const actionOptions = computed(() =>
  // 下拉显示「可读标签（原码）」：既易读又能按原码搜索（show-search 匹配 label）。
  (actionsQuery.data.value ?? []).map((item) => {
    const readable = label(item);
    return { label: readable === item ? item : `${readable}（${item}）`, value: item };
  }),
);
const statsQuery = useQuery({
  queryKey: ['audit-stats'],
  queryFn: async ({ signal }) => {
    const [audit, alert, delivery] = await Promise.all([
      http.get<AuditStats>('/api/system/audit-logs/stats?days=7', signal),
      http.get<AlertStats>('/api/system/audit-alerts/stats?days=30', signal),
      http.get<DeliveryStats>('/api/system/audit-delivery-stats?days=30', signal),
    ]);
    return { audit, alert, delivery };
  },
});
const stats = computed(() => statsQuery.data.value?.audit ?? null);
const alertStats = computed(() => statsQuery.data.value?.alert ?? null);
const deliveryStats = computed(() => statsQuery.data.value?.delivery ?? null);
const alertsQuery = useQuery({
  queryKey: ['audit-alerts-open'],
  queryFn: ({ signal }) =>
    http.get<{ data: AuditAlert[] }>('/api/system/audit-alerts?page=1&size=3&unacked=true', signal),
});
const alerts = computed(() => alertsQuery.data.value?.data ?? []);
const resourceOptions = computed(() => [
  ...['im_message', 'iot_device', 'iot_reading'].map(value => ({ value, label: resourceLabel(value) })),
  { label: t('audit.resourceCustomer'), value: 'customer' },
  { label: t('audit.resourceContact'), value: 'contact' },
  { label: t('audit.resourceOpportunity'), value: 'opportunity' },
  { label: t('audit.resourceContract'), value: 'contract' },
  { label: t('audit.resourcePayment'), value: 'payment' },
  { label: t('audit.resourceUser'), value: 'user' },
  { label: t('audit.resourceRole'), value: 'role' },
  { label: t('audit.resourceMenu'), value: 'menu' },
  { label: t('audit.resourceDept'), value: 'dept' },
  { label: t('audit.resourcePost'), value: 'post' },
]);
const columns = computed(() => [
  { title: t('audit.colTime') + ' (UTC)', dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string }) => formatDateTime(text) },
  { title: t('audit.colAction'), dataIndex: 'action', key: 'action', width: 200 },
  { title: t('audit.colResource'), dataIndex: 'resourceType', key: 'resourceType', width: 130 },
  { title: t('audit.colResourceId'), dataIndex: 'resourceId', key: 'resourceId', width: 200 },
  { title: t('origin.request'), key: 'requestOrigin', width: 140,
    customRender: ({ record }: { record: AuditLogVo }) => t('origin.' + operationSource(record.detail)) },
  { title: t('origin.actor'), dataIndex: 'userId', key: 'userId', width: 170, ellipsis: true },
  { title: t('audit.colIp'), dataIndex: 'ip', key: 'ip', width: 140 },
  { title: t('origin.title'), dataIndex: 'userAgent', key: 'userAgent', width: 255, ellipsis: true },
  { title: t('audit.colResult'), dataIndex: 'result', key: 'result', width: 90 },
  // 摘要列放最后并固定：横向滚动时「结果」和「查看详情」入口不会滑出视野
  { title: t('audit.colSummary'), dataIndex: 'detail', key: 'detail', width: 260, fixed: 'right' as const },
]);
function compact(detail: Record<string, unknown> | null): string {
  return summarizeDetail(detail, fieldLabels.value);
}
// 日期选择器显示本地时间，接口筛选边界统一为 UTC。
function utc(value?: string) {
  return value ? new Date(value.replace(' ', 'T')).toISOString() : '';
}
/** 只保存可序列化条件，日志、告警、统计各自独立刷新。 */
function filters() {
  return { action: action.value, resourceType: resourceType.value, ip: ipFilter.value.trim(), ua: (uaFilter.value ?? '').trim(),
    requestOrigin: requestOrigin.value, resourceId: resourceId.value.trim(),
    from: utc(timeRange.value?.[0]), to: utc(timeRange.value?.[1]) };
}
function applyFilters() {
  const next = filters();
  if (JSON.stringify(next) === JSON.stringify(applied.value)) return;
  page.value = 1;
  applied.value = next;
}
function reload() {
  const previous = applied.value;
  applyFilters();
  if (previous === applied.value) void query.refetch();
}
function loadExtras() {
  void actionsQuery.refetch();
  void alertsQuery.refetch();
  loadStats();
}
function loadStats(): void {
  void statsQuery.refetch();
}
function onTableChange(pagination: TablePaginationConfig): void {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}
const ackMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/audit-alerts/${id}/ack`),
  onSuccess: () => {
    message.success(t('audit.handled'));
    void queryClient.invalidateQueries({ queryKey: ['audit-alerts-open'] });
    void queryClient.invalidateQueries({ queryKey: ['audit-stats'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('audit.handleFailed'));
  },
});
function ackAlert(alert: AuditAlert): void {
  ackMutation.mutate(alert.id);
}
defineExpose({ reload, loadStats });
</script>
<style scoped>
.detail {
  color: #64748b;
}
.detail-link {
  margin-left: 8px;
}
</style>
