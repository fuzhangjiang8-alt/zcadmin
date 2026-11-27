<template>
  <a-modal v-model:open="open" :title="t('roles.deptsTitle')" :confirm-loading="saving" @ok="save">
    <a-checkbox-group v-model:value="checkedDeptIds" :options="deptOptions" class="dept-group" />
    <div class="hint">{{ t('roles.deptsHint') }}</div>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 角色部门授权弹窗
//
// 职责：打开时加载部门树与该角色已授权部门，保存时整体覆盖。
// 边界：不改角色本身与权限点；保存后不触发列表刷新（部门授权不影响列表列）。
//
// 为什么独立成组件：加载/保存/树拍平这坨逻辑与「角色列表」无关，
//   留在 views/RolesView.vue 会顶破 300 行上限（arch-check 会拦）。
// =============================================================================

import { computed, ref, watch } from 'vue';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import type { DeptNode, RoleVo } from './types';

const props = defineProps<{ open: boolean; role: RoleVo | null }>();
const emit = defineEmits<{ (event: 'update:open', value: boolean): void }>();

const { t } = useI18n();

const open = computed({
  get: () => props.open,
  set: (value: boolean) => emit('update:open', value),
});

const checkedDeptIds = ref<string[]>([]);
const saving = ref(false);
const deptFlat = ref<{ id: string; name: string }[]>([]);
const deptOptions = computed(() => deptFlat.value.map((d) => ({ label: d.name, value: d.id })));

function flatten(nodes: DeptNode[], out: { id: string; name: string }[] = []) {
  for (const node of nodes) {
    out.push({ id: node.id, name: node.name });
    flatten(node.children ?? [], out);
  }
  return out;
}

/** 部门树只加载一次；同一会话内部门变动极少，避免每次开窗重复请求。 */
async function loadDepts(): Promise<void> {
  if (deptFlat.value.length > 0) return;
  const tree = await http.get<DeptNode[]>('/api/system/depts');
  deptFlat.value = flatten(tree);
}

watch(
  () => props.open,
  async (visible) => {
    if (!visible || !props.role) return;
    try {
      await loadDepts();
      checkedDeptIds.value = await http.get<string[]>(`/api/system/roles/${props.role.id}/depts`);
    } catch (error) {
      message.error(error instanceof ApiError ? error.message : t('roles.loadDeptsFailed'));
      open.value = false;
    }
  },
);

async function save(): Promise<void> {
  if (!props.role) return;
  saving.value = true;
  try {
    await http.put<string[]>(`/api/system/roles/${props.role.id}/depts`, {
      deptIds: checkedDeptIds.value,
    });
    message.success(t('roles.saved'));
    open.value = false;
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('roles.saveFailed'));
  } finally {
    saving.value = false;
  }
}
</script>

<style scoped>
.dept-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
  max-height: 320px;
  overflow-y: auto;
}
.hint {
  margin-top: 8px;
  color: var(--ad-color-text-secondary);
  font-size: 12px;
}
</style>
