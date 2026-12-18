<template>
  <a-modal
    v-model:open="open"
    :title="editing ? t('menus.editTitle') : t('menus.newTitle')"
    :confirm-loading="submitting"
    width="620px"
    @ok="submit"
  >
    <a-form ref="formRef" :model="form" :rules="rules" layout="vertical">
      <a-form-item :label="t('menus.parent')" name="parentId">
        <a-select
          v-model:value="form.parentId"
          allow-clear
          :placeholder="t('menus.rootOption')"
          :options="parentOptions"
        />
      </a-form-item>
      <a-form-item :label="t('menus.titleLabel')" name="title">
        <a-input v-model:value="form.title" :placeholder="t('menus.titlePlaceholder')" />
      </a-form-item>
      <a-form-item :label="t('menus.path')" name="path">
        <a-input v-model:value="form.path" :placeholder="pathPlaceholder" />
      </a-form-item>
      <a-form-item :label="t('menus.perm')" name="perm">
        <a-auto-complete
          v-model:value="form.perm"
          :options="permOptions"
          :filter-option="false"
          :placeholder="t('menus.permPlaceholder')"
          allow-clear
        />
        <div v-if="permHint" class="field-hint">{{ t('menus.permHint', { name: permHint }) }}</div>
      </a-form-item>
      <a-form-item :label="t('menus.icon')" name="icon">
        <div class="icon-field">
          <component :is="iconPreview" class="icon-preview" />
          <a-auto-complete
            v-model:value="form.icon"
            :options="iconOptions"
            :filter-option="false"
            :placeholder="t('menus.iconPlaceholder')"
            allow-clear
          >
            <template #option="option">
              <span class="icon-option">
                <component :is="menuIconComponent(String(option.value))" />
                <span>{{ option.value }}</span>
              </span>
            </template>
          </a-auto-complete>
        </div>
      </a-form-item>
      <a-row :gutter="16">
        <a-col :span="12">
          <a-form-item :label="t('menus.sort')" name="sort">
            <a-input-number v-model:value="form.sort" :min="0" :max="9999" style="width: 100%" />
          </a-form-item>
        </a-col>
        <a-col :span="12">
          <a-form-item :label="t('menus.visibleLabel')" name="visible">
            <a-switch v-model:checked="form.visible" />
          </a-form-item>
        </a-col>
      </a-row>
    </a-form>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 菜单新建 / 编辑弹窗
//
// 交互要点：
//   - 上级菜单按层级缩进展示，编辑时禁用自身与后代，避免提交后才报「不能移到子菜单下」；
//   - 权限点与图标支持从既有候选搜索选择，也允许手工输入自定义值；
//   - 新建时默认排序取同级末尾，路径占位按父路径提示。
// =============================================================================

import { refreshMenus } from './queries';
import { computed, reactive, ref, watch } from 'vue';
import { useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import type { FormInstance } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import {
  MENU_ICON_KEYS,
  menuIconComponent,
  resolveMenuIcon,
} from '../../components/layout/menu-icons';
import type { MenuNode, MenuRow } from './types';

interface PermissionOption {
  code: string;
  name: string;
}

const props = defineProps<{
  open: boolean;
  editing: MenuRow | null;
  parentId: string | null;
  rows: MenuRow[];
  tree: MenuNode[];
}>();
const emit = defineEmits<{ 'update:open': [value: boolean]; saved: [] }>();
const { t } = useI18n();
const queryClient = useQueryClient();
const open = computed({ get: () => props.open, set: (value) => emit('update:open', value) });

const submitting = ref(false);
const formRef = ref<FormInstance>();
const form = reactive({
  parentId: null as string | null,
  title: '',
  path: '',
  perm: '',
  icon: '',
  sort: 0,
  visible: true,
});
const rules = {
  title: [{ required: true, max: 64, message: t('menus.titleRule') }],
  path: [
    { required: true, message: t('menus.pathRequired') },
    { pattern: /^\//, message: t('menus.pathSlash') },
  ],
};

/** 同级末尾的默认排序值。 */
function nextSort(parentId: string | null): number {
  return (
    props.rows
      .filter((row) => (row.parentId ?? null) === parentId)
      .reduce((max, row) => Math.max(max, row.sort), 0) + 1
  );
}

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) return;
    const row = props.editing;
    if (row) {
      Object.assign(form, {
        parentId: row.parentId,
        title: row.title,
        path: row.path,
        perm: row.perm ?? '',
        icon: row.icon ?? '',
        sort: row.sort,
        visible: row.visible,
      });
    } else {
      Object.assign(form, {
        parentId: props.parentId,
        title: '',
        path: '',
        perm: '',
        icon: '',
        sort: nextSort(props.parentId),
        visible: true,
      });
    }
  },
  { immediate: true },
);

