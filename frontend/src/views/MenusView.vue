<template>
  <div class="page">
    <PageCard :title="t('menus.title')" :description="t('pages.menus')">
      <template #filters>
        <a-input-search
          v-model:value="keyword"
          :placeholder="t('menus.searchPlaceholder')"
          allow-clear
          style="width: 260px"
        />
        <a-tag color="blue">
          {{ keyword.trim() ? t('menus.matchCount', { matched: matchedCount, total: rows.length }) : t('menus.totalCount', { n: rows.length }) }}
        </a-tag>
        <span v-if="keyword.trim()" v-perm="PERMS.MENU_EDIT">{{ t('systemUi.sortPaused') }}</span>
        <a-button size="small" @click="expandAll">{{ t('common.expandAll') }}</a-button>
        <a-button size="small" @click="collapseAll">{{ t('common.collapseAll') }}</a-button>
        <SystemListTools :state="tools" :columns="columns" :loading="loading" :failed="query.isError.value"
          :stale="!!query.data.value" @refresh="query.refetch()" />
      </template>
      <template #actions>
        <a-button v-perm="PERMS.MENU_ADD" type="primary" @click="openCreate(null)">
          {{ t('menus.new') }}
        </a-button>
      </template>

      <a-alert
        type="info"
        show-icon
        :message="t('menus.info')"
        style="margin-bottom: 16px"
      />

      <a-table v-bind="TABLE_PROPS"
        :columns="columns.filter(col => !tools.hidden.includes(col.key))" :size="tools.compact ? 'small' : 'middle'"
        :data-source="filteredTree"
        :loading="loading || movingId !== null"
        row-key="id"
        :pagination="false"
        :expanded-row-keys="effectiveExpandedKeys"
        @expanded-rows-change="onExpandedChange"
      >
        <template #emptyText>
          <span v-if="!loading && !query.isError.value">{{ t(tools.filtered ? 'systemUi.notFound' : 'systemUi.noData') }}</span>
        </template>
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'title'">
            <span class="menu-title">
              <component :is="resolveMenuIcon(record.icon, record.path)" class="menu-icon" />
              <span>
                <span v-for="(part, idx) in highlightParts(record.title, keyword)" :key="idx" :class="{ hit: part.hit }">{{ part.text }}</span>
              </span>
            </span>
          </template>
          <template v-else-if="column.key === 'path'">
            <span><span v-for="(part, idx) in highlightParts(record.path, keyword)" :key="idx" :class="{ hit: part.hit }">{{ part.text }}</span></span>
          </template>
          <template v-else-if="column.key === 'perm'">
            <code v-if="record.perm"><span v-for="(part, idx) in highlightParts(record.perm, keyword)" :key="idx" :class="{ hit: part.hit }">{{ part.text }}</span></code>
            <span v-else class="muted">{{ t('menus.permPublic') }}</span>
          </template>
          <template v-else-if="column.key === 'sort'">
            <span class="sort-cell">
              <span class="sort-value">{{ record.sort }}</span>
              <a-tooltip :title="t('menus.moveUp')">
                <a-button v-perm="PERMS.MENU_EDIT" type="text" size="small" :disabled="!!keyword.trim() || movingId !== null || isFirst(record)" @click="moveMenu(record, -1)">
                  <template #icon><ArrowUpOutlined /></template>
                </a-button>
              </a-tooltip>
              <a-tooltip :title="t('menus.moveDown')">
                <a-button v-perm="PERMS.MENU_EDIT" type="text" size="small" :disabled="!!keyword.trim() || movingId !== null || isLast(record)" @click="moveMenu(record, 1)">
                  <template #icon><ArrowDownOutlined /></template>
                </a-button>
              </a-tooltip>
            </span>
          </template>
          <template v-else-if="column.key === 'visible'">
            <a-switch
              v-if="canEdit"
              :checked="record.visible"
              :loading="togglingId === record.id"
              :disabled="togglingId !== null || movingId !== null"
              :checked-children="t('menus.visible')"
              :un-checked-children="t('menus.hidden')"
              size="small"
              @change="toggleVisible(record)"
            />
            <a-tag v-else :color="record.visible ? 'green' : 'default'">
              {{ record.visible ? t('menus.visible') : t('menus.hidden') }}
            </a-tag>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button v-perm="PERMS.MENU_ADD" type="link" size="small" @click="openCreate(record)">
                {{ t('menus.addChild') }}
              </a-button>
              <a-button v-perm="PERMS.MENU_EDIT" type="link" size="small" @click="openEdit(record)">
                {{ t('menus.edit') }}
              </a-button>
              <a-tooltip v-if="record.children.length > 0" :title="t('menus.deleteHasChildren')">
                <a-button v-perm="PERMS.MENU_DELETE" type="link" size="small" danger disabled>
                  {{ t('menus.delete') }}
                </a-button>
              </a-tooltip>
              <a-popconfirm v-else :title="t('menus.deleteConfirmNamed', { title: record.title })" @confirm="onDelete(record)">
                <a-button v-perm="PERMS.MENU_DELETE" type="link" size="small" danger>
                  {{ t('menus.delete') }}
                </a-button>
              </a-popconfirm>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>

    <MenuEditModal
      v-model:open="editOpen"
      :editing="editing"
      :parent-id="parentId"
      :rows="rows"
      :tree="tree"
      @saved="onSaved"
    />
  </div>
</template>

