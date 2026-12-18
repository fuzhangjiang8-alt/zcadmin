<template>
  <!-- 两个入口共享同一份用户确认快照；冲突时不自动重放。 -->
  <a-modal v-if="row" :open="true" :title="title" :confirm-loading="saving" :closable="!saving"
    :mask-closable="false" :keyboard="!saving" :cancel-button-props="{ disabled: saving }"
    :ok-button-props="{ danger: action === 'reject', disabled: conflicted }" :ok-text="actionLabel"
    @cancel="row = null" @ok="submit">
    <a-alert v-if="conflicted" type="warning" :message="t('workbench.todoConflict')" />
    <WorkflowStepsBar v-if="row.totalSteps && hasPerm(PERMS.REQUEST_GET) && !conflicted"
      :request-id="row.id" :open="true" :actions="action === 'process' ? row.availableActions : []" @changed="finish" />
    <a-form v-if="action !== 'process'" layout="vertical">
      <a-form-item :label="t('workflow.fieldDecisionNote')" :required="action === 'reject'">
        <a-textarea v-model:value="note" :maxlength="500" :rows="3" :disabled="saving" />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// 工作台和审批列表共用的决议弹窗。转交或加签成功后关闭，下一次操作必须使用新版本。
import { computed, ref } from 'vue';
import { useMutation, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import type { components } from '../../types/api';
import WorkflowStepsBar from './WorkflowStepsBar.vue';
import { refreshWorkflow } from './queries';

type Row = components['schemas']['WorkflowRequestVo'];
type Action = 'approve' | 'reject' | 'cancel' | 'process';
const { t } = useI18n();
const client = useQueryClient();
const row = ref<Row | null>(null);
const action = ref<Action>('approve');
const note = ref('');
const conflicted = ref(false);
const actionLabel = computed(() => t(action.value === 'process' ? 'workflow.flowClose' : 'workflow.' + action.value + 'Btn'));
const title = computed(() => (action.value === 'process' ? t('workflow.process') : actionLabel.value) + ' · ' + row.value?.title);

/** 固定本次确认的单据和版本，保留失败后的输入。 */
function open(item: Row, next: Action) {
  row.value = item;
  action.value = next;
  note.value = '';
  conflicted.value = false;
}
function finish() {
  void refreshWorkflow(client, row.value?.id);
  row.value = null;
}
const { mutate, isPending: saving } = useMutation({
  mutationFn: (item: Row) => http.post('/api/workflow/requests/' + item.id + '/decide', {
    action: action.value, note: note.value.trim() || null, expectedVersion: item.version,
  }),
  retry: false,
  onSuccess: () => { message.success(t('workflow.decidedSuccess')); finish(); },
  onError: (error: Error) => {
    if (error instanceof ApiError && error.status === 409) {
      conflicted.value = true;
      void refreshWorkflow(client, row.value?.id);
    } else message.error(error.message || t('workflow.actionFailed'));
  },
});
function submit() {
  if (!row.value || saving.value || conflicted.value) return;
  if (action.value === 'process') { row.value = null; return; }
  if (action.value === 'reject' && !note.value.trim()) { message.warning(t('workbench.rejectReasonRequired')); return; }
  mutate(row.value);
}
defineExpose({ open });
</script>
