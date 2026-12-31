// =============================================================================
// 参数配置类型与公共辅助（页面与编辑弹窗共用）
// =============================================================================
import type { useI18n } from 'vue-i18n';

/** 参数配置行（与 /api/system/configs 返回一致）。 */
export interface ConfigVo {
  id: string;
  key: string;
  value: string;
  name: string;
  remark: string | null;
  isPublic: boolean;
  module: string;
  valueType: string;
  isSystem: boolean;
  sort: number;
  updatedAt: string | null;
}

/** 模块分组与计数（/api/system/configs/modules）。 */
export interface ConfigModuleVo {
  code: string;
  name: string;
  count: number;
}

/** 值类型可选值（与后端 ConfigValueType 一致）。 */
export const VALUE_TYPES = ['string', 'number', 'boolean', 'json'] as const;

/** 模块名称：优先取 i18n 词条，未收录的模块回退后端返回的名称。 */
export function moduleLabel(
  t: ReturnType<typeof useI18n>['t'],
  code: string,
  fallback?: string,
): string {
  const key = `configs.modules.${code}`;
  const translated = t(key);
  return translated === key ? (fallback ?? code) : translated;
}

/** 保存前按值类型校验，与后端 config_catalog::validate_value 保持一致。 */
export function valueError(
  t: ReturnType<typeof useI18n>['t'],
  valueType: string,
  value: string,
): string | null {
  if (valueType === 'number' && !/^-?\d+$/.test(value.trim())) return t('configs.numberRule');
  if (valueType === 'boolean' && value !== 'true' && value !== 'false') return t('configs.booleanRule');
  if (valueType === 'json') {
    try {
      JSON.parse(value);
    } catch {
      return t('configs.jsonRule');
    }
  }
  return null;
}
