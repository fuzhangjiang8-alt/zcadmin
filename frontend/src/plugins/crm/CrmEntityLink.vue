<template>
  <router-link v-if="id" class="entity-link" :to="{ name: ROUTES[kind], params: { id } }" @click.stop>
    {{ label }}
  </router-link>
  <span v-else class="muted">-</span>
</template>

<script setup lang="ts">
// =============================================================================
// CRM 关联实体链接：按 ID 精确取名并跳转详情
//
// 为什么要它：原先各列表一次拉 `customers?size=200` 在前端查名字，超过 200 个客户时
// 只能显示 ID 前 8 位，而且点不进去。这里改为按 ID 调既有详情接口，
// vue-query 以 ['crm-entity', kind, id] 去重缓存（同一页 20 行同一客户只请求一次）。
// 边界：只读；详情接口已按数据权限过滤，无权查看时回退为 ID 前缀（仍可点击，详情页返回 404）。
// =============================================================================

import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';

type Kind = 'customer' | 'contract' | 'opportunity';

interface EntityName {
  id: string;
  name: string;
  contractNo?: string;
}

const props = defineProps<{ kind: Kind; id?: string | null }>();

const ROUTES: Record<Kind, string> = {
  customer: 'crm-customer-detail',
  contract: 'crm-contract-detail',
  opportunity: 'crm-opportunity-detail',
};
const ENDPOINTS: Record<Kind, string> = {
  customer: 'customers',
  contract: 'contracts',
  opportunity: 'opportunities',
};

const query = useQuery({
  queryKey: computed(() => ['crm-entity', props.kind, props.id] as const),
  enabled: computed(() => !!props.id),
  queryFn: ({ signal }) => http.get<EntityName>(`/api/crm/${ENDPOINTS[props.kind]}/${props.id}`, signal),
  staleTime: 5 * 60_000,
  retry: false,
});

const label = computed(() => {
  const row = query.data.value;
  if (!row) return props.id ? props.id.slice(0, 8) : '-';
  return row.contractNo ? `${row.contractNo} · ${row.name}` : row.name;
});
</script>

<style scoped>
.muted { color: var(--ad-color-text-tertiary); }
</style>
