<template>
  <a-modal :open="open" :title="t('users.rolesTitle', { name: user?.username ?? '' })" :footer="null"
    :mask-closable="false" :closable="!saving" :keyboard="!saving" @cancel="emit('update:open', false)">
    <a-alert v-if="query.isError.value" type="warning" :message="t('users.rolesLoadFailed')">
      <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="query.isLoading.value" active />
    <AssignmentPicker v-if="open && user && query.data.value" :key="user.id" :endpoint="'/api/system/users/' + user.id + '/roles'"
      :options="options" :empty-text="t('users.noRoles')" :success="t('users.rolesSaved')"
      @saving="saving = $event" @close="emit('update:open', false)" />
  </a-modal>
</template>

<script setup lang="ts">
// 用户角色分配复用角色查询缓存，当前用户绑定在弹窗打开时重新获取。
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';
import AssignmentPicker from '../system/AssignmentPicker.vue';
import type { RoleVo, UserVo } from './types';
const props = defineProps<{ open: boolean; user: UserVo | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const { t } = useI18n();
const saving = ref(false);
const query = useQuery({
  queryKey: ['roles', ''],
  queryFn: ({ signal }) => http.get<RoleVo[]>('/api/system/roles', signal),
  enabled: computed(() => props.open),
});
const options = computed(() => query.data.value ?? []);
</script>
