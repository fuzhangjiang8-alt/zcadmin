<template>
  <a-drawer
    v-model:open="open"
    :title="editingId ? t('flowDesigner.editFlow') : t('flowDesigner.newFlow')"
    width="680"
    @close="emit('update:open', false)"
  >
    <a-form layout="vertical">
      <a-row :gutter="12">
        <a-col :span="8">
          <a-form-item :label="t('flowDesigner.code')"><a-input v-model:value="form.code" /></a-form-item>
        </a-col>
        <a-col :span="8">
          <a-form-item :label="t('flowDesigner.name')"><a-input v-model:value="form.name" /></a-form-item>
        </a-col>
        <a-col :span="8">
          <a-form-item :label="t('flowDesigner.bizType')">
            <a-select v-model:value="form.bizType">
              <a-select-option value="general">{{ t('workflow.typeGeneral') }}</a-select-option>
              <a-select-option value="contract">{{ t('workflow.typeContract') }}</a-select-option>
              <a-select-option value="discount">{{ t('workflow.typeDiscount') }}</a-select-option>
              <a-select-option value="refund">{{ t('workflow.typeRefund') }}</a-select-option>
            </a-select>
          </a-form-item>
        </a-col>
      </a-row>
      <a-form-item>
        <a-checkbox v-model:checked="form.enabled">{{ t('flowDesigner.enabled') }}</a-checkbox>
      </a-form-item>

      <a-form-item :label="t('flowDesigner.steps')">
        <div v-for="(step, idx) in form.steps" :key="idx" class="step-row">
          <a-space class="step-actions">
            <a-button size="small" :disabled="idx === 0" @click="moveStep(idx, -1)">{{ t('flowDesigner.moveUp') }}</a-button>
            <a-button size="small" :disabled="idx === form.steps.length - 1" @click="moveStep(idx, 1)">{{ t('flowDesigner.moveDown') }}</a-button>
            <a-button size="small" danger @click="removeStep(idx)">{{ t('flowDesigner.removeStep') }}</a-button>
          </a-space>
          <a-row :gutter="8">
            <a-col :span="8">
              <a-input v-model:value="step.name" :placeholder="t('flowDesigner.stepName')" />
            </a-col>
            <a-col :span="5">
              <a-select v-model:value="step.approverKind" style="width: 100%">
                <a-select-option value="user">{{ t('flowDesigner.kindUser') }}</a-select-option>
                <a-select-option value="role">{{ t('flowDesigner.kindRole') }}</a-select-option>
              </a-select>
            </a-col>
            <a-col :span="11">
              <a-select
                v-model:value="step.approverRef"
                show-search
                :placeholder="step.approverKind === 'user' ? t('flowDesigner.searchUser') : t('flowDesigner.searchRole')"
                :options="step.approverKind === 'user' ? userOptions : roleOptions"
                :filter-option="false"
                @search="(kw: string) => onSearchApprovers(step.approverKind, kw)"
              />
            </a-col>
          </a-row>
          <a-row :gutter="8" style="margin-top: 8px">
            <a-col :span="8">
              <a-select v-model:value="step.signMode" style="width: 100%">
                <a-select-option value="single">{{ t('flowDesigner.modeSingle') }}</a-select-option>
                <a-select-option value="any">{{ t('flowDesigner.modeAny') }}</a-select-option>
                <a-select-option value="all">{{ t('flowDesigner.modeAll') }}</a-select-option>
              </a-select>
            </a-col>
            <a-col :span="8">
              <a-input-number v-model:value="step.timeoutHours" :min="1" :placeholder="t('flowDesigner.timeoutHours')" style="width: 100%" />
            </a-col>
            <a-col :span="8">
              <a-input-number v-model:value="step.minAmountYuan" :min="0" :placeholder="t('flowDesigner.minAmountYuan')" style="width: 100%" />
            </a-col>
          </a-row>
        </div>
        <a-button :disabled="form.steps.length >= 20" @click="addStep">{{ t('flowDesigner.addStep') }}</a-button>
      </a-form-item>
    </a-form>

    <template #footer>
      <a-space>
        <a-button @click="close">{{ t('common.cancel') }}</a-button>
        <a-button type="primary" :loading="saving" @click="save">{{ t('flowDesigner.save') }}</a-button>
      </a-space>
    </template>
  </a-drawer>
</template>

<script setup lang="ts">
// 审批流程设计器（P1-6）：可视化增删排序步骤、签批模式与金额条件（元↔分在前端换算）。
import { computed, ref, watch } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';

const props = defineProps<{ open: boolean; flowId?: string | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean]; saved: [] }>();

const { t } = useI18n();
const open = computed({ get: () => props.open, set: (v) => emit('update:open', v) });
const editingId = computed(() => props.flowId ?? null);