<script setup lang="ts">
import SystemListTools from '../features/system/SystemListTools.vue';
import { useSystemList } from '../features/system/useSystemList';
import { useCreateEntry } from '../features/system/createEntry';
import { refreshMenus } from '../features/menus/queries';
import { PERMS } from '../permissions';
// =============================================================================
// 菜单管理
//
// 后端返回平铺列表，前端组树。父菜单被隐藏时子菜单也不会出现在侧边栏，
// 但管理页仍能看到（否则无法恢复）。
// 交互：树形搜索/展开收起、行内显隐开关、带层级与禁用校验的上级菜单选择、
//       权限点与图标候选输入，新建/编辑表单在 features/menus/MenuEditModal.vue。
// =============================================================================

import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ArrowDownOutlined, ArrowUpOutlined } from '@ant-design/icons-vue';
import { ApiError, http } from '../api/client';
import { hasPerm } from '../stores/session';
import PageCard from '../components/layout/PageCard.vue';
import { resolveMenuIcon } from '../components/layout/menu-icons';
import { TABLE_PROPS } from '../components/layout/table';
import { useTreeFilter } from '../composables/useTreeFilter';
import { highlightParts } from '../utils/search-highlight';
import { useMenuMove } from '../features/menus/useMenuMove';
import MenuEditModal from '../features/menus/MenuEditModal.vue';
import type { MenuNode, MenuRow } from '../features/menus/types';

const { t } = useI18n();
const queryClient = useQueryClient();

const { tools, keyword } = useSystemList('Menus');
const query = useQuery({
  queryKey: ['menus-all'],
  queryFn: ({ signal }) => http.get<MenuRow[]>('/api/system/menus/all', signal),
});
const rows = computed(() => query.data.value ?? []);
const loading = computed(() => query.isFetching.value);
const canEdit = computed(() => hasPerm(PERMS.MENU_EDIT));

const columns = computed(() => [
  { title: t('menus.colTitle'), dataIndex: 'title', key: 'title' },
  { title: t('menus.colPath'), dataIndex: 'path', key: 'path' },
  { title: t('menus.colPerm'), dataIndex: 'perm', key: 'perm', width: 220 },
  { title: t('menus.colSort'), dataIndex: 'sort', key: 'sort', width: 130 },
  { title: t('menus.colStatus'), dataIndex: 'visible', key: 'visible', width: 110 },
  { title: t('menus.colActions'), key: 'actions', width: 240, fixed: 'right' as const },
]);

/** 平铺 → 树（按后端 sort,id 顺序保持同级排序）。 */
const tree = computed<MenuNode[]>(() => {
  const map = new Map<string, MenuNode>();
  rows.value.forEach((r) => map.set(r.id, { ...r, children: [] }));
  const roots: MenuNode[] = [];
  map.forEach((node) => {
    if (node.parentId && map.has(node.parentId)) {
      map.get(node.parentId)!.children.push(node);
    } else {
      roots.push(node);
    }
  });
  return roots;
});

// 树形筛选与展开状态（标题 / 路径 / 权限点匹配，搜索时自动展开命中路径）。
const { filtered: filteredTree, effectiveExpandedKeys, expandAll, collapseAll, onExpandedChange } =
  useTreeFilter(tree, (node, kw) =>
    [node.title, node.path, node.perm ?? ''].some((text) => text.toLowerCase().includes(kw)), keyword);

const { movingId, isFirst, isLast, moveMenu } = useMenuMove(tree);

/** 统计树节点总数（搜索时用于展示匹配条数）。 */
function countNodes(nodes: MenuNode[]): number {
  return nodes.reduce((sum, node) => sum + 1 + countNodes(node.children), 0);
}
const matchedCount = computed(() => countNodes(filteredTree.value));

const editOpen = ref(false);
const editing = ref<MenuRow | null>(null);
const parentId = ref<string | null>(null);

function openCreate(parent: MenuNode | null): void {
  editing.value = null;
  parentId.value = parent?.id ?? null;
  editOpen.value = true;
}

function openEdit(row: MenuRow): void {
  editing.value = row;
  parentId.value = null;
  editOpen.value = true;
}

function onSaved(): void {
  expandAll();
}

// 显隐只提交目标值；不能把整行的旧配置写回。
const togglingId = ref<string | null>(null);
async function toggleVisible(row: MenuRow): Promise<void> {
  togglingId.value = row.id;
  try {
    await http.put<boolean>(`/api/system/menus/${row.id}/visibility`, {
      visible: !row.visible,
    });
    message.success(t('menus.saved'));
    await refreshMenus(queryClient);
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('menus.saveFailed'));
  } finally {
    togglingId.value = null;
  }
}

const deleteMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/system/menus/${id}`),
  onSuccess: () => {
    message.success(t('menus.deleted'));
    void refreshMenus(queryClient);
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('menus.deleteFailed'));
  },
});

function onDelete(row: MenuRow): void {
  deleteMutation.mutate(row.id);
}
useCreateEntry('/system/menus', () => openCreate(null));
</script>

<style scoped>
.menu-title {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}
.menu-icon {
  color: var(--ad-color-text-secondary);
}
.hit {
  padding: 0 1px;
  border-radius: 2px;
  background: #fde68a;
  color: inherit;
}
.sort-cell {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}
.sort-value {
  min-width: 24px;
  color: var(--ad-color-text-secondary);
}
.muted {
  color: var(--ad-color-text-tertiary);
}
</style>
