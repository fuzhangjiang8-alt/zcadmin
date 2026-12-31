<template>
  <a-modal
    :open="open"
    :title="editing ? t('configs.editTitle', { key: editing.key }) : t('configs.newTitle')"
    :confirm-loading="submitting"
    :mask-closable="false"
    @ok="submit"
    @update:open="emit('update:open', $event)"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('configs.colModule')" name="module">
        <a-select
          v-model:value="form.module"
          :options="moduleOptions"
          :disabled="!!editing?.isSystem"
          :placeholder="t('configs.modulePlaceholder')"
        />
      </a-form-item>
      <a-form-item v-if="!editing" :label="t('configs.key')" name="key">
        <a-input v-model:value="form.key" :placeholder="t('configs.keyPlaceholder')" />
      </a-form-item>
      <a-form-item v-if="!editing" :label="t('configs.valueType')" name="valueType">
        <a-select v-model:value="form.valueType" :options="valueTypeOptions" />
      </a-form-item>
      <a-form-item :label="t('configs.name')" name="name">
        <a-input v-model:value="form.name" :placeholder="t('configs.namePlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('configs.value')" name="value">
        <a-switch
          v-if="form.valueType === 'boolean'"
          :checked="form.value === 'true'"
          @update:checked="(checked: boolean) => (form.value = checked ? 'true' : 'false')"
        />
        <a-input-number
          v-else-if="form.valueType === 'number'"
          :value="numberValue"
          style="width: 100%"
          @update:value="(v: number | null) => (form.value = v === null || v === undefined ? '' : String(v))"
        />
        <a-textarea v-else v-model:value="form.value" :rows="form.valueType === 'json' ? 6 : 2" />
      </a-form-item>
      <a-form-item :label="t('configs.remark')" name="remark">
        <a-input v-model:value="form.remark" :placeholder="t('configs.remarkPlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('configs.publicLabel')" name="isPublic">
        <a-switch v-model:checked="form.isPublic" />
        <span class="hint">{{ t('configs.publicHint') }}</span>
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 参数配置编辑弹窗
//
// 值控件随值类型切换（开关 / 数字 / 文本域），保存前按类型校验；
// 内置参数的模块由后端目录决定，表单里禁用修改。
// =============================================================================
import { computed, reactive, ref, watch } from 'vue';
import { useMutation, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import { moduleLabel, valueError, type ConfigVo } from './configTypes';

const props = defineProps<{
  open: boolean;
  editing: ConfigVo | null;
  defaultModule: string;
  modules: { code: string; name: string }[];
}>();
const emit = defineEmits<{
  (e: 'update:open', value: boolean): void;
  (e: 'saved'): void;
}>();

const { t } = useI18n();
const queryClient = useQueryClient();
const formRef = ref<FormInstance>();
const submitting = ref(false);
const form = reactive({
  key: '',
  module: 'system',
  valueType: 'string',
  name: '',
  value: '',
  remark: '',
  isPublic: false,
});

const moduleOptions = computed(() =>
  props.modules.map(m => ({ value: m.code, label: moduleLabel(t, m.code, m.name) })),
);
const valueTypeOptions = computed(() => [
  { value: 'string', label: t('configs.typeString') },
  { value: 'number', label: t('configs.typeNumber') },
  { value: 'boolean', label: t('configs.typeBoolean') },
  { value: 'json', label: t('configs.typeJson') },
]);
const rules = {
  module: [{ required: true, message: t('configs.moduleRequired') }],
  key: [{ required: true, max: 128, message: t('configs.keyRule') }],
  name: [{ required: true, message: t('configs.nameRequired') }],
  valueType: [{ required: true, message: t('configs.valueTypeRequired') }],
};
const numberValue = computed(() => {
  const n = Number(form.value);
  return Number.isFinite(n) && form.value.trim() !== '' ? n : null;
});

function fill(): void {
  const vo = props.editing;
  if (vo) {
    form.key = vo.key;
    form.module = vo.module;
    form.valueType = vo.valueType;
    form.name = vo.name;
    form.value = vo.value;
    form.remark = vo.remark ?? '';
    form.isPublic = vo.isPublic;
    return;
  }
  form.key = '';
  form.module = props.defaultModule;
  form.valueType = 'string';
  form.name = '';
  form.value = '';
  form.remark = '';
  form.isPublic = false;
}

watch(
  () => props.open,
  open => {
    if (open) fill();
  },
);

const saveMutation = useMutation({
  mutationFn: async () => {
    if (props.editing) {
      return http.put<ConfigVo>(`/api/system/configs/${props.editing.id}`, {
        value: form.value,
        name: form.name.trim(),
        remark: form.remark.trim() || null,
        isPublic: form.isPublic,
        module: props.editing.isSystem ? undefined : form.module,
      });
    }
    return http.post<ConfigVo>('/api/system/configs', {
      key: form.key.trim(),
      value: form.value,
      name: form.name.trim(),
      remark: form.remark.trim() || null,
      isPublic: form.isPublic,
      module: form.module,
      valueType: form.valueType,
    });
  },
  onSuccess: () => {
    message.success(t('configs.saved'));
    emit('update:open', false);
    emit('saved');
    void queryClient.invalidateQueries({ queryKey: ['configs'] });
    void queryClient.invalidateQueries({ queryKey: ['config-modules'] });
  },
  onError: error => {
    message.error(error instanceof ApiError ? error.message : t('configs.saveFailed'));
  },
  onSettled: () => {
    submitting.value = false;
  },
});

async function submit(): Promise<void> {
  try {
    await formRef.value?.validate();
  } catch {
    return;
  }
  const error = valueError(t, form.valueType, form.value);
  if (error) {
    message.error(error);
    return;
  }
  submitting.value = true;
  saveMutation.mutate();
}
</script>

<style scoped>
.hint {
  margin-left: 8px;
  color: #94a3b8;
  font-size: 12px;
}
</style>
