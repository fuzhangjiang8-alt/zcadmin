<template>
  <a-modal
    :open="open"
    :title="t('roles.scopeTitle')"
    :footer="null"
    width="640px"
    @update:open="emit('update:open', $event)"
  >
    <a-alert v-if="needsDept && !allowed" type="info" :message="t('systemUi.needDeptRead')" />
    <a-alert v-if="query.isError.value" type="warning" :message="t('systemUi.deptsFailed')">
      <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-select v-if="needsDept && allowed" show-search option-filter-prop="label" :loading="query.isFetching.value"
      v-model:value="sampleDeptId"
      :options="deptOptions"
      :placeholder="t('roles.scopeDeptPlaceholder')"
      allow-clear
      style="width: 100%; margin-bottom: 16px"
    />
    <a-alert v-if="isError" type="warning" :message="t(preview ? 'common.staleData' : 'roles.previewFailed')">
      <template #action><a-button :loading="loading" @click="refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-spin :spinning="loading">
      <a-descriptions :column="2" size="small" bordered>
        <a-descriptions-item :label="t('roles.descRole')">{{ role?.name }}</a-descriptions-item>
        <a-descriptions-item :label="t('roles.descScope')">{{ scopeText(role?.dataScope ?? '', t) }}</a-descriptions-item>
        <a-descriptions-item :label="t('roles.descDescription')" :span="2">
          {{ preview?.description ?? '—' }}
        </a-descriptions-item>
        <a-descriptions-item :label="t('roles.descVisibleDepts')">
          {{ preview?.visibleDeptIds.length ?? '—' }}
        </a-descriptions-item>
        <a-descriptions-item :label="t('roles.descUsers')">{{ preview?.userCount ?? '—' }}</a-descriptions-item>
      </a-descriptions>
      <div v-if="visibleDeptNames.length > 0" class="scope-depts">
        <a-tag v-for="dept in visibleDeptNames" :key="dept.id" color="blue">{{ dept.name }}</a-tag>
      </div>
    </a-spin>
  </a-modal>
</template>

<script setup lang="ts">
// 仅本部门和本部门及下级需要示例部门。其余范围直接预览，数据由后端计算。
import { computed, ref, watch } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import { useRoleDepartments } from './useRoleDepartments';
import { scopeText, type RoleVo, type ScopePreview } from './types';

const props = defineProps<{ open: boolean; role: RoleVo | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();
const { t } = useI18n();
const sampleDeptId = ref<string>();
const needsDept = computed(() => ['dept', 'dept_and_child'].includes(props.role?.dataScope ?? ''));
const { allowed, query, options } = useRoleDepartments(() => props.open && props.role?.dataScope !== 'self');
const deptOptions = computed(() => options.value.map(d => ({ label: d.name, value: d.id })));
watch([() => props.open, () => props.role?.id], () => { sampleDeptId.value = undefined; });
// 切换角色或部门时不展示上次结果；关闭后弃用已算出的可见范围。
const { data: preview, isFetching: loading, isError, refetch } = useQuery({
  queryKey: computed(() => ['role-scope', props.role?.id, sampleDeptId.value] as const),
  enabled: computed(() => props.open && !!props.role && (!needsDept.value || (allowed.value && !!sampleDeptId.value))),
  staleTime: 0, gcTime: 0,
  queryFn: ({ queryKey: [, roleId, deptId], signal }) => {
    const suffix = deptId ? '?deptId=' + encodeURIComponent(deptId) : '';
    return http.get<ScopePreview>('/api/system/roles/' + roleId + '/scope-preview' + suffix, signal);
  },
});
const visibleDeptNames = computed(() => {
  const ids = new Set(preview.value?.visibleDeptIds);
  return options.value.filter(d => ids.has(d.id));
});
</script>

<style scoped>
.scope-depts {
  margin-top: 12px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
</style>
