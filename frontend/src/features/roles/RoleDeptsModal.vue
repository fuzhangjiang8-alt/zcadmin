<template>
  <a-modal :open="open" :title="t('roles.deptsTitle') + ' · ' + role?.name" :footer="null" :mask-closable="false"
    :closable="!saving" :keyboard="!saving" @cancel="emit('update:open', false)">
    <p>{{ t('roles.deptsHint') }}</p>
    <a-alert v-if="query.isError.value" type="warning" :message="t('roles.loadDeptsFailed')">
      <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="query.isLoading.value" active />
    <AssignmentPicker v-if="open && role && allowed && query.data.value" :key="role.id" :endpoint="'/api/system/roles/' + role.id + '/depts'"
      id-field="deptIds" :options="options" :empty-text="t('systemUi.noData')" :success="t('roles.saved')"
      @saving="saving = $event" @close="emit('update:open', false)" />
  </a-modal>
</template>

<script setup lang="ts">
// 只保存角色指定部门，不修改角色的数据范围类型；全量覆盖前必须读取该角色的当前绑定。
import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import AssignmentPicker from '../system/AssignmentPicker.vue';
import { useRoleDepartments } from './useRoleDepartments';
import type { RoleVo } from './types';
const props = defineProps<{ open: boolean; role: RoleVo | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const { t } = useI18n();
const saving = ref(false);
const { allowed, query, options } = useRoleDepartments(() => props.open);
</script>
