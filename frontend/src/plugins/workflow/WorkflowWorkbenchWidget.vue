<template>
  <a-card :bordered="false" class="widget" :title="t('workbench.todoTitle', { n: total })">
    <template #extra>
      <router-link :to="{ name: 'workflow-requests' }">{{ t('workbench.openWorkflow') }}</router-link>
    </template>

    <a-skeleton v-if="todoQuery.isLoading.value" active :paragraph="{ rows: 3 }" />
    <a-empty v-else-if="rows.length === 0" :image="simpleImage" :description="t('workbench.todoEmpty')" />
    <ul v-else class="todo-list">
      <li v-for="row in rows" :key="row.id" :class="{ busy: busyId === row.id }">
        <div class="main">
          <div class="title">{{ row.title }}</div>
          <div class="meta">
            {{ row.createdByName ?? '-' }} · {{ formatDateTime(row.createdAt) }}
            <span v-if="row.amountCents > 0"> · ¥{{ (row.amountCents / 100).toFixed(2) }}</span>
          </div>
        </div>
        <a-space v-if="canApprove" :size="4">
          <a-button size="small" type="primary" ghost :loading="busyId === row.id && busyAction === 'approve'"
            :disabled="busyId !== null" @click="decide(row, 'approve')">
            {{ t('workflow.approveBtn') }}
          </a-button>
          <a-button size="small" danger :loading="busyId === row.id && busyAction === 'reject'"
            :disabled="busyId !== null" @click="decide(row, 'reject')">
            {{ t('workflow.rejectBtn') }}
          </a-button>
        </a-space>
      </li>
    </ul>
  </a-card>
</template>

<script setup lang="ts">
// =============================================================================
// 审批工作台卡片：我的待审批（view=todo），行内快速通过/驳回
//
// 职责：展示前 5 条待办；通过/驳回前弹窗填写意见（驳回必填），带 expectedVersion 防并发。
// 边界：只调用既有 GET /api/workflow/requests?view=todo 与 POST .../decide；
//       多级审批的下一步流转、加签、转交仍在审批中心完成。
// 关键约束：不自动重试决议（非幂等写请求）；409 时提示刷新并重新拉取列表。
// =============================================================================

import { computed, h, ref } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { Empty, Input, Modal, message } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import type { components } from '../../types/api';
import type { PageResult } from '../../types/page';
import { formatDateTime } from '../../utils/datetime';

type WorkflowRequestVo = components['schemas']['WorkflowRequestVo'];

const { t } = useI18n();
const queryClient = useQueryClient();
const simpleImage = Empty.PRESENTED_IMAGE_SIMPLE;
const busyId = ref<string | null>(null);
const busyAction = ref<'approve' | 'reject' | null>(null);
const canApprove = computed(() => hasPerm(PERMS.REQUEST_APPROVE));

const todoQuery = useQuery({
  queryKey: ['workbench-workflow-todo'],
  queryFn: ({ signal }) =>
    http.get<PageResult<WorkflowRequestVo>>('/api/workflow/requests?view=todo&page=1&size=5', signal),
});
const rows = computed(() => todoQuery.data.value?.data ?? []);
const total = computed(() => todoQuery.data.value?.page.total ?? 0);

/** 弹窗收集意见后提交；驳回要求填写原因，便于发起人修改后重提。 */
function decide(row: WorkflowRequestVo, action: 'approve' | 'reject'): void {
  const note = ref('');
  Modal.confirm({
    title: t(action === 'approve' ? 'workbench.approveTitle' : 'workbench.rejectTitle', { title: row.title }),
    content: () =>
      h(Input.TextArea, {
        value: note.value,
        'onUpdate:value': (v: string) => (note.value = v),
        rows: 3,
        maxlength: 500,
        placeholder: t(action === 'approve' ? 'workbench.notePlaceholder' : 'workbench.rejectReasonRequired'),
      }),
    okText: t(action === 'approve' ? 'workflow.approveBtn' : 'workflow.rejectBtn'),
    okButtonProps: { danger: action === 'reject' },
    onOk: async () => {
      if (action === 'reject' && !note.value.trim()) {
        message.warning(t('workbench.rejectReasonRequired'));
        return Promise.reject(new Error('reason required'));
      }
      await submit(row, action, note.value.trim());
    },
  });
}

async function submit(row: WorkflowRequestVo, action: 'approve' | 'reject', note: string): Promise<void> {
  busyId.value = row.id;
  busyAction.value = action;
  try {
    await http.post(`/api/workflow/requests/${row.id}/decide`, {
      action,
      note: note || null,
      expectedVersion: row.version,
    });
    message.success(t('workflow.decidedSuccess'));
  } catch (error) {
    const conflict = error instanceof ApiError && error.status === 409;
    message.error(conflict ? t('workbench.todoConflict') : error instanceof ApiError ? error.message : t('workbench.decideFailed'));
  } finally {
    busyId.value = null;
    busyAction.value = null;
    void queryClient.invalidateQueries({ queryKey: ['workbench-workflow-todo'] });
    void queryClient.invalidateQueries({ queryKey: ['workflow-requests'] });
    void queryClient.invalidateQueries({ queryKey: ['workflow-stats'] });
  }
}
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
