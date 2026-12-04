// =============================================================================
// CRM 客户的可配属性：分级 / 来源 / 所属行业
//
// 三个字段都属于「业务可配分类」，取值与文案来自系统字典（系统管理 → 字典管理）。
// 只声明「用哪个字典、缺省文案是什么」，兜底与选项构造统一在 useDictWithFallback，
// 不要在页面里各写一份硬编码（这是之前三处重复、且详情页显示裸 value 的根因）。
//
// 用法：
//   const { levelOptions, levelText, sourceText, industryText } = useCustomerDicts();
// =============================================================================

import { useI18n } from 'vue-i18n';
import { useDictWithFallback } from '../../composables/useDict';

export function useCustomerDicts() {
  const { t } = useI18n();

  const level = useDictWithFallback('customer_level', () => ({
    normal: t('crm.levelNormal'),
    important: t('crm.levelImportant'),
    strategic: t('crm.levelStrategic'),
  }));

  // 来源与行业没有内置文案兜底：字典缺失时原样显示 value，好过显示错的固定文案
  const source = useDictWithFallback('customer_source', () => ({}));
  const industry = useDictWithFallback('industry', () => ({}));

  return {
    /** 分级下拉选项（字典优先，空则内置三项）。 */
    levelOptions: level.options,
    /** 分级文案。 */
    levelText: level.text,
    /** 来源文案。 */
    sourceText: source.text,
    sourceOptions: source.options,
    /** 所属行业文案。 */
    industryText: industry.text,
    industryOptions: industry.options,
  };
}