interface StepForm {
  name: string; approverKind: string; approverRef?: string;
  signMode: string; timeoutHours?: number | null; minAmountYuan?: number | null;
}
interface FlowForm { code: string; name: string; bizType: string; enabled: boolean; steps: StepForm[] }

const form = ref<FlowForm>({ code: '', name: '', bizType: 'general', enabled: true, steps: [] });
const saving = ref(false);
const userOptions = ref<{ label: string; value: string }[]>([]);
const roleOptions = ref<{ label: string; value: string }[]>([]);

function blankStep(): StepForm {
  return { name: '', approverKind: 'user', approverRef: undefined, signMode: 'single', timeoutHours: null, minAmountYuan: null };
}
function addStep(): void { form.value.steps.push(blankStep()); }
function removeStep(idx: number): void { form.value.steps.splice(idx, 1); }
function moveStep(idx: number, dir: number): void {
  const target = idx + dir;
  if (target < 0 || target >= form.value.steps.length) return;
  const [item] = form.value.steps.splice(idx, 1);
  form.value.steps.splice(target, 0, item);
}
function close(): void { emit('update:open', false); }

async function loadApprovers(kind: string, keyword: string): Promise<void> {
  try {
    if (kind === 'user') {
      const page = await http.get<{ data: { id: string; username: string; displayName: string }[] }>(
        `/api/system/users?page=1&size=50&keyword=${encodeURIComponent(keyword)}`,
      );
      userOptions.value = page.data.map((u) => ({ label: `${u.displayName} (${u.username})`, value: u.id }));
    } else {
      const page = await http.get<{ data: { id: string; name: string; code: string }[] }>(
        `/api/system/roles?page=1&size=50&keyword=${encodeURIComponent(keyword)}`,
      );
      roleOptions.value = page.data.map((r) => ({ label: `${r.name} (${r.code})`, value: r.id }));
    }
  } catch {
    // 搜索失败不阻塞设计器，已加载选项仍可选用。
  }
}
let searchTimer: ReturnType<typeof setTimeout> | undefined;
function onSearchApprovers(kind: string, keyword: string): void {
  clearTimeout(searchTimer);
  searchTimer = setTimeout(() => void loadApprovers(kind, keyword), 250);
}

watch(() => props.open, async (isOpen) => {
  if (!isOpen) return;
  await Promise.all([loadApprovers('user', ''), loadApprovers('role', '')]);
  if (props.flowId) {
    const flow = await http.get<{
      code: string; name: string; bizType: string; enabled: boolean;
      steps: { name: string; approverKind: string; approverRef: string; signMode: string; timeoutHours?: number | null; conditionMinAmountCents?: number | null }[];
    }>(`/api/workflow/flows/${props.flowId}`);
    form.value = {
      code: flow.code, name: flow.name, bizType: flow.bizType, enabled: flow.enabled,
      steps: flow.steps.map((s) => ({
        name: s.name, approverKind: s.approverKind, approverRef: s.approverRef,
        signMode: s.signMode ?? 'single', timeoutHours: s.timeoutHours ?? null,
        minAmountYuan: s.conditionMinAmountCents == null ? null : s.conditionMinAmountCents / 100,
      })),
    };
  } else {
    form.value = { code: '', name: '', bizType: 'general', enabled: true, steps: [blankStep()] };
  }
});

async function save(): Promise<void> {
  if (!form.value.code.trim() || !form.value.name.trim() || form.value.steps.length === 0) {
    message.warning(t('flowDesigner.steps'));
    return;
  }
  const body = {
    code: form.value.code.trim(),
    name: form.value.name.trim(),
    bizType: form.value.bizType,
    enabled: form.value.enabled,
    steps: form.value.steps.map((s, i) => ({
      stepNo: i + 1,
      name: s.name.trim(),
      approverKind: s.approverKind,
      approverRef: s.approverRef,
      timeoutHours: s.timeoutHours ?? null,
      signMode: s.signMode,
      approverUserIds: [] as string[],
      conditionMinAmountCents: s.minAmountYuan == null ? null : Math.round(s.minAmountYuan * 100),
    })),
  };
  saving.value = true;
  try {
    if (props.flowId) {
      await http.put(`/api/workflow/flows/${props.flowId}`, body);
    } else {
      await http.post('/api/workflow/flows', body);
    }
    message.success(t('flowDesigner.saved'));
    emit('saved');
    close();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('flowDesigner.saved'));
  } finally {
    saving.value = false;
  }
}
</script>

<style scoped>
.step-row {
  border: 1px solid var(--border-color, #f0f0f0);
  border-radius: 8px;
  padding: 12px;
  margin-bottom: 12px;
}
.step-actions { margin-bottom: 8px; }
</style>
