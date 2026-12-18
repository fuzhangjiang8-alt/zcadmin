<template>
  <a-drawer :open="open" :title="t('roles.grantTitle', { name: role?.name ?? '' })" width="min(520px, 100vw)"
    :mask-closable="false" :closable="!saving" :keyboard="!saving" @close="close">
    <a-alert type="info" show-icon :message="t('roles.grantHint')" style="margin-bottom: 16px" />
    <AssignmentPicker v-if="open && role" :key="role.id" :endpoint="'/api/system/roles/' + role.id + '/permissions'"
      :options="options" :empty-text="t('systemUi.noData')" :success="t('roles.grantSaved')"
      @saving="saving = $event" @close="emit('update:open', false)" />
  </a-drawer>
</template>

<script setup lang="ts">
// 角色授权只提供未废弃候选项，已有绑定由选择器独立维护，跨分组搜索不影响选择。
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import AssignmentPicker from '../system/AssignmentPicker.vue';
import type { PermissionVo, RoleVo } from './types';
const props = defineProps<{ open: boolean; role: RoleVo | null; permissions: PermissionVo[] }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const { t } = useI18n();
const saving = ref(false);
const options = computed(() => props.permissions.filter(p => !p.deprecated));
function close() {
  if (!saving.value) emit('update:open', false);
}
</script>
