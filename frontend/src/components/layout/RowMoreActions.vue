<template>
  <a-dropdown v-if="visible.length > 0" :trigger="['click']" placement="bottomRight">
    <a-button type="link" size="small" class="row-more">
      {{ text }}<DownOutlined class="row-more-caret" />
    </a-button>
    <template #overlay>
      <a-menu class="row-more-menu" @click="onSelect">
        <a-menu-item v-for="item in visible" :key="item.key" :disabled="item.disabled">
          {{ item.label }}
        </a-menu-item>
      </a-menu>
    </template>
  </a-dropdown>
</template>

<script setup lang="ts">
// =============================================================================
// 表格行内的「更多」下拉
//
// 为什么要它：角色/租户/用户等页面的操作列一行堆 5~6 个 link 按钮，
// 一屏扫不完、列被撑宽、误点风险高。这里把中低频操作收进下拉，
// 主操作（编辑/详情）与危险操作（删除/停用）仍留在行内可见。
//
// 边界：不做二次确认——危险操作必须由页面继续用 popconfirm/Modal 自己确认，
//       不要为了收纳把确认步骤省掉。
// 关键约束：权限在这里按当前身份过滤（`hasPerm` 读的是响应式 currentUser），
//          而不是用 v-perm 指令——指令只能作用于挂在 DOM 上的元素，菜单项不适用。
// =============================================================================

import { computed } from 'vue';
import { DownOutlined } from '@ant-design/icons-vue';
import { useSession } from '../../stores/session';
import type { RowAction } from './table';

const props = defineProps<{
  /** 候选项；组件会按当前身份过滤掉没权限的项。 */
  items: RowAction[];
  /** 触发文案，由页面传 i18n 结果（如「更多」）。 */
  text: string;
}>();

const emit = defineEmits<{ (event: 'select', key: string): void }>();

const { hasPerm } = useSession();

const visible = computed(() => props.items.filter((item) => !item.perm || hasPerm(item.perm)));

function onSelect({ key }: { key: string }): void {
  emit('select', key);
}
</script>

<style scoped>
.row-more {
  padding-inline: 0;
}
.row-more-caret {
  margin-inline-start: 2px;
  font-size: 10px;
}
.row-more-menu {
  min-width: 132px;
}
</style>
