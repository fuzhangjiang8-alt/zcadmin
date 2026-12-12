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
  </div>
</template>

<script setup lang="ts">
// 审批步骤进度（多级流程）：打开决议弹窗时按需加载步骤实例。
import { computed } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import { formatDateTime } from '../../utils/datetime';

interface RequestStep {
  id: string;
  stepNo: number;
  name: string;
  status: string;
  note: string | null;
  decidedAt: string | null;
  dueAt: string | null;
}

const props = defineProps<{ requestId: string; open: boolean }>();
const { t } = useI18n();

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
function stepDescription(step: RequestStep): string {
  const parts = [stepLabel(step.status)];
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
</style>
