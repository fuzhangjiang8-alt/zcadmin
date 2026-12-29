<template>
  <a-button v-perm="PERMS.USER_ADD" @click="dryRun = true; chooseImport = true">{{ t('users.importBtn') }}</a-button>
  <a-modal v-model:open="chooseImport" :title="t('systemUi.importTitle')" :footer="null" :mask-closable="false" :closable="!importing" :keyboard="!importing">
    <p>{{ t('systemUi.importHelp') }}</p>
    <a-space direction="vertical" :size="14" style="width: 100%">
      <a-button @click="downloadTemplate">{{ t('users.template') }}</a-button>
      <a-checkbox v-model:checked="dryRun" :disabled="importing">{{ t('users.dryRun') }}</a-checkbox>
      <a-alert show-icon :type="dryRun ? 'info' : 'warning'" :message="t(dryRun ? 'systemUi.validateHint' : 'systemUi.writeHint')" />
      <a-upload :custom-request="onImport" :disabled="importing" :show-upload-list="false" accept=".xlsx">
        <a-button type="primary" :loading="importing">{{ t(dryRun ? 'systemUi.validate' : 'systemUi.upload') }}</a-button>
      </a-upload>
    </a-space>
  </a-modal>
  <a-tooltip :title="hasStatus ? t('systemUi.exportScope') : undefined">
    <a-button v-perm="PERMS.EXPORT_LIST" :loading="exporting" @click="confirmExport">{{ t('users.export') }}</a-button>
  </a-tooltip>
  <a-dropdown :trigger="['click']" placement="bottomRight">
    <a-button v-perm="PERMS.CONFIG_EDIT">
      {{ t('users.policyMenu') }}<DownOutlined class="btn-caret" />
    </a-button>
    <template #overlay>
      <a-menu @click="onPolicyMenu">
        <a-menu-item key="password">{{ t('users.passwordPolicyBtn') }}</a-menu-item>
        <a-menu-item key="login">{{ t('users.loginPolicyBtn') }}</a-menu-item>
      </a-menu>
    </template>
  </a-dropdown>

  <PasswordPolicyModal v-model:open="policyOpen" />
  <LoginPolicyModal v-model:open="loginPolicyOpen" />
  <ImportResultModal v-model:open="importOpen" :result="importResult" :dry-run="dryRun" />
</template>

<script setup lang="ts">
// =============================================================================
// 用户页工具栏：导入 / 导出 / 安全策略入口
//
// 职责：导入导出的编排（异步导出轮询、multipart 导入）与两个策略弹窗的开关。
// 边界：不持有列表数据与分页；导入成功后只 emit `changed`，由页面刷新列表。
//
// 为什么单独拆出来：这部分逻辑 + 模板约 80 行，留在 views/UsersView.vue 会顶破
//   300 行上限（crates/xtask arch-check 会拦），且与「列表展示」是两件事。
// =============================================================================

import { ref } from 'vue';
import { useExportTask } from '../../api/useExportTask';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { DownOutlined } from '@ant-design/icons-vue';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import ImportResultModal from './ImportResultModal.vue';
import LoginPolicyModal from './LoginPolicyModal.vue';
import PasswordPolicyModal from './PasswordPolicyModal.vue';
import type { ImportResult } from './types';

const props = defineProps<{
  /** 当前列表的关键字过滤，导出任务按它过滤，避免导出与屏幕上的列表不一致。 */
  keyword: string;
  hasStatus: boolean;
}>();

const emit = defineEmits<{ (event: 'changed'): void }>();

interface UploadRequestOption {
  file: File;
  onSuccess?: (body: unknown) => void;
  onError?: (err: Error) => void;
}

const { t } = useI18n();

const chooseImport = ref(false);
const dryRun = ref(true);
const { exporting, exportNow: onExport } = useExportTask('system.users', 'users', () => props.keyword);
const importing = ref(false);
const importOpen = ref(false);
const importResult = ref<ImportResult | null>(null);
const policyOpen = ref(false);
const loginPolicyOpen = ref(false);

function downloadTemplate(): void {
  window.open('/api/system/users/import-template', '_blank');
}

function onPolicyMenu({ key }: { key: string }): void {
  if (key === 'password') policyOpen.value = true;
  if (key === 'login') loginPolicyOpen.value = true;
}

/** 状态不参与导出，触屏用户也须能在创建任务前确认影响范围。 */
function confirmExport() {
  if (exporting.value) return;
  if (!props.hasStatus) return void onExport();
  Modal.confirm({ title: t('systemUi.exportScope'), okText: t('users.export'), cancelText: t('common.cancel'),
    onOk: () => { void onExport(); } });
}

/** 导入用户：multipart 上传，返回逐行结果。 */
async function onImport(options: UploadRequestOption): Promise<void> {
  if (importing.value) return;
  const body = new FormData();
  body.append('file', options.file);

  importing.value = true;
  try {
    const result = await http.upload<ImportResult>(
      `/api/system/users/import?dryRun=${dryRun.value ? 'true' : 'false'}`,
      body,
    );
    chooseImport.value = false;
    if (dryRun.value) message.success(t('systemUi.savedCheck'));
    importResult.value = result;
    importOpen.value = true;
    options.onSuccess?.(result);
    if (!dryRun.value) emit('changed');
  } catch (error) {
    const err = error instanceof ApiError ? error : new ApiError('import.failed', t('users.importFailed'), 0);
    message.error(err.message);
    options.onError?.(err as unknown as Error);
  } finally {
    importing.value = false;
  }
}
</script>
