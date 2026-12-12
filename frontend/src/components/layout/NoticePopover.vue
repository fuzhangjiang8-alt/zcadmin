<template>
  <a-popover
    v-model:open="open"
    trigger="click"
    placement="bottomRight"
    @open-change="onOpen"
  >
    <template #content>
      <div class="notice-panel">
        <div class="notice-head">
          <span>{{ t('layout.notice') }}</span>
          <a-button type="link" size="small" @click="readAll">{{ t('layout.readAll') }}</a-button>
        </div>
        <a-spin :spinning="loading">
          <a-empty v-if="notices.length === 0" :description="t('layout.noNotice')" />
          <div
            v-for="n in notices"
            :key="n.id"
            class="notice-item"
            :class="{ unread: !n.isRead }"
            @click="readOne(n)"
          >
            <div class="notice-title">{{ n.title }}</div>
            <div class="notice-content">{{ n.content }}</div>
            <div class="notice-time">{{ formatDateTime(n.publishedAt) }}</div>
          </div>
        </a-spin>
      </div>
    </template>
    <a-badge :count="unread" :overflow-count="99">
      <a-button type="link">{{ t('layout.notice') }}</a-button>
    </a-badge>
  </a-popover>
</template>

<script setup lang="ts">
// =============================================================================
// 站内通知气泡
//
// 未读数走 vue-query 轮询（30 秒）；列表打开时才请求。已读写入成功后同时
// 失效气泡列表、通知页列表与未读计数，避免两处已读状态互相陈旧。
// 查询失败不影响主流程（不弹错误提示，与原行为一致）。
// =============================================================================

import { computed, ref } from 'vue';
import { formatDateTime } from '../../utils/datetime';
import { useI18n } from 'vue-i18n';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { http } from '../../api/client';

interface NoticeVo {
  id: string;
  title: string;
  content: string;
  level: string;
  publishedAt: string;
  isRead: boolean;
}

const { t } = useI18n();
const queryClient = useQueryClient();
const open = ref(false);

/** 未读计数：全局轮询 30 秒，失败不提示（重试交给下一轮）。 */
const unreadQuery = useQuery({
  queryKey: ['notice-unread-count'],
  queryFn: ({ signal }) => http.get<{ count: number }>('/api/system/notices/unread-count', signal),
  refetchInterval: 30_000,
  retry: false,
});
const unread = computed(() => unreadQuery.data.value?.count ?? 0);

/** 气泡内列表：仅打开时请求，key 与通知页列表区分（参数不同）。 */
const listQuery = useQuery({
  queryKey: ['notice-popover'],
  queryFn: ({ signal }) =>
    http.get<{ data: NoticeVo[] }>('/api/system/notices?page=1&size=10', signal),
  enabled: open,
});
const notices = computed(() => listQuery.data.value?.data ?? []);
const loading = computed(() => listQuery.isFetching.value);

function onOpen(value: boolean): void {
  open.value = value;
}

/** 已读后同步失效三处数据源（气泡列表/通知页/未读数）。 */
function invalidateNoticeQueries(): void {
  void queryClient.invalidateQueries({ queryKey: ['notice-popover'] });
  void queryClient.invalidateQueries({ queryKey: ['notices'] });
  void queryClient.invalidateQueries({ queryKey: ['notice-unread-count'] });
}

const readOneMutation = useMutation({
  mutationFn: (id: string) => http.post(`/api/system/notices/${id}/read`),
  onSuccess: invalidateNoticeQueries,
});
const readAllMutation = useMutation({
  mutationFn: () => http.post('/api/system/notices/read-all'),
  onSuccess: invalidateNoticeQueries,
});

function readOne(n: NoticeVo): void {
  if (!n.isRead) readOneMutation.mutate(n.id);
}

function readAll(): void {
  readAllMutation.mutate();
}
</script>

<style scoped>
.notice-panel {
  width: 320px;
  max-height: 420px;
  overflow-y: auto;
}

.notice-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-weight: 600;
  margin-bottom: 8px;
}

.notice-item {
  padding: 8px;
  border-radius: 6px;
  cursor: pointer;
}

.notice-item:hover {
  background: #f7f8fa;
}

.notice-item.unread .notice-title::before {
  content: '';
  display: inline-block;
  width: 6px;
  height: 6px;
  margin-right: 6px;
  border-radius: 50%;
  background: var(--ad-color-primary);
}

.notice-title {
  font-size: 13px;
  font-weight: 500;
}

.notice-content {
  font-size: 12px;
  color: var(--ad-color-text-secondary);
  margin-top: 2px;
}

.notice-time {
  font-size: 11px;
  color: var(--ad-color-text-tertiary);
  margin-top: 4px;
}
</style>
