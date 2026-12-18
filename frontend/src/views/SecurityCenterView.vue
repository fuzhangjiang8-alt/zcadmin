<template>
  <div class="page">
    <PageCard :title="t('securityCenter.title')" :description="t('pages.security')">
      <template #actions>
        <span v-if="data" class="generated-at">
          {{ t('securityCenter.generatedAt') }}：{{ formatDateTime(data.generatedAt) }}
        </span>
        <a-button :loading="isFetching" @click="() => query.refetch()">{{ t('common.refresh') }}</a-button>
      </template>

      <a-alert v-if="query.isError.value" type="warning" show-icon :message="t(data ? 'common.staleData' : 'securityCenter.loadFailed')" />
      <a-skeleton v-else-if="!data" active />
      <a-row v-if="data" :gutter="16" class="stats-row">
        <a-col v-for="card in statCards" :key="card.key" :xs="12" :lg="6">
          <div class="stat-card" :style="{ '--accent': card.accent }">
            <div class="stat-label">{{ card.label }}</div>
            <div class="stat-value">{{ card.value }}</div>
          </div>
        </a-col>
      </a-row>

      <a-alert
        v-if="data?.auditChain"
        :type="data.auditChain.valid ? 'success' : 'error'"
        show-icon
        class="chain-alert"
      >
        <template #message>
          {{ data.auditChain.valid ? t('securityCenter.chainValid') : t('securityCenter.chainBroken') }}
          · {{ t('securityCenter.chainChecked', { n: data.auditChain.checked }) }}
          <template v-if="!data.auditChain.valid && data.auditChain.brokenAt">
            · {{ t('securityCenter.chainReason', { reason: data.auditChain.reason ?? '-', id: data.auditChain.brokenAt }) }}
          </template>
        </template>
      </a-alert>

      <a-card :bordered="false" :title="t('securityCenter.myNotifications')" class="section-card">
        <a-alert v-if="notificationsQuery.isError.value" type="warning" show-icon :message="t(notificationsQuery.data.value ? 'common.staleData' : 'common.loadError')">
          <template #action><a-button :loading="notificationsLoading" @click="notificationsQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
        </a-alert>
        <a-table v-if="notificationsQuery.data.value || notificationsLoading"
          v-bind="TABLE_PROPS"
          :columns="notificationColumns"
          :data-source="myNotifications"
          :loading="notificationsLoading"
          :pagination="false"
          row-key="id"
          size="small"
        >
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'createdAt'">{{ formatDateTime(record.createdAt) }}</template>
            <template v-else-if="column.key === 'read'">
              <a-space>
                <a-tag :color="record.read ? 'default' : 'orange'">
                  {{ record.read ? t('securityCenter.readDone') : t('securityCenter.unread') }}
                </a-tag>
                <a-button v-if="!record.read" :disabled="markReadMutation.isPending.value" type="link" size="small" @click="markRead(record.id)">
                  {{ t('securityCenter.markRead') }}
                </a-button>
              </a-space>
            </template>
          </template>
        </a-table>
      </a-card>

      <a-card v-if="data" :bordered="false" :title="t('securityCenter.adminsWithoutMfa')" class="section-card">
        <a-table
          v-bind="TABLE_PROPS"
          :columns="adminColumns"
          :data-source="data?.adminsWithoutMfa ?? []"
          :loading="isFetching"
          :pagination="false"
          row-key="userId"
          size="small"
        >
          <template #emptyText>
            <a-empty :description="t('securityCenter.noAdminsWithoutMfa')" />
          </template>
        </a-table>
      </a-card>

      <AppCredentialsCard />

      <OidcProvidersCard />

      <a-card v-if="data" :bordered="false" :title="t('securityCenter.recentEvents')" class="section-card">
        <a-table
          v-bind="TABLE_PROPS"
          :columns="eventColumns"
          :data-source="data?.recentHighRisk ?? []"
          :loading="isFetching"
          :pagination="false"
          row-key="id"
          size="small"
        >
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'createdAt'">{{ formatDateTime(record.createdAt) }}</template>
            <template v-else-if="column.key === 'action'">
              <a-tooltip :title="record.action">{{ label(record.action) }}</a-tooltip>
            </template>
            <template v-else-if="column.key === 'result'">
              <a-tag :color="record.result === 'success' ? 'green' : 'red'">{{ record.result }}</a-tag>
            </template>
          </template>
        </a-table>
      </a-card>
    </PageCard>
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 安全中心（S12）：登录失败 / 锁定 / MFA 覆盖 / 令牌 / 高危事件 / 审计链完整性。
//
// 边界：纯只读聚合展示；处置动作回各自模块（会话强制下线在系统管理·在线会话，
// MFA 设置在用户菜单的安全设置）。
// =============================================================================

import { computed } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../api/client';
import PageCard from '../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../components/layout/table';
import { useAuditActionLabel } from '../composables/useAuditActionLabel';
import { formatDateTime } from '../utils/datetime';
import AppCredentialsCard from '../features/security/AppCredentialsCard.vue';
import OidcProvidersCard from '../features/security/OidcProvidersCard.vue';
import {
  DesktopOutlined,
  KeyOutlined,
  LockOutlined,
  SafetyCertificateOutlined,
  WarningOutlined,
} from '@ant-design/icons-vue';

