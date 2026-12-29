<template>
  <div v-if="riskVisible" class="admin-overview">
    <div class="period">
      <h3>{{ t('home.riskTitle', { days: riskDays }) }}</h3>
      <a-radio-group v-model:value="riskDays" button-style="solid">
        <a-radio-button v-for="days in [7, 30, 90]" :key="days" :value="days">{{ t('home.days', { n: days }) }}</a-radio-button>
      </a-radio-group>
    </div>
    <a-alert v-if="riskQuery.isError.value" type="warning" show-icon class="risk-error"
      :message="t(risk ? 'common.staleData' : 'common.loadError')">
      <template #action><a-button :loading="riskQuery.isFetching.value" @click="riskQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-row :gutter="[16, 12]" style="margin-bottom: 16px">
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

    <div class="panels">
      <a-card :title="t('home.dailyTrend')" :bordered="false" class="trend">
        <a-skeleton v-if="riskQuery.isLoading.value" active />
        <a-table v-else-if="risk" :data-source="risk.byDay" :pagination="false" size="small" row-key="day" :columns="dayColumns">
          <template #bodyCell="{ column, record }">
            <template v-if="column.key === 'success' || column.key === 'failed'">
              <div class="measure" :class="column.key">
                <span>{{ record[column.key] }}</span>
                <div class="track" aria-hidden="true"><div :style="{ width: record[column.key] / peak * 100 + '%' }" /></div>
              </div>
            </template>
          </template>
        </a-table>
        <span v-else>—</span>
      </a-card>
      <div class="aside">
        <a-card v-if="risk" :title="t('home.highRisk')" :bordered="false">
          <a-empty v-if="risk.topFailed.length === 0" :description="t('home.noFailed')" />
          <a-tag v-for="u in risk.topFailed" :key="u.username" color="red" class="risk-tag">
            {{ u.username }} · {{ u.count }}
          </a-tag>
        </a-card>
        <a-card :title="t('home.selfCheck')" :bordered="false">
          <a-descriptions :column="1" size="small">
            <a-descriptions-item :label="t('home.backend')">
              <a-tag :color="backendOk ? 'green' : 'red'">{{ backendOk ? t('home.ok') : t('home.error') }}</a-tag>
            </a-descriptions-item>
            <a-descriptions-item :label="t('home.currentUser')">{{ username || '-' }}</a-descriptions-item>
            <a-descriptions-item :label="t('home.permCount')">{{ permText }}</a-descriptions-item>
            <a-descriptions-item :label="t('home.activePlugins')">
              <a-space v-if="enabledPlugins.length > 0" wrap>
                <a-tooltip v-for="p in enabledPlugins" :key="p.id" :title="t('home.pluginBuild', {
                  id: p.id, deps: p.dependsOn?.join(', ') || '—', migration: p.bundledMigration ?? '—' })">
                  <a-tag color="blue" tabindex="0">{{ pluginName(p) }} {{ p.version }}</a-tag>
                </a-tooltip>
              </a-space>
              <span v-else>-</span>
            </a-descriptions-item>
          </a-descriptions>
        </a-card>
      </div>
    </div>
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
import { DesktopOutlined, CheckCircleOutlined, LockOutlined, WarningOutlined } from '@ant-design/icons-vue';
import type { TableColumnsType } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { components } from '../../types/api';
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

type PluginInfoVo = components['schemas']['PluginInfoVo'];
const props = defineProps<{ riskVisible: boolean; plugins?: PluginInfoVo[] }>();
const { t } = useI18n();
const riskDays = ref(30);
const { currentUser } = useSession();

// 与工作台共用一次插件查询，不单独请求或缓存。
const username = computed(() => currentUser.value?.username ?? '');
const permissions = computed(() => currentUser.value?.permissions ?? []);
const enabledPlugins = computed(() => props.plugins ?? []);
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
// 查询未完成或失败时不把未知数据当成零次登录。
const risk = riskQuery.data;

const statCards = computed(() => [
  { key: 'success', icon: CheckCircleOutlined, label: t('home.successLogin'), value: risk.value?.success ?? '—', accent: '#059669' },
  { key: 'failed', icon: WarningOutlined, label: t('home.failedLogin'), value: risk.value?.failed ?? '—', accent: '#d97706' },
  { key: 'locked', icon: LockOutlined, label: t('home.locked'), value: risk.value?.locked ?? '—', accent: '#dc425b' },
  { key: 'newDevices', icon: DesktopOutlined, label: t('home.newDevices'), value: risk.value?.newDevices ?? '—', accent: '#4f46e5' },
]);

// 成功与失败使用同一最大值，两列可以横向比较；全零时不产生无效宽度。
const peak = computed(() => Math.max(1, ...(risk.value?.byDay.flatMap(row => [row.success, row.failed]) ?? [])));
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
  height: 100%; overflow-wrap: anywhere;
}
.period { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; margin-bottom: 14px; }
h3 { font-size: 17px; margin: 0; }
.risk-error { margin-bottom: 16px; }
.panels { display: grid; grid-template-columns: minmax(0, 1.65fr) minmax(300px, 1fr); align-items: start; gap: 16px; }
.aside { display: grid; gap: 16px; min-width: 0; overflow-wrap: anywhere; }
.trend :deep(.ant-table-content) { max-height: 428px; overflow: auto; }
.trend :deep(th) { position: sticky; top: 0; z-index: 1; }
.measure { display: flex; align-items: center; gap: 10px; font-variant-numeric: tabular-nums; }
.measure span { min-width: 3ch; }
.track { flex: 1; min-width: 25px; height: 6px; border-radius: 6px; background: #edf1f8; }
.track div { height: 100%; background: #15ac84; border-radius: inherit; }
.failed .track div { background: #ef982e; }
@media (max-width: 1070px) { .panels { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 768px) {
  .stat-card { padding: 12px; gap: 8px; align-items: flex-start; flex-direction: column; }
  .stat-card .stat-value { font-size: 17px; }
  .stat-card .stat-icon { height: 32px; width: 32px; font-size: 16px; }
  .admin-overview :deep(.ant-card-body) { padding: 16px; }
}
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
.risk-tag { margin: 0 8px 8px 0; }
</style>
