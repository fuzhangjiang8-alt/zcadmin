<template>
  <a-modal
    :open="open"
    :title="user ? t('users.editTitle') : t('users.createTitle')"
    :confirm-loading="submitting" :mask-closable="false" :keyboard="!submitting" :closable="!submitting" :cancel-button-props="{ disabled: submitting }"
    :ok-text="user ? t('users.save') : t('users.okCreate')"
    :cancel-text="t('users.cancel')"
    @ok="submit"
    @update:open="emit('update:open', $event)"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('users.username')" name="username">
        <a-input v-model:value="form.username" :disabled="!!user" :placeholder="t('users.usernamePlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('users.displayName')" name="displayName">
        <a-input v-model:value="form.displayName" :placeholder="t('users.displayNamePlaceholder')" />
      </a-form-item>
      <a-form-item :label="user ? t('users.resetPasswordLabel') : t('users.password')" name="password">
        <a-input-password
          v-model:value="form.password"
          :placeholder="user ? t('users.resetPasswordPlaceholder') : t('users.passwordPlaceholder')"
        />
      </a-form-item>
      <a-alert v-if="user?.email?.includes('*') || user?.phone?.includes('*')" type="warning" show-icon :message="t('systemUi.maskedContact')" />
      <a-form-item :label="t('users.email')" name="email">
        <a-input v-model:value="form.email" :placeholder="t('users.optional')" />
      </a-form-item>
      <a-form-item :label="t('users.phone')" name="phone">
        <a-input v-model:value="form.phone" :placeholder="t('users.optional')" />
      </a-form-item>
      <a-form-item v-if="!user" :label="t('users.firstLogin')">
        <a-checkbox v-model:checked="form.mustChangePassword">{{ t('users.mustChangePassword') }}</a-checkbox>
      </a-form-item>
      <a-form-item :label="t('users.dept')" name="deptId">
        <a-alert v-if="departments.isError.value" type="warning" :message="t('systemUi.deptsFailed')">
          <template #action><a-button @click="departments.refetch()">{{ t('common.refresh') }}</a-button></template>
        </a-alert>
        <a-select show-search option-filter-prop="label" :loading="departments.isFetching.value"
          v-model:value="form.deptId"
          :options="deptOptions"
          :placeholder="t('users.deptPlaceholder')"
          allow-clear
        />
      </a-form-item>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 新建用户弹窗
//
// 打开时加载部门树；提交成功后 emit('saved') 让父页面刷新列表。
// =============================================================================

import { useQuery } from '@tanstack/vue-query';
import { computed, reactive, ref, watch } from 'vue';
import { message, Modal } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import type { FormInstance } from 'ant-design-vue';
import { ApiError, http } from '../../api/client';
import { flattenDepts } from './types';
import type { DeptNode, UserVo } from './types';

const props = defineProps<{ open: boolean; user?: UserVo | null }>();
const emit = defineEmits<{
  (e: 'update:open', v: boolean): void;
  (e: 'saved'): void;
}>();

const { t } = useI18n();
const submitting = ref(false);
const formRef = ref<FormInstance>();
const departments = useQuery({
  queryKey: ['depts'], enabled: computed(() => props.open),
  queryFn: ({ signal }) => http.get<DeptNode[]>('/api/system/depts', signal),
});
const deptOptions = computed(() => flattenDepts(departments.data.value ?? []));

const form = reactive({
  username: '',
  displayName: '',
  password: '',
  email: '',
  phone: '',
  deptId: undefined as string | undefined,
  mustChangePassword: true,
});

const rules = computed(() => ({
  username: [{ required: true, min: 3, max: 64, message: t('users.usernameRule') }],
  displayName: [{ required: true, message: t('users.displayNameRequired') }],
  password: props.user ? [] : [{ required: true, min: 10, message: t('users.passwordRule') }],
  phone: [{ pattern: /^(\+?86)?1[3-9]\d{9}$/, message: t('users.phoneRule') }],
}));

function reset(): void {
  form.username = props.user?.username ?? '';
  form.displayName = props.user?.displayName ?? '';
  form.password = '';
  form.email = props.user?.email && !props.user.email.includes('*') ? props.user.email : '';
  form.phone = props.user?.phone && !props.user.phone.includes('*') ? props.user.phone : '';
  form.deptId = props.user?.deptId ?? undefined;
  form.mustChangePassword = true;
}

// 校验期间同步锁定，资料成功而密码失败时明确告知用户部分结果。
async function submit(): Promise<void> {
  if (submitting.value || !formRef.value) return;
  submitting.value = true;
  try {
    await formRef.value.validate();
  } catch {
    submitting.value = false;
    return;
  }
  // 现有 PUT 契约将空值写成 null，脱敏字段也不能当作“不变”静默提交。
  const cleared = (['email', 'phone'] as const).filter(key => props.user?.[key] && !form[key].trim());
  if (cleared.length) {
    Modal.confirm({
      title: t('systemUi.clearContact', { fields: cleared.map(key => t('users.' + key)).join(' / ') }),
      okType: 'danger', okText: t('common.confirm'), cancelText: t('common.cancel'),
      onOk: save, onCancel: () => { submitting.value = false; },
    });
    return;
  }
  await save();
}

/** 校验和清空确认都通过后，再按资料、密码两步保存。 */
async function save() {
  let profileSaved = false;
  try {
    if (props.user) {
      await http.put<UserVo>(`/api/system/users/${props.user.id}`, {
        displayName: form.displayName.trim(),
        email: form.email.trim() || null,
        phone: form.phone.trim() || null,
        deptId: form.deptId ?? null,
      });
      profileSaved = true;
      if (form.password.trim()) {
        await http.post(`/api/system/users/${props.user.id}/reset-password`, {
          password: form.password,
        });
      }
    } else {
      await http.post<UserVo>('/api/system/users', {
        username: form.username.trim(),
        displayName: form.displayName.trim(),
        password: form.password,
        email: form.email.trim() || null,
        phone: form.phone.trim() || null,
        deptId: form.deptId ?? null,
        mustChangePassword: form.mustChangePassword,
      });
    }
    message.success(t(props.user ? 'systemUi.userEdited' : 'users.created'));
    emit('update:open', false);
    emit('saved');
  } catch (error) {
    if (profileSaved) {
      emit('saved');
      message.warning(t('systemUi.userPartial'));
    } else message.error(error instanceof ApiError ? error.message : t('users.createFailed'));
  } finally {
    submitting.value = false;
  }
}

watch(
  () => props.open,
  (open) => {
    if (open) {
      reset();
      formRef.value?.clearValidate();
    } else form.password = '';
  },
  { immediate: true },
);
</script>
