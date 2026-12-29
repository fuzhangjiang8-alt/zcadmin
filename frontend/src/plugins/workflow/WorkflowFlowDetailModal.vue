<template>
  <!--
    审批流程详情弹窗（workflow 插件）
    职责：按时间顺序展示整个审批流程：每一步的审批人/角色、状态、处理时间与意见。
    边界：数据走 vue-query 查询既有步骤接口，只读展示；文案走 vue-i18n。
  -->
  <a-modal
    :open="request !== null"
    :title="t('workflow.flowDetailTitle')"
    width="760px"
    @cancel="emit('close')"
  >
    <template v-if="request">
      <a-descriptions :column="2" size="small" bordered>
        <a-descriptions-item :label="t('workflow.colCode')">{{ request.code }}</a-descriptions-item>
        <a-descriptions-item :label="t('workflow.colStatus')">
          <a-tag :color="statusColor(request.status)">{{ statusLabel(request.status) }}</a-tag>
        </a-descriptions-item>
        <a-descriptions-item :label="t('workflow.colTitle')" :span="2">{{ request.title }}</a-descriptions-item>
        <a-descriptions-item :label="t('workflow.flowBizType')">
          <a-tag>{{ bizTypeLabel(request.bizType) }}</a-tag>
        </a-descriptions-item>
        <a-descriptions-item :label="t('workflow.flowAmount')">
          {{ (request.amountCents / 100).toFixed(2) }}
        </a-descriptions-item>
        <a-descriptions-item :label="t('workflow.flowApplicant')">
          {{ request.createdByName || request.createdBy }}
        </a-descriptions-item>
        <a-descriptions-item :label="t('workflow.flowCreatedAt')">
          {{ formatDateTime(request.createdAt) }}
        </a-descriptions-item>
        <a-descriptions-item v-if="request.remark" :label="t('workflow.fieldRemark')" :span="2">
          {{ request.remark }}
        </a-descriptions-item>
        <a-descriptions-item v-if="request.decisionNote" :label="t('workflow.colDecisionNote')" :span="2">
          {{ request.decisionNote }}
        </a-descriptions-item>
      </a-descriptions>

      <div class="flow-title">{{ t('workflow.flowProgressTitle') }}</div>
      <a-spin :spinning="isFetching">
        <a-alert v-if="stepsQuery.isError.value || (!isFetching && request.totalSteps > 0 && !steps.length)" type="error" :message="t('common.loadError')">
          <template #action><a-button @click="stepsQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
        </a-alert>
        <a-steps v-else-if="steps.length > 0" direction="vertical" size="small" :current="currentIndex">
          <a-step
            v-for="(step, index) in steps"
            :key="step.id"
            :title="t('workflow.flowStepTitle', { no: step.stepNo, name: step.name })"
            :status="stepStatus(step.status, index)"
          >
            <template #description>
              <div class="flow-step">
                <div class="flow-row">
                  <span v-if="step.approverKind === 'role'">
                    {{ t('workflow.flowApproverRole', { name: step.approverName || '-' }) }}
                  </span>
                  <span v-else>
                    {{ t('workflow.flowApproverUser', { name: step.approverName || '-' }) }}
                  </span>
                  <a-tag :color="tagColor(step.status)">{{ stepLabel(step.status) }}</a-tag>
                </div>
                <div v-if="step.status === 'pending' && index === currentIndex" class="flow-row">
                  <a-tag color="processing">{{ waitText(step) }}</a-tag>
                </div>
                <div v-if="step.status === 'pending' && index > currentIndex" class="flow-row muted">
                  {{ t('workflow.flowNotStarted') }}
                </div>
                <div v-if="step.approverKind === 'role' && step.approvers.length === 0" class="flow-row muted">
                  {{ t('workflow.flowRoleAny') }}
                </div>
                <div v-if="step.assigneeName && step.assigneeName !== step.approverName" class="flow-row">
                  {{ t('workflow.flowAssignee', { name: step.assigneeName }) }}
                </div>
                <div v-if="step.approvers.length > 0" class="flow-row">
                  <span>{{ t('workflow.flowMultiApprovers', { done: step.approvalDone, total: step.approvalTotal }) }}</span>
                  <a-tag v-for="a in step.approvers" :key="a.userId" :color="tagColor(a.status)">
                    {{ a.name }} · {{ stepLabel(a.status) }}
                  </a-tag>
                </div>
                <div v-if="step.status === 'skipped'" class="flow-row muted">{{ t('workflow.flowSkippedHint') }}</div>
                <div v-if="step.status === 'pending' && step.dueAt" class="flow-row">
                  {{ t('workflow.flowDueAt', { time: formatDateTime(step.dueAt) }) }}
                </div>
                <div v-if="step.decidedByName" class="flow-row">
                  {{ t('workflow.flowDecidedBy', { name: step.decidedByName }) }}
                  <span v-if="step.decidedAt"> · {{ t('workflow.flowDecidedAt', { time: formatDateTime(step.decidedAt) }) }}</span>
                </div>
                <div v-if="step.note" class="flow-row">{{ t('workflow.flowDecisionNote', { note: step.note }) }}</div>
              </div>
            </template>
          </a-step>
        </a-steps>

        <template v-else-if="request.totalSteps === 0">
          <a-steps direction="vertical" size="small" :current="fallbackCurrent">
            <a-step
              :title="t('workflow.flowApplicantNode')"
              status="finish"
              :description="`${request.createdByName || request.createdBy} · ${formatDateTime(request.createdAt)}`"
            />
            <a-step :title="t('workflow.flowResultNode')" :status="fallbackStatus" :description="fallbackDesc" />
          </a-steps>
          <div class="flow-row muted">{{ t('workflow.flowSingleLevel') }}</div>
        </template>
      </a-spin>
    </template>
    <template #footer>
      <a-button @click="emit('close')">{{ t('workflow.flowClose') }}</a-button>
    </template>
  </a-modal>
