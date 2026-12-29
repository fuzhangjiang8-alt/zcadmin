<!-- 单条业务记录关联的审计轨迹。仅展示操作元数据，不渲染业务正文。 -->
<template>
  <a-drawer open :title="t('origin.trail')" width="min(480px, 100vw)" @close="emit('close')">
    <strong>{{ resourceLabel(resourceType) }}</strong>
    <p><a-typography-text copyable>{{ resourceId }}</a-typography-text></p>
    <a-alert type="info" show-icon :message="t('origin.hint')" />
    <a-button class="refresh" :loading="isFetching" @click="refetch()">{{ t('common.refresh') }}</a-button>
    <a-alert v-if="isError || mismatch" type="error" :message="t('origin.failed')" />
    <a-spin v-else-if="isLoading" />
    <a-empty v-else-if="!data?.data.length" :description="t('origin.empty')" />
    <template v-else>
      <a-timeline>
        <a-timeline-item v-for="row in data.data" :key="row.id" :color="row.result === 'success' ? 'green' : 'red'">
          <strong>{{ label(row.action) }}</strong> · {{ formatDateTime(row.createdAt) }} UTC
          <div>{{ t('origin.request') }}　<a-tag color="blue">{{ t('origin.' + operationSource(row.detail)) }}</a-tag></div>
          <div>{{ t('origin.title') }}　<SessionOrigin :ua="row.userAgent" :detail="row.detail" /></div>
          <div>{{ t('origin.actor') }}　{{ row.userId ?? '—' }}</div>
        </a-timeline-item>
      </a-timeline>
      <a-pagination v-if="data.page.total > size" v-model:current="page" :page-size="size" :total="data.page.total" simple />
    </template>
  </a-drawer>
</template>
<script setup lang="ts">
import { TimelineItem as ATimelineItem, Timeline as ATimeline } from 'ant-design-vue';
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../api/client';
import type { AuditLogVo } from '../types/audit';
import type { PageResult } from '../types/page';
import { useAuditActionLabel } from '../composables/useAuditActionLabel';
import { formatDateTime } from '../utils/datetime';
import { operationSource } from '../utils/user-agent';
import SessionOrigin from './SessionOrigin.vue';

const props = defineProps<{ resourceType: string; resourceId: string }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();
const { label, resourceLabel } = useAuditActionLabel();
const page = ref(1);
const size = 20;
const { data, isLoading, isFetching, isError, refetch } = useQuery({
  queryKey: computed(() => ['audit-logs', 'trail', props.resourceType, props.resourceId, page.value] as const),
  staleTime: 0,
  gcTime: 0,
  queryFn: ({ queryKey: [, , resourceType, resourceId, current], signal }) => {
    const params = new URLSearchParams({ resourceType, resourceId, page: String(current), size: String(size) });
    return http.get<PageResult<AuditLogVo>>('/api/system/audit-logs?' + params, signal);
  },
});
// 旧版后端可能忽略资源 ID 条件。任何行不匹配时都不能归因给当前资源。
const mismatch = computed(() => data.value?.data.some(row =>
  row.resourceType !== props.resourceType || row.resourceId !== props.resourceId));
</script>
<style scoped>
.refresh { margin: 16px 0 24px; }
.ant-timeline div { overflow-wrap: anywhere; line-height: 1.9; }
</style>
