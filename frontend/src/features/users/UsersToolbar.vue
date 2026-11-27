<template>
  <a-checkbox v-model:checked="dryRun">{{ t('users.dryRun') }}</a-checkbox>
  <a-button @click="downloadTemplate">{{ t('users.template') }}</a-button>
  <a-upload :custom-request="onImport" :show-upload-list="false" accept=".xlsx">
    <a-button v-perm="PERMS.USER_ADD" :loading="importing">{{ t('users.importBtn') }}</a-button>
  </a-upload>
  <a-button v-perm="PERMS.EXPORT_LIST" :loading="exporting" @click="onExport">{{ t('users.export') }}</a-button>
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
  <ImportResultModal v-model:open="importOpen" :result="importResult" />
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
import { message } from 'ant-design-vue';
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
}>();

const emit = defineEmits<{ (event: 'changed'): void }>();

interface ExportTaskVo {
  id: string;
  status: string;
  error: string | null;
}

interface UploadRequestOption {
  file: File;
  onSuccess?: (body: unknown) => void;
  onError?: (err: Error) => void;
}

const { t } = useI18n();

const dryRun = ref(false);
const exporting = ref(false);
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

/** 异步导出用户列表：创建任务 → 轮询 → 下载。 */
async function onExport(): Promise<void> {
  exporting.value = true;
  try {
    const task = await http.post<ExportTaskVo>('/api/system/export-tasks', {
      kind: 'system.users',
      keyword: props.keyword.trim() || null,
    });
    for (let i = 0; i < 60; i += 1) {
      await new Promise((resolve) => setTimeout(resolve, 500));
      const pageData = await http.get<{ data: ExportTaskVo[] }>(
        '/api/system/export-tasks?page=1&size=10',
      );
      const current = pageData.data.find((t) => t.id === task.id);
      if (current?.status === 'success') {
        window.open(`/api/system/export-tasks/${task.id}/download`, '_blank');
        message.success(t('users.exportDone'));
        return;
      }
      if (current?.status === 'failed') {
        throw new ApiError('export.failed', current.error ?? t('users.exportFailed'), 500);
      }
    }
    message.warning(t('users.exportPending'));
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('users.exportFailed'));
  } finally {
    exporting.value = false;
  }
}

/** 导入用户：multipart 上传，返回逐行结果。 */
async function onImport(options: UploadRequestOption): Promise<void> {
  const body = new FormData();
  body.append('file', options.file);

  importing.value = true;
  try {
    const response = await fetch(`/api/system/users/import?dryRun=${dryRun.value ? 'true' : 'false'}`, {
      method: 'POST',
      body,
      credentials: 'include',
    });
    const payload = await response.json().catch(() => ({}));
    if (!response.ok) {
      throw new ApiError(payload.code ?? 'import.failed', payload.detail ?? t('users.importFailed'), response.status);
    }
    importResult.value = payload.data as ImportResult;
    importOpen.value = true;
    options.onSuccess?.(payload);
    emit('changed');
  } catch (error) {
    const err = error instanceof ApiError ? error : new ApiError('import.failed', t('users.importFailed'), 0);
    message.error(err.message);
    options.onError?.(err as unknown as Error);
  } finally {
    importing.value = false;
  }
}
</script>
