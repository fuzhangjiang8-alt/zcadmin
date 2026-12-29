// 业务导出共用轮询。只提交一次写请求，离开页面后取消本地等待，服务端任务仍可在任务中心管理。
import { onUnmounted, ref } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from './client';
import type { components } from '../types/api';

type Task = components['schemas']['ExportTaskVo'];
const base = '/api/system/export-tasks';

/** 按任务编号轮询并下载本人产物。失败显示业务文案，超时可在任务中心继续查看。 */
export function useExportTask(kind: string, area: 'crm' | 'users', keyword?: () => string) {
  const { t } = useI18n();
  const exporting = ref(false);
  const controller = new AbortController();
  const { signal } = controller;
  onUnmounted(() => controller.abort());

  /** 在组件卸载后禁止打开下载或刷新提示。 */
  async function exportNow() {
    if (exporting.value || signal.aborted) return;
    exporting.value = true;
    try {
      const body = keyword ? { kind, keyword: keyword().trim() || null } : { kind };
      const { id } = await http.post<Task>(base, body, signal);
      for (let i = 0; i < 60; i++) {
        if (signal.aborted) return;
        await new Promise(resolve => setTimeout(resolve, Math.min(500 + i * 100, 3000)));
        if (signal.aborted) return;
        const task = await http.get<Task>(base + '/' + id, signal);
        if (signal.aborted) return;
        if (task.status === 'success') {
          await downloadWorkbook(base + '/' + id + '/download', task.fileName || 'export.xlsx', signal);
          if (signal.aborted) return;
          if (task.truncated) message.warning(t('exports.truncated'));
          else message.success(t(area + '.exportDone'));
          return;
        }
        if (task.status === 'failed') {
          message.error(task.error || t(area + '.exportFailed'));
          return;
        }
      }
      message.warning(t(area + '.exportPending'));
    } catch (error) {
      if (!signal.aborted) message.error(error instanceof ApiError ? error.message : t(area + '.exportFailed'));
    } finally { exporting.value = false; }
  }
  return { exporting, exportNow };
}

/** 下载接口也要通过当前身份校验。仅在请求成功后触发保存，离开页面时停止等待。 */
export async function downloadWorkbook(path: string, name: string, signal: AbortSignal) {
  const blob = await http.getBlob(path, signal);
  if (signal.aborted) return;
  const link = document.createElement('a');
  link.href = URL.createObjectURL(blob);
  link.download = name;
  try { link.click(); } finally { URL.revokeObjectURL(link.href); }
}
