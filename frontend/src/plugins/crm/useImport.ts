// =============================================================================
// 业务导入 composable
//
// 上传 xlsx 到 /api/system/imports/{kind}，同步拿到结果。
// 与导出一样，kind 由插件注册，前端只是调用方。
// =============================================================================

import { ref } from 'vue';
import { Modal, message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';

interface ImportResult {
  success: number;
  failed: number;
  errors: string[];
}

export function useImport(kind: string) {
  const { t } = useI18n();
  const importing = ref(false);

  async function importFile(file: File): Promise<boolean> {
    importing.value = true;
    try {
      const form = new FormData();
      form.append('file', file);
      const result = await http.upload<ImportResult>(`/api/system/imports/${kind}`, form);
      message.success(t('crm.importDone', { success: result.success, failed: result.failed }));
      if (result.errors.length > 0) {
        Modal.warning({
          title: t('crm.importPartialTitle'),
          content: result.errors.join('\n'),
          width: 640,
        });
      }
      return true;
    } catch (error) {
      message.error(error instanceof ApiError ? error.message : t('crm.importFailed'));
      return false;
    } finally {
      importing.value = false;
    }
  }

  return { importing, importFile };
}
