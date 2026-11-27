// =============================================================================
// CRM 回款方式：字典驱动的选项与文案
//
// 只声明「用哪个字典、缺省文案是什么」，兜底与选项构造统一在 useDictWithFallback。
// `other` 是早期前端硬编码过的取值，存量数据里可能有，兜底必须保留。
// =============================================================================

import { useI18n } from 'vue-i18n';
import { useDictWithFallback } from '../../composables/useDict';

export function usePaymentMethod() {
  const { t } = useI18n();
  const { options, text } = useDictWithFallback('payment_method', () => ({
    transfer: t('crm.methodTransfer'),
    acceptance: t('crm.methodAcceptance'),
    cash: t('crm.methodCash'),
    other: t('crm.methodOther'),
  }));

  return { options, methodText: text };
}
