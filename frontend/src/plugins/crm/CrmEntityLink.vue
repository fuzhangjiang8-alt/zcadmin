<template>
  <!-- 名称来自同一页的服务端投影；缺少目标可见性时不提供无效的跳转。 -->
  <router-link v-if="id && label" :to="{ name: routes[kind], params: { id } }" @click.stop>{{ label }}</router-link>
  <span v-else class="muted">—</span>
</template>

<script setup lang="ts">
// 关联展示为纯组件，不对每一行发送详情请求。
defineProps<{ kind: 'customer' | 'contract'; id?: string | null; label?: string | null }>();
const routes = { customer: 'crm-customer-detail', contract: 'crm-contract-detail' };
</script>
