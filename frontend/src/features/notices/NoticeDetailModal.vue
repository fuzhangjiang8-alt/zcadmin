<template>
  <a-modal v-model:open="open" :title="notice?.title" :footer="null">
    <div class="notice-body">{{ notice?.content }}</div>
  </a-modal>
</template>

<script setup lang="ts">
// =============================================================================
// 通知详情弹窗
//
// 职责：展示正文（纯文本，禁止 v-html），打开时顺带把当前用户标记为已读。
// 边界：已读失败不影响阅读，只是下一次未读数可能仍然包含它。
// =============================================================================

import { computed, watch } from 'vue';
import { useQueryClient } from '@tanstack/vue-query';
import { http } from '../../api/client';

/** 详情弹窗只需要这几个字段，父级的列表类型可直接传入。 */
interface NoticeLike {
  id: string;
  title: string;
  content: string;
  isRead: boolean;
}

const props = defineProps<{ open: boolean; notice: NoticeLike | null }>();
const emit = defineEmits<{ (event: 'update:open', value: boolean): void }>();

const queryClient = useQueryClient();

const open = computed({
  get: () => props.open,
  set: (value: boolean) => emit('update:open', value),
});

watch(
  () => props.open,
  async (visible) => {
    if (!visible || !props.notice || props.notice.isRead) return;
    try {
      await http.post(`/api/system/notices/${props.notice.id}/read`);
      await queryClient.invalidateQueries({ queryKey: ['notices'] });
    } catch {
      // 标记已读失败不影响查看正文
    }
  },
);
</script>

<style scoped>
.notice-body {
  white-space: pre-wrap;
  color: var(--ad-color-text);
}
</style>
