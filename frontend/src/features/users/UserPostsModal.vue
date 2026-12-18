<template>
  <a-modal :open="open" :title="t('users.postsTitle', { name: user?.username ?? '' })" :footer="null"
    :mask-closable="false" :closable="!saving" :keyboard="!saving" @cancel="emit('update:open', false)">
    <a-alert v-if="query.isError.value" type="warning" :message="t('users.postsLoadFailed')">
      <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="query.isLoading.value" active />
    <AssignmentPicker v-if="open && user && query.data.value" :key="user.id" :endpoint="'/api/system/users/' + user.id + '/posts'"
      :options="options" :empty-text="t('users.noPosts')" :success="t('users.postsSaved')"
      id-field="postIds" :has-more="query.hasNextPage.value" :loading-more="query.isFetchingNextPage.value"
      @more="query.fetchNextPage()" @saved="emit('saved')"
      @saving="saving = $event" @close="emit('update:open', false)" />
  </a-modal>
</template>

<script setup lang="ts">
// 用户岗位按需翻页，保留未加载页的已有绑定。
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useInfiniteQuery } from '@tanstack/vue-query';
import { http } from '../../api/client';
import AssignmentPicker from '../system/AssignmentPicker.vue';
import type { PostVo, UserVo } from './types';
import type { PageResult } from '../../types/page';
const props = defineProps<{ open: boolean; user: UserVo | null }>();
const emit = defineEmits<{ 'update:open': [value: boolean]; saved: [] }>();
const { t } = useI18n();
const saving = ref(false);
const query = useInfiniteQuery({
  queryKey: ['posts', 'options'], initialPageParam: 1,
  queryFn: ({ pageParam, signal }) => http.get<PageResult<PostVo>>('/api/system/posts?page=' + pageParam + '&size=200', signal),
  getNextPageParam: last => last.page.hasNext ? last.page.page + 1 : undefined,
  enabled: computed(() => props.open),
});
const options = computed(() => query.data.value?.pages.flatMap(page => page.data) ?? []);
</script>
