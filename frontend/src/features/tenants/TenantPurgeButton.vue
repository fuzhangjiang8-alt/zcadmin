<!-- 租户物理清理入口。先预览目标和数据数量，再确认执行。 -->
<template>
  <a-button v-perm="PERMS.TENANT_DELETE" danger :loading="loading" @click="preview">
    {{ t('tenants.purge') }}
  </a-button>
  <a-modal v-model:open="open" :title="t('tenants.purge')" :confirm-loading="loading"
    :ok-button-props="{ danger: true }" @ok="purge">
    <p>{{ t('tenants.purgeConfirm') }}</p>
    <ul>
      <li v-for="tenant in details" :key="tenant.code">
        {{ t('tenants.purgeSummary', { code: tenant.code, users: tenant.users, files: tenant.files }) }}
        <ul v-if="tenant.tableRows">
          <template v-for="(count, table) in tenant.tableRows" :key="table">
            <li v-if="count > 0">{{ table }} · {{ count }}</li>
          </template>
        </ul>
      </li>
    </ul>
  </a-modal>
</template>

<script setup lang="ts">
import { ref } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import type { components } from '../../types/api';

const emit = defineEmits<{ purged: [] }>();
const { t } = useI18n();
const open = ref(false);
const loading = ref(false);
const details = ref<components['schemas']['TenantPurgeDetail'][]>([]);
const endpoint = '/api/system/tenants/purge?retentionDays=30';

/** 读取服务端清理预览，空结果时不展示确认操作。 */
async function preview(): Promise<void> {
  loading.value = true;
  try {
    const result = await http.post<components['schemas']['TenantPurgeResult']>(`${endpoint}&dryRun=true`);
    details.value = result.details;
    open.value = details.value.length > 0;
    if (!open.value) message.info(t('tenants.purgeEmpty'));
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('tenants.purgeFailed'));
  } finally {
    loading.value = false;
  }
}

/** 提交清理请求，服务端在每个租户事务中重新校验资格。 */
async function purge(): Promise<void> {
  if (loading.value || details.value.length === 0) return;
  loading.value = true;
  try {
    const tenantIds = details.value.map((tenant) => tenant.tenantId).join(',');
    const result = await http.post<components['schemas']['TenantPurgeResult']>(`${endpoint}&tenantIds=${encodeURIComponent(tenantIds)}`);
    message.success(t('tenants.purged', { n: result.purged }));
    open.value = false;
    emit('purged');
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('tenants.purgeFailed'));
  } finally {
    loading.value = false;
  }
}
</script>
