<template>
  <div v-if="steps.length > 0" class="steps-bar">
    <div class="steps-title">{{ t('workflow.stepsTitle') }}</div>
    <a-steps :current="currentIndex" size="small" direction="vertical">
      <a-step
        v-for="step in steps"
        :key="step.id"
        :title="step.name"
        :status="stepStatus(step.status)"
        :description="stepDescription(step)"
      />
    </a-steps>

    <div v-if="currentStep" class="steps-actions">
      <a-button size="small" @click="openTransfer">{{ t('workflow.transferBtn') }}</a-button>
      <a-button size="small" @click="openAddSign('after_current')">{{ t('workflow.addSignAfter') }}</a-button>
      <a-button size="small" @click="openAddSign('before_current')">{{ t('workflow.addSignBefore') }}</a-button>
    </div>

    <a-modal
      v-model:open="actionOpen"
      :title="actionTitle"
      :confirm-loading="acting"
      @ok="submitAction"
    >
      <a-form layout="vertical">
        <a-form-item v-if="actionMode === 'addsign'" :label="t('workflow.addSignPosition')">
          <a-select v-model:value="actionForm.position">
            <a-select-option value="after_current">{{ t('workflow.addSignAfter') }}</a-select-option>
            <a-select-option value="before_current">{{ t('workflow.addSignBefore') }}</a-select-option>
          </a-select>
        </a-form-item>
        <a-form-item :label="t('workflow.selectUser')" required>
          <a-select
            v-if="userOptions.length > 0"
            v-model:value="actionForm.userId"
            show-search
            :placeholder="t('workflow.selectUser')"
          >
            <a-select-option v-for="u in userOptions" :key="u.id" :value="u.id">
              {{ u.username }}（{{ u.displayName }}）
            </a-select-option>
          </a-select>
          <a-input v-else v-model:value="actionForm.userId" :placeholder="t('workflow.userIdPlaceholder')" />
        </a-form-item>
      </a-form>
    </a-modal>
  </div>
</template>

<script setup lang="ts">
// 审批步骤进度（多级流程）：打开决议弹窗时按需加载步骤实例；支持转交与加签。
import { computed, reactive, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { formatDateTime } from '../../utils/datetime';
import type { PageResult } from '../../types/page';

interface RequestStep {
  id: string;
  stepNo: number;
  name: string;
  status: string;
  note: string | null;
  decidedAt: string | null;
  dueAt: string | null;
  signMode: string;
  approvalDone: number;
  approvalTotal: number;
  approverKind: string;
  approverName?: string | null;
  assigneeName?: string | null;
  decidedByName?: string | null;
  approvers?: { userId: string; name: string; status: string }[];
}
interface UserOption {
  id: string;
  username: string;
  displayName: string;
}

const props = defineProps<{ requestId: string; open: boolean }>();
const emit = defineEmits<{ changed: [] }>();
const { t } = useI18n();
const queryClient = useQueryClient();

const query = useQuery({
  queryKey: computed(() => ['workflow-steps', props.requestId] as const),
  queryFn: ({ signal }) =>
    http.get<RequestStep[]>(`/api/workflow/requests/${props.requestId}/steps`, signal),
  enabled: computed(() => props.open && props.requestId.length > 0),
});
const steps = computed(() => query.data.value ?? []);
const currentIndex = computed(() => {
  const idx = steps.value.findIndex((s) => s.status === 'pending');
  return idx >= 0 ? idx : steps.value.length;
});
const currentStep = computed(() => steps.value[currentIndex.value] ?? null);

const actionOpen = ref(false);
const actionMode = ref<'transfer' | 'addsign'>('transfer');
const actionForm = reactive({ userId: undefined as string | undefined, position: 'after_current' });
const actionTitle = computed(() =>
  actionMode.value === 'transfer' ? t('workflow.transferBtn') : t('workflow.addSignBtn'),
);

const usersQuery = useQuery({
  queryKey: ['workflow-step-users'],
  queryFn: ({ signal }) => http.get<PageResult<UserOption>>('/api/system/users?page=1&size=200', signal),
  enabled: computed(() => actionOpen.value),
});
const userOptions = computed(() => usersQuery.data.value?.data ?? []);

function openTransfer(): void {
  actionMode.value = 'transfer';
  actionForm.userId = undefined;
  actionOpen.value = true;
}
function openAddSign(position: string): void {
  actionMode.value = 'addsign';
  actionForm.userId = undefined;
  actionForm.position = position;
  actionOpen.value = true;
}

const actionMutation = useMutation({
  mutationFn: () => {
    const userId = actionForm.userId as string;
    if (actionMode.value === 'transfer') {
      return http.post(`/api/workflow/requests/${props.requestId}/steps/${currentStep.value?.id}/transfer`, {
        toUserId: userId,
      });
    }
    return http.post(`/api/workflow/requests/${props.requestId}/add-sign`, {
      userId,
      position: actionForm.position,
    });
  },
  onSuccess: () => {
    actionOpen.value = false;
    void queryClient.invalidateQueries({ queryKey: ['workflow-steps', props.requestId] });
    emit('changed');
  },
  onError: (err: Error) => message.error(err instanceof ApiError ? err.message : t('workflow.actionFailed')),
});
const acting = computed(() => actionMutation.isPending.value);

function submitAction(): void {
  if (!actionForm.userId) return;
  actionMutation.mutate();
}

function stepStatus(status: string): 'wait' | 'process' | 'finish' | 'error' {
  if (status === 'approved') return 'finish';
  if (status === 'rejected') return 'error';
  if (status === 'pending') return 'process';
  return 'wait';
}
function stepLabel(status: string): string {
  if (status === 'approved') return t('workflow.stepApproved');
  if (status === 'rejected') return t('workflow.stepRejected');
  if (status === 'cancelled') return t('workflow.stepCancelled');
  if (status === 'skipped') return t('workflow.stepSkipped');
  return t('workflow.stepPending');
}
function signLabel(step: RequestStep): string {
  if (step.signMode === 'all') return t('workflow.signAll');
  if (step.signMode === 'any') return t('workflow.signAny');
  return '';
}
function stepDescription(step: RequestStep): string {
  const parts = [stepLabel(step.status)];
  const name = step.approverName || step.assigneeName || '-';
  parts.push(step.approverKind === 'role'
    ? t('workflow.flowApproverRole', { name })
    : t('workflow.flowApproverUser', { name }));
  const sign = signLabel(step);
  if (sign) parts.push(sign);
  if (step.approvalTotal > 0) {
    parts.push(t('workflow.stepProgress', { done: step.approvalDone, total: step.approvalTotal }));
  }
  if (step.approvers && step.approvers.length > 0) {
    parts.push(step.approvers.map((a) => `${a.name}(${stepLabel(a.status)})`).join(' / '));
  }
  if (step.decidedByName) parts.push(t('workflow.flowDecidedBy', { name: step.decidedByName }));
  if (step.decidedAt) parts.push(formatDateTime(step.decidedAt));
  else if (step.dueAt) parts.push(formatDateTime(step.dueAt));
  if (step.note) parts.push(step.note);
  return parts.join(' · ');
}
</script>

<style scoped>
.steps-bar {
  margin-bottom: 16px;
}
.steps-title {
  margin-bottom: 8px;
  color: var(--ad-color-text-secondary);
  font-size: 12px;
}
.steps-actions {
  display: flex;
  gap: 8px;
  margin-top: 8px;
}
</style>
