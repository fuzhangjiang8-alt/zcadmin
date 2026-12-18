<template>
  <a-card :bordered="false" class="widget" :title="t('workbench.todoTitle', { n: total })">
    <template #extra>
      <router-link :to="{ name: 'workflow-requests', query: { view: 'todo' } }">{{ t('workbench.openWorkflow') }}</router-link>
    </template>

    <a-alert v-if="todoQuery.isError.value" type="warning" :message="t(todoQuery.data.value ? 'common.staleData' : 'common.loadError')">
      <template #action><a-button @click="todoQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="todoQuery.isLoading.value" active :paragraph="{ rows: 3 }" />
    <a-empty v-else-if="todoQuery.isSuccess.value && rows.length === 0" :image="simpleImage" :description="t('workbench.todoEmpty')" />
    <ul v-else class="todo-list">
      <li v-for="row in rows" :key="row.id" >
        <div class="main">
          <a v-if="hasPerm(PERMS.REQUEST_GET)" class="title" @click="detail = row">{{ row.title }}</a>
          <div v-else class="title">{{ row.title }}</div>
          <div class="meta">
            {{ row.createdByName ?? '-' }} · {{ formatDateTime(row.createdAt) }}
            <span v-if="row.amountCents > 0"> · ¥{{ (row.amountCents / 100).toFixed(2) }}</span>
          </div>
        </div>
        <a-space v-if="!todoQuery.isError.value" :size="4">
          <a-button v-if="row.availableActions?.includes('approve')" size="small" type="primary" ghost @click="decision?.open(row, 'approve')">{{ t('workflow.approveBtn') }}</a-button>
          <a-button v-if="row.availableActions?.includes('reject')" size="small" danger @click="decision?.open(row, 'reject')">{{ t('workflow.rejectBtn') }}</a-button>
        </a-space>
      </li>
    </ul>
    <WorkflowDecision ref="decision" />
    <WorkflowFlowDetailModal :request="detail" @close="detail = null" />
  </a-card>
</template>

<script setup lang="ts">
// =============================================================================
// 审批工作台卡片：我的待审批（view=todo），行内快速通过/驳回
//
// 职责：展示前 5 条待办；通过/驳回前弹窗填写意见（驳回必填），带 expectedVersion 防并发。
// 边界：读取待办与流程详情，决议交给共用弹窗；
//       多级审批的下一步流转、加签、转交仍在审批中心完成。
// 关键约束：不自动重试决议（非幂等写请求）；409 时提示刷新并重新拉取列表。
// =============================================================================

import { computed, ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { Empty } from 'ant-design-vue';
import { http } from '../../api/client';
import WorkflowDecision from './WorkflowDecision.vue';
import WorkflowFlowDetailModal from './WorkflowFlowDetailModal.vue';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import type { components } from '../../types/api';
import type { PageResult } from '../../types/page';
import { formatDateTime } from '../../utils/datetime';

type WorkflowRequestVo = components['schemas']['WorkflowRequestVo'];

const { t } = useI18n();
const simpleImage = Empty.PRESENTED_IMAGE_SIMPLE;
const decision = ref<InstanceType<typeof WorkflowDecision>>();
const detail = ref<WorkflowRequestVo | null>(null);
const todoQuery = useQuery({
  queryKey: ['workbench-workflow-todo'],
  queryFn: ({ signal }) =>
    http.get<PageResult<WorkflowRequestVo>>('/api/workflow/requests?view=todo&page=1&size=5', signal),
});
const rows = computed(() => todoQuery.data.value?.data ?? []);
const total = computed(() => todoQuery.data.value?.page.total ?? '—');

</script>

<style scoped>
.widget { height: 100%; }
.todo-list { margin: 0; padding: 0; list-style: none; }
.todo-list li { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-bottom: 1px solid var(--ad-border); }
.todo-list li:last-child { border-bottom: none; }
.todo-list li.busy { opacity: 0.6; }
.main { flex: 1; min-width: 0; }
.title { font-weight: 600; color: var(--ad-color-text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.meta { margin-top: 2px; font-size: 12px; color: var(--ad-color-text-secondary); }
</style>