/** 递归查找树节点。 */
function findNode(nodes: MenuNode[], id: string): MenuNode | null {
  for (const node of nodes) {
    if (node.id === id) return node;
    const hit = findNode(node.children, id);
    if (hit) return hit;
  }
  return null;
}

/** 收集节点全部后代 id。 */
function descendantIds(node: MenuNode): string[] {
  return node.children.flatMap((child) => [child.id, ...descendantIds(child)]);
}

const parentOptions = computed(() => {
  const blocked = new Set<string>();
  if (props.editing) {
    blocked.add(props.editing.id);
    const node = findNode(props.tree, props.editing.id);
    if (node) for (const id of descendantIds(node)) blocked.add(id);
  }
  const options: { label: string; value: string; disabled: boolean }[] = [];
  const walk = (nodes: MenuNode[], depth: number): void => {
    for (const node of nodes) {
      options.push({
        label: `${'\u3000'.repeat(depth)}${depth > 0 ? '└ ' : ''}${node.title}`,
        value: node.id,
        disabled: blocked.has(node.id),
      });
      walk(node.children, depth + 1);
    }
  };
  walk(props.tree, 0);
  return options;
});

const pathPlaceholder = computed(() => {
  const parent = props.rows.find((row) => row.id === form.parentId);
  if (!parent) return '/crm/customers';
  return parent.path === '/' ? '/new-page' : `${parent.path}/new-page`;
});

// 权限点候选来自既有权限接口；无角色查询权限时退化为自由输入，不报错。
const permissionsQuery = useQuery({
  queryKey: ['menu-permission-options'],
  queryFn: ({ signal }) => http.get<PermissionOption[]>('/api/system/permissions', signal),
  enabled: computed(() => props.open && hasPerm(PERMS.ROLE_LIST)),
  staleTime: 5 * 60_000,
});
const permOptions = computed(() => {
  const kw = form.perm.trim().toLowerCase();
  return (permissionsQuery.data.value ?? [])
    .filter((p) => !kw || p.code.toLowerCase().includes(kw) || p.name.toLowerCase().includes(kw))
    .slice(0, 50)
    .map((p) => ({ value: p.code, label: `${p.code} · ${p.name}` }));
});

const iconOptions = computed(() => {
  const kw = form.icon.trim().toLowerCase();
  return MENU_ICON_KEYS.filter((key) => !kw || key.includes(kw)).map((key) => ({ value: key }));
});

const permHint = computed(
  () => permissionsQuery.data.value?.find((p) => p.code === form.perm.trim())?.name ?? '',
);
const iconPreview = computed(() => resolveMenuIcon(form.icon.trim() || null, form.path.trim() || '/'));

async function submit(): Promise<void> {
  try {
    await formRef.value?.validate();
  } catch {
    return;
  }
  submitting.value = true;
  const payload = {
    parentId: form.parentId,
    title: form.title.trim(),
    path: form.path.trim(),
    perm: form.perm.trim() || null,
    icon: form.icon.trim() || null,
    sort: form.sort,
    visible: form.visible,
  };
  try {
    if (props.editing) {
      await http.put<MenuRow>(`/api/system/menus/${props.editing.id}`, payload);
    } else {
      await http.post<MenuRow>('/api/system/menus', payload);
    }
    message.success(t('menus.saved'));
    open.value = false;
    emit('saved');
    void refreshMenus(queryClient);
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('menus.saveFailed'));
  } finally {
    submitting.value = false;
  }
}
</script>

<style scoped>
.icon-option {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}
.icon-field {
  display: flex;
  align-items: center;
  gap: 10px;
}
.icon-field :deep(.ant-select) {
  flex: 1;
}
.icon-preview {
  font-size: 18px;
  color: var(--ad-color-primary);
}
.field-hint {
  margin-top: 4px;
  font-size: 12px;
  color: var(--ad-color-text-secondary);
}
</style>
