<template>
  <a-dropdown :trigger="['click']" placement="bottomRight">
    <a-button v-perm="PERMS.TENANT_LIST">
      {{ t('tenants.billingMenu') }}<DownOutlined class="btn-caret" />
    </a-button>
    <template #overlay>
      <a-menu @click="onSelect">
        <a-menu-item key="bills">{{ t('tenants.bills') }}</a-menu-item>
        <a-menu-item key="recon">{{ t('tenants.recon') }}</a-menu-item>
        <a-menu-item key="exportCsv">{{ t('tenants.exportBills') }}</a-menu-item>
        <a-menu-item key="exportXlsx">{{ t('tenants.exportExcel') }}</a-menu-item>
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

import { useI18n } from 'vue-i18n';
import { DownOutlined } from '@ant-design/icons-vue';
import { PERMS } from '../../permissions';

const emit = defineEmits<{ (event: 'bills'): void; (event: 'recon'): void }>();
const { t } = useI18n();

function onSelect({ key }: { key: string }): void {
  if (key === 'bills') emit('bills');
  else if (key === 'recon') emit('recon');
  else if (key === 'exportCsv') window.open('/api/system/tenants/bills/export', '_blank');
  else if (key === 'exportXlsx') window.open('/api/system/tenants/bills/export.xlsx', '_blank');
}
</script>