interface AdminWithoutMfa {
  userId: string;
  username: string;
  displayName: string;
}
interface SecurityEvent {
  id: string;
  action: string;
  username: string | null;
  resourceType: string;
  resourceId: string | null;
  result: string;
  ip: string | null;
  createdAt: string;
}
interface ChainReport {
  tenantId: string;
  checked: number;
  valid: boolean;
  brokenAt: string | null;
  reason: string | null;
}
interface MyNotification {
  id: string;
  kind: string;
  title: string;
  content: string;
  status: string;
  read: boolean;
  createdAt: string;
}
interface SecurityCenter {
  generatedAt: string;
  failedLogins24h: number;
  lockedAccounts: number;
  newDevices7d: number;
  activeSessions: number;
  activeTokens: number;
  tokensNeverUsed: number;
  adminsWithoutMfa: AdminWithoutMfa[];
  recentHighRisk: SecurityEvent[];
  auditChain: ChainReport;
}

const { t } = useI18n();
const { label } = useAuditActionLabel();

const query = useQuery({
  queryKey: ['security-center'],
  queryFn: ({ signal }) => http.get<SecurityCenter>('/api/system/security-center', signal),
});
const queryClient = useQueryClient();
const notificationsQuery = useQuery({
  queryKey: ['my-notifications'],
  queryFn: ({ signal }) => http.get<MyNotification[]>('/api/system/notifications', signal),
});
const myNotifications = computed(() => notificationsQuery.data.value ?? []);
const notificationsLoading = computed(() => notificationsQuery.isFetching.value);
const markReadMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/notifications/${id}/read`),
  onSuccess: () => void queryClient.invalidateQueries({ queryKey: ['my-notifications'] }),
  onError: error => message.error(error instanceof ApiError ? error.message : t('systemUi.readFailed')),
});
function markRead(id: string): void {
  markReadMutation.mutate(id);
}

const data = computed(() => query.data.value);
const isFetching = computed(() => query.isFetching.value);


const statCards = computed(() => {
  const d = data.value;
  return [
    { key: 'failed', icon: WarningOutlined, label: t('securityCenter.failed24h'), value: d?.failedLogins24h ?? 0, accent: (d?.failedLogins24h ?? 0) > 0 ? '#dc2626' : '#16a34a' },
    { key: 'locked', icon: LockOutlined, label: t('securityCenter.locked'), value: d?.lockedAccounts ?? 0, accent: (d?.lockedAccounts ?? 0) > 0 ? '#d97706' : '#16a34a' },
    { key: 'devices', icon: DesktopOutlined, label: t('securityCenter.newDevices7d'), value: d?.newDevices7d ?? 0, accent: '#0284c7' },
    { key: 'sessions', icon: SafetyCertificateOutlined, label: t('securityCenter.activeSessions'), value: d?.activeSessions ?? 0, accent: '#4f46e5' },
    { key: 'tokens', icon: KeyOutlined, label: t('securityCenter.activeTokens'), value: d?.activeTokens ?? 0, accent: '#7c3aed' },
    { key: 'never', icon: KeyOutlined, label: t('securityCenter.tokensNeverUsed'), value: d?.tokensNeverUsed ?? 0, accent: '#64748b' },
  ];
});

const notificationColumns = computed(() => [
  { title: t('securityCenter.colTime'), dataIndex: 'createdAt', key: 'createdAt', width: 180 },
  { title: t('securityCenter.colKind'), dataIndex: 'kind', key: 'kind', width: 180 },
  { title: t('securityCenter.colUser'), dataIndex: 'title', key: 'title' },
  { title: t('securityCenter.colRead'), dataIndex: 'read', key: 'read', width: 200 },
]);

const adminColumns = computed(() => [
  { title: t('securityCenter.username'), dataIndex: 'username', key: 'username' },
  { title: t('securityCenter.displayName'), dataIndex: 'displayName', key: 'displayName' },
]);

const eventColumns = computed(() => [
  { title: t('securityCenter.colTime'), dataIndex: 'createdAt', key: 'createdAt', width: 180 },
  { title: t('securityCenter.colAction'), dataIndex: 'action', key: 'action', width: 220 },
  { title: t('securityCenter.colUser'), dataIndex: 'username', key: 'username', width: 140 },
  { title: t('securityCenter.colResource'), dataIndex: 'resourceType', key: 'resourceType', width: 160 },
  { title: t('securityCenter.colResult'), dataIndex: 'result', key: 'result', width: 100 },
  { title: t('securityCenter.colIp'), dataIndex: 'ip', key: 'ip', width: 140 },
]);
</script>

<style scoped>
.generated-at {
  color: var(--ad-color-text-secondary);
  font-size: 12px;
}
.stats-row {
  margin-bottom: 16px;
}
.stat-card {
  padding: 16px 18px;
  border: 1px solid var(--ad-border);
  border-radius: 12px;
  background: var(--ad-color-surface);
}
.stat-label {
  color: var(--ad-color-text-secondary);
  font-size: 12px;
}
.stat-value {
  margin-top: 4px;
  color: var(--accent, var(--ad-color-text));
  font-size: 26px;
  font-weight: 700;
  line-height: 1.2;
}
.chain-alert {
  margin-bottom: 16px;
}
.section-card {
  margin-bottom: 16px;
}
.section-card:last-child {
  margin-bottom: 0;
}
</style>
