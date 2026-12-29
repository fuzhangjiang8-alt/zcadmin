// CRM 复用系统导出轮询，导出种类仍由插件指定。
import { useExportTask } from '../../api/useExportTask';

/** 创建并跟踪指定 CRM 类型的本人导出任务。 */
export function useExport(kind: string) {
  return useExportTask(kind, 'crm');
}
