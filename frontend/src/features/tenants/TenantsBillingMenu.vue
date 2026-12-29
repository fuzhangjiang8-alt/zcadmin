<!-- 账单导出复用列表月份；CSV 为用量预估，Excel 为正式对账。 -->
<template>
  <a-dropdown :trigger="['click']" placement="bottomRight">
    <a-button :loading="busy" v-perm="PERMS.TENANT_LIST">
      {{ t('tenants.billingMenu') }} {{ month }}<DownOutlined class="btn-caret" />
    </a-button>
    <template #overlay>
      <a-menu @click="onSelect">
        <a-menu-item key="bills">{{ t('tenants.bills') }}</a-menu-item>
        <a-menu-item key="recon">{{ t('tenants.recon') }}</a-menu-item>
        <a-menu-item key="exportCsv">{{ t('tenants.exportBills') }}</a-menu-item>
        <a-menu-item key="exportXlsx">{{ t('tenants.exportExcel') }}</a-menu-item>
        <a-menu-item key="hint" disabled>{{ t('tenants.estimateMonth') }}</a-menu-item>
      </a-menu>
    </template>
  </a-dropdown>
</template>

<script setup lang="ts">
// =============================================================================
// 租户页「计费」下拉
//
// 职责：把账单 / 对账 / 两种导出收进一个下拉，避免工具栏铺 4 个同等重量的按钮。
// 边界：仅负责入口与直接下载；账单、对账面板仍由租户页自己持有并打开。
// =============================================================================

import { ref, onBeforeUnmount } from 'vue';
import { message } from 'ant-design-vue';
import { http, ApiError } from '../../api/client';
import { useI18n } from 'vue-i18n';
import { DownOutlined } from '@ant-design/icons-vue';
import { PERMS } from '../../permissions';

const emit = defineEmits<{ (event: 'bills'): void; (event: 'recon'): void }>();
const { t } = useI18n();

const props = defineProps<{ month: string }>();
const busy = ref(false);
const controller = new AbortController();
onBeforeUnmount(() => controller.abort());

/** 下载成功才保存文件，超限或连接失败保留原页面并提示原因。 */
async function onSelect({ key }: { key: string }) {
  if (key === 'bills') return emit('bills');
  if (key === 'recon') return emit('recon');
  if (busy.value || !['exportCsv', 'exportXlsx'].includes(key)) return;
  const csv = key === 'exportCsv';
  const month = props.month;
  const suffix = month ? `?month=${encodeURIComponent(month)}` : '';
  busy.value = true;
  try {
    const file = await http.getBlob(`/api/system/tenants/bills/export${csv ? '' : '.xlsx'}${suffix}`, controller.signal);
    if (controller.signal.aborted) return;
    const link = document.createElement('a');
    link.href = URL.createObjectURL(file);
    link.download = `${csv ? 'estimate' : 'reconciliation'}${month ? '-' + month : ''}.${csv ? 'csv' : 'xlsx'}`;
    link.click();
    URL.revokeObjectURL(link.href);
  } catch (error) {
    if (!controller.signal.aborted) message.error(error instanceof ApiError ? error.message : t('tenants.exportFailed'));
  } finally { busy.value = false; }
}
</script>
