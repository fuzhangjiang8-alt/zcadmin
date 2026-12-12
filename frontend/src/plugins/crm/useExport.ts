// =============================================================================
// 业务导出 composable
//
// 创建异步导出任务 → 轮询状态（退避）→ 成功后打开下载链接。
// 与审计导出同一套后端任务机制，只是 kind 不同（由插件注册）。
// 组件卸载后停止轮询（取消标志），在途单次请求返回后不再继续下一轮。
// =============================================================================

import { onUnmounted, ref } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { PageResult } from '../../types/page';

interface ExportTask {
  id: string;
  status: string;
  error: string | null;
}

export function useExport(kind: string) {
  const { t } = useI18n();
  const exporting = ref(false);
  let cancelled = false;
  onUnmounted(() => {
    cancelled = true;
  });

  async function exportNow(): Promise<void> {
    exporting.value = true;
    try {
      const task = await http.post<ExportTask>('/api/system/export-tasks', { kind });
      for (let i = 0; i < 60 && !cancelled; i += 1) {
        // 退避轮询：500ms 起步逐步放缓至 3s 上限。
        await new Promise((resolve) => setTimeout(resolve, Math.min(500 + i * 100, 3000)));
        if (cancelled) return;
        const page = await http.get<PageResult<ExportTask>>(
          '/api/system/export-tasks?page=1&size=10',
        );
        const current = page.data.find((taskItem) => taskItem.id === task.id);
        if (current?.status === 'success') {
          window.open(`/api/system/export-tasks/${task.id}/download`, '_blank');
          message.success(t('crm.exportDone'));
          return;
        }
        if (current?.status === 'failed') {
          message.error(current.error ?? t('crm.exportFailed'));
          return;
        }
      }
      if (!cancelled) message.warning(t('crm.exportPending'));
    } catch (error) {
      message.error(error instanceof ApiError ? error.message : t('crm.exportFailed'));
    } finally {
      exporting.value = false;
    }
  }

  return { exporting, exportNow };
}
