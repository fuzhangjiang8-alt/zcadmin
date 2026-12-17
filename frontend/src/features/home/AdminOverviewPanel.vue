<template>
  <div class="admin-overview">
    <a-row :gutter="16" style="margin-bottom: 16px">
      <a-col v-for="card in statCards" :key="card.key" :xs="12" :lg="6">
        <div class="stat-card" :style="{ '--accent': card.accent }">
          <div class="stat-icon"><component :is="card.icon" /></div>
          <div>
            <div class="stat-label">{{ card.label }}</div>
            <div class="stat-value">{{ card.value }}</div>
          </div>
        </div>
      </a-col>
    </a-row>

    <a-card :title="t('home.selfCheck')" :bordered="false">
      <a-descriptions :column="2" size="small">
        <a-descriptions-item :label="t('home.backend')">
          <a-tag :color="backendOk ? 'green' : 'red'">{{ backendOk ? t('home.ok') : t('home.error') }}</a-tag>
        </a-descriptions-item>
        <a-descriptions-item :label="t('home.currentUser')">{{ username || '-' }}</a-descriptions-item>
        <a-descriptions-item :label="t('home.permCount')">{{ permText }}</a-descriptions-item>
        <a-descriptions-item :label="t('home.activePlugins')">
          <a-space v-if="enabledPlugins.length > 0" wrap>
            <a-tag v-for="p in enabledPlugins" :key="p.id" color="blue">{{ pluginName(p) }}</a-tag>
          </a-space>
          <span v-else>-</span>
        </a-descriptions-item>
      </a-descriptions>
    </a-card>

    <a-card v-if="riskVisible" :title="t('home.riskTitle', { days: riskDays })" :bordered="false" style="margin-top: 16px">
      <a-radio-group v-model:value="riskDays" button-style="solid">
        <a-radio-button :value="7">{{ t('home.days', { n: 7 }) }}</a-radio-button>
        <a-radio-button :value="30">{{ t('home.days', { n: 30 }) }}</a-radio-button>
        <a-radio-button :value="90">{{ t('home.days', { n: 90 }) }}</a-radio-button>
      </a-radio-group>
      <a-divider />
      <a-row :gutter="16">
        <a-col :span="6"><a-statistic :title="t('home.successLogin')" :value="risk.success" /></a-col>
        <a-col :span="6"><a-statistic :title="t('home.failedLogin')" :value="risk.failed" /></a-col>
        <a-col :span="6"><a-statistic :title="t('home.locked')" :value="risk.locked" /></a-col>
        <a-col :span="6"><a-statistic :title="t('home.newDevices')" :value="risk.newDevices" /></a-col>
      </a-row>
      <a-divider />
      <a-row :gutter="24">
        <a-col :span="14">
          <div class="section-title">{{ t('home.dailyTrend') }}</div>
          <a-table :data-source="risk.byDay" :pagination="false" size="small" row-key="day" :columns="dayColumns" />
        </a-col>
        <a-col :span="10">
          <div class="section-title">{{ t('home.highRisk') }}</div>
          <a-empty v-if="risk.topFailed.length === 0" :description="t('home.noFailed')" />
          <a-tag v-for="u in risk.topFailed" :key="u.username" color="red" class="risk-tag">
            {{ u.username }} · {{ u.count }}
          </a-tag>
        </a-col>
      </a-row>
    </a-card>
  </div>
</template>

<script setup lang="ts">
// =============================================================================
// 管理员概览面板（原首页内容迁出）：系统自检 + 登录风控看板
//
// 职责：给平台/租户管理员看运行状态与安全态势；首页改为业务工作台后在「系统概览」页签展示。
// 边界：风控数据仅对有审计权限的用户请求与展示，避免普通用户看到租户级安全数据。
// =============================================================================

