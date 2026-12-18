// 客户档案与关联区块独立加载。没有客户详情或列表权限时不请求关联记录。
import { computed, type Ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import type { components } from '../../types/api';

type Schema = components['schemas'];

/** 按客户 ID 读档案，子查询使用同一前缀以参与客户详情写后刷新。 */
export function useCustomerOverview(id: Ref<string>) {
  const query = useQuery({
    queryKey: computed(() => ['crm-customer-detail', id.value] as const),
    queryFn: ({ signal, queryKey }) => http.get<Schema['CustomerVo']>('/api/crm/customers/' + queryKey[1], signal),
  });
  const customer = computed(() => query.data.value ?? null);
  // 失败区块只展示自身的重试入口，不影响已加载的其他关联记录。
  function relation<T>(name: string, perm: string) {
    const result = useQuery({
      queryKey: computed(() => ['crm-customer-detail', id.value, name] as const),
      enabled: computed(() => !!customer.value && hasPerm(perm)),
      queryFn: ({ signal, queryKey }) => http.get<T[]>('/api/crm/customers/' + queryKey[1] + '/' + name, signal),
    });
    return { name, result, rows: computed(() => result.data.value ?? []) };
  }
  const contact = relation<Schema['ContactVo']>('contacts', PERMS.CONTACT_LIST);
  const opportunity = relation<Schema['OpportunityVo']>('opportunities', PERMS.OPPORTUNITY_LIST);
  const contract = relation<Schema['ContractVo']>('contracts', PERMS.CONTRACT_LIST);
  const sections = [contact, opportunity, contract];
  const failed = computed(() => sections.filter(section => section.result.isError.value));
  const loading = computed(() => query.isLoading.value || sections.some(section => section.result.isLoading.value));
  return { query, customer, failed, loading, contacts: contact.rows, opportunities: opportunity.rows, contracts: contract.rows,
    canContacts: computed(() => !!contact.result.data.value && hasPerm(PERMS.CONTACT_LIST)),
    canContracts: computed(() => !!contract.result.data.value && hasPerm(PERMS.CONTRACT_LIST)),
    canOpportunities: computed(() => !!opportunity.result.data.value && hasPerm(PERMS.OPPORTUNITY_LIST)) };
}