</template>

<script setup lang="ts">
import { Steps as ASteps, Step as AStep } from 'ant-design-vue';
// 审批流程详情：时间顺序步骤视图与单级审批回退展示。
import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { stepKey } from './queries';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import type { components } from '../../types/api';
import { formatDateTime } from '../../utils/datetime';

type WorkflowRequestVo = components['schemas']['WorkflowRequestVo'];
type RequestStepVo = components['schemas']['RequestStepVo'];

const props = defineProps<{ request: WorkflowRequestVo | null }>();
const emit = defineEmits<{ close: [] }>();
const { t } = useI18n();

const stepsQuery = useQuery({
  queryKey: computed(() => stepKey(props.request?.id ?? '')),
  queryFn: ({ signal }) =>
    http.get<RequestStepVo[]>(`/api/workflow/requests/${props.request?.id}/steps`, signal),
  enabled: computed(() => !!props.request?.totalSteps),
});
const steps = computed(() => stepsQuery.data.value ?? []);
const isFetching = computed(() => stepsQuery.isFetching.value);

const currentIndex = computed(() => {
  const idx = steps.value.findIndex((s) => s.status === 'pending');
  return idx >= 0 ? idx : steps.value.length;
});

function statusColor(status: string): string {
  const colors: Record<string, string> = { approved: 'green', rejected: 'red', cancelled: 'default' };
  return colors[status] ?? 'processing';
}
function statusLabel(status: string): string {
  const keys: Record<string, string> = {
    approved: 'statusApproved',
    rejected: 'statusRejected',
    cancelled: 'statusCancelled',
  };
  return t(`workflow.${keys[status] ?? 'statusPending'}`);
}
function bizTypeLabel(bizType: string): string {
  const keys: Record<string, string> = { contract: 'typeContract', discount: 'typeDiscount', refund: 'typeRefund' };
  return t(`workflow.${keys[bizType] ?? 'typeGeneral'}`);
}
function tagColor(status: string): string {
  if (status === 'approved') return 'green';
  if (status === 'rejected') return 'red';
  if (status === 'pending') return 'processing';
  return 'default';
}
function stepStatus(status: string, index: number): 'wait' | 'process' | 'finish' | 'error' {
  if (status === 'approved') return 'finish';
  if (status === 'rejected') return 'error';
  if (status === 'pending') return index === currentIndex.value ? 'process' : 'wait';
  return 'wait';
}
function stepLabel(status: string): string {
  const keys: Record<string, string> = {
    approved: 'stepApproved',
    rejected: 'stepRejected',
    skipped: 'stepSkipped',
    cancelled: 'stepCancelled',
    pending: 'stepPending',
  };
  return t(`workflow.${keys[status] ?? 'stepPending'}`);
}
function waitText(step: RequestStepVo): string {
  const name = step.approverName || step.assigneeName || '-';
  if (step.approverKind === 'role') return t('workflow.flowWaitForRole', { name });
  return t('workflow.flowWaitFor', { name });
}

const fallbackCurrent = computed(() => (props.request?.status === 'pending' ? 1 : 2));
const fallbackStatus = computed<'wait' | 'process' | 'finish' | 'error'>(() => {
  const status = props.request?.status;
  if (status === 'rejected') return 'error';
  if (status === 'pending') return 'process';
  return 'finish';
});
const fallbackDesc = computed(() => {
  const req = props.request;
  if (!req) return '';
  const parts = [statusLabel(req.status)];
  if (req.decidedByName) parts.push(t('workflow.flowDecidedBy', { name: req.decidedByName }));
  if (req.decidedAt) parts.push(t('workflow.flowDecidedAt', { time: formatDateTime(req.decidedAt) }));
  if (req.decisionNote) parts.push(t('workflow.flowDecisionNote', { note: req.decisionNote }));
  if (req.status === 'pending') parts.push(t('workflow.flowApproverPending'));
  return parts.join(' · ');
});
</script>

<style scoped>
.flow-title {
  margin: 20px 0 12px;
  font-weight: 600;
  color: var(--ad-color-text);
}
.flow-step {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-bottom: 8px;
}
.flow-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  color: var(--ad-color-text-secondary);
}
.muted {
  color: var(--ad-color-text-secondary);
}
</style>