import { computed, ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { ApiOutlined, CheckCircleOutlined, SafetyCertificateOutlined, WarningOutlined } from '@ant-design/icons-vue';
import type { TableColumnsType } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import { useSession } from '../../stores/session';

interface LoginRisk {
  days: number;
  success: number;
  failed: number;
  locked: number;
  newDevices: number;
  byDay: { day: string; success: number; failed: number }[];
  topFailed: { username: string; count: number }[];
}

interface PluginInfoVo {
  id: string;
  name: string;
  version: string;
  order: number;
}

const props = defineProps<{ riskVisible: boolean }>();
const { t } = useI18n();
const riskDays = ref(30);
const { currentUser } = useSession();

const pluginsQuery = useQuery({
  queryKey: ['system-plugins'],
  queryFn: ({ signal }) => http.get<PluginInfoVo[]>('/api/system/plugins', signal),
});
const username = computed(() => currentUser.value?.username ?? '');
const permissions = computed(() => currentUser.value?.permissions ?? []);
const enabledPlugins = computed(() => pluginsQuery.data.value ?? []);
const backendOk = computed(() => currentUser.value !== null);
// 超管权限集是通配符 `*`（数组长度为 1），直接显示数字会误导为「只有 1 个权限」。
const permText = computed(() => (permissions.value.includes('*') ? t('home.allPerms') : String(permissions.value.length)));

/** 已知插件按 id 用当前语言展示；第三方/新插件回落后端声明的名称。 */
function pluginName(plugin: PluginInfoVo): string {
  const key = `home.plugin_${plugin.id}`;
  const translated = t(key);
  return translated === key ? plugin.name : translated;
}

// queryKey 含天数：切换 7/30/90 天时自动重新请求，无需手动 refetch。
const riskQuery = useQuery({
  queryKey: computed(() => ['login-risk', riskDays.value] as const),
  queryFn: ({ signal }) => http.get<LoginRisk>(`/api/system/login-risk?days=${riskDays.value}`, signal),
  enabled: computed(() => props.riskVisible),
});
const risk = computed<LoginRisk>(
  () =>
    riskQuery.data.value ?? { days: riskDays.value, success: 0, failed: 0, locked: 0, newDevices: 0, byDay: [], topFailed: [] },
);

const statCards = computed(() => [
  { key: 'plugins', icon: ApiOutlined, label: t('home.activePlugins'), value: enabledPlugins.value.length, accent: '#4f46e5' },
  { key: 'perms', icon: SafetyCertificateOutlined, label: t('home.permCount'), value: permText.value, accent: '#0284c7' },
  { key: 'success', icon: CheckCircleOutlined, label: t('home.successLogin'), value: risk.value.success, accent: '#059669' },
  { key: 'failed', icon: WarningOutlined, label: t('home.failedLogin'), value: risk.value.failed, accent: '#d97706' },
]);

const dayColumns = computed<TableColumnsType>(() => [
  { title: t('home.day'), dataIndex: 'day', key: 'day' },
  { title: t('home.success'), dataIndex: 'success', key: 'success' },
  { title: t('home.failed'), dataIndex: 'failed', key: 'failed' },
]);
</script>

<style scoped>
.stat-card {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 16px 18px;
  border-radius: var(--ad-radius-md);
  background: var(--ad-color-surface);
  border: 1px solid var(--ad-border);
  box-shadow: var(--ad-shadow-card);
  transition: transform 0.2s ease, box-shadow 0.2s ease;
}
.stat-card:hover { transform: translateY(-2px); box-shadow: var(--ad-shadow-hover); }
.stat-icon {
  width: 42px;
  height: 42px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 20px;
  border-radius: var(--ad-radius-sm);
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 12%, #fff);
}
.stat-label { font-size: 12px; color: var(--ad-color-text-secondary); }
.stat-value { font-size: 22px; font-weight: 700; color: var(--ad-color-text); }
.section-title { margin-bottom: 8px; font-weight: 600; }
.risk-tag { margin: 0 8px 8px 0; }
</style>
