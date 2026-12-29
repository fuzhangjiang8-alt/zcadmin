<template>
  <a-alert v-if="query.isError.value" type="error" :message="t('common.loadError')" show-icon>
    <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
  </a-alert>
  <a-skeleton v-else-if="!ready" active />
  <template v-else>
    <a-alert v-if="conflict" type="warning" show-icon :message="t('systemUi.assignmentConflict')">
      <template #action><a-button @click="reload">{{ t('systemUi.reloadBindings') }}</a-button></template>
    </a-alert>
    <div class="search">
      <a-input v-model:value="keyword" allow-clear :placeholder="t('systemUi.filterGrant')" />
      <a-checkbox v-model:checked="selectedOnly">{{ t('systemUi.onlySelected') }}</a-checkbox>
    </div>
    <div class="changes" aria-live="polite">{{ t('systemUi.changes', diff) }}</div>
    <div class="choices">
      <section v-for="[group, items] in groups" :key="group">
        <h4 v-if="group">{{ group }} <small>{{ items.length }}</small></h4>
        <a-checkbox v-for="item in items" :key="item.id" :checked="chosen.has(item.id)" :disabled="saving"
          @change="toggle(item.id)">
          {{ item.name }} <small v-if="item.code">{{ item.code }}</small>
        </a-checkbox>
      </section>
      <a-empty v-if="groups.size === 0" :description="options.length ? t('systemUi.notFound') : emptyText" />
    </div>
    <a-button v-if="hasMore" :loading="loadingMore" @click="emit('more')">{{ t('systemUi.morePosts') }}</a-button>
  </template>
  <footer>
    <a-button :disabled="saving" @click="emit('close')">{{ t('common.cancel') }}</a-button>
    <a-button type="primary" :disabled="!ready || !changed || conflict" :loading="saving" @click="confirmSave">{{ t('users.save') }}</a-button>
  </footer>
</template>

<script setup lang="ts">
// 绑定关系是全量覆盖：选中集合独立于可见项。搜索、分组和分页不能移除隐藏的既有绑定。
import { computed, ref, watch } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { Modal, message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
interface Choice { id: string; name: string; code: string; plugin?: string }
const props = defineProps<{
  endpoint: string; options: Choice[]; emptyText: string; success: string;
  hasMore?: boolean; loadingMore?: boolean; idField?: 'ids' | 'postIds' | 'deptIds';
}>();
const emit = defineEmits<{ close: []; saved: []; more: []; saving: [value: boolean] }>();
const { t } = useI18n();
const keyword = ref('');
const selectedOnly = ref(false);
const chosen = ref(new Set<string>());
const saving = ref(false);
const conflict = ref(false);
const original = ref<string[] | null>(null);
// 每次打开重新拉取，不以旧缓存初始化可提交表单。外层按对象挂载/销毁。
const query = useQuery({
  queryKey: ['system-bindings', props.endpoint] as const,
  queryFn: ({ signal, queryKey }) => http.get<string[]>(queryKey[1], signal),
  gcTime: 0, staleTime: 0, refetchOnReconnect: false, refetchOnWindowFocus: false,
});
const ready = computed(() => query.isSuccess.value && !query.isFetching.value);
watch(ready, value => {
  if (value && original.value === null) {
    original.value = [...(query.data.value ?? [])];
    chosen.value = new Set(original.value);
    conflict.value = false;
  }
}, { immediate: true });
/** 仅在用户主动选择重新加载后丢弃草稿；后台刷新不覆盖原始快照。 */
function reload() {
  original.value = null;
  void query.refetch();
}
const groups = computed(() => {
  const map = new Map<string, Choice[]>();
  const term = keyword.value.trim().toLowerCase();
  for (const item of props.options) {
    if (selectedOnly.value && !chosen.value.has(item.id)) continue;
    const group = item.plugin ?? '';
    if (![group, item.name, item.code].join(' ').toLowerCase().includes(term)) continue;
    if (!map.has(group)) map.set(group, []);
    map.get(group)?.push(item);
  }
  return map;
});
const diff = computed(() => {
  const before = new Set(original.value);
  const n = chosen.value.size;
  const add = [...chosen.value].filter(id => !before.has(id)).length;
  return { n, add, remove: before.size - n + add };
});
const changed = computed(() => diff.value.add + diff.value.remove > 0);
function toggle(id: string) {
  if (chosen.value.has(id)) chosen.value.delete(id);
  else chosen.value.add(id);
}
function confirmSave() {
  if (chosen.value.size) void save();
  else Modal.confirm({ title: t('systemUi.clearAll'), okType: 'danger', onOk: save });
}
/** 只提交当前编辑对象的完整集合，写入失败时保留勾选与筛选。 */
async function save() {
  if (!ready.value || !changed.value || saving.value || conflict.value || !original.value) return;
  saving.value = true;
  emit('saving', true);
  const ids = [...chosen.value];
  try {
    await http.put(props.endpoint, { [props.idField ?? 'ids']: ids, expectedIds: original.value });
    message.success(props.success);
    emit('saved');
    emit('close');
  } catch (error) {
    if (error instanceof ApiError && error.status === 409) {
      conflict.value = true;
      return;
    }
    message.error(error instanceof ApiError ? error.message : t('users.saveFailedShort'));
  } finally {
    saving.value = false;
    emit('saving', false);
  }
}
</script>

<style scoped>
.search, footer { display: flex; gap: 12px; align-items: center; }
.search :deep(.ant-checkbox-wrapper) { white-space: nowrap; }
.changes { color: var(--ad-color-primary-deep); padding: 9px 0; font-size: 13px; }
.choices { overflow-y: auto; max-height: 46dvh; }
section { display: grid; gap: 6px; margin-bottom: 12px; }
h4 { font-size: 13px; margin: 0; padding: 6px 10px; background: var(--ad-color-bg); border-radius: 6px; }
small { color: var(--ad-color-text-secondary); margin-inline-start: 4px; overflow-wrap: anywhere; }
section :deep(.ant-checkbox-wrapper) { margin: 0; padding: 4px 10px; border-radius: 6px; }
section :deep(.ant-checkbox-wrapper:hover) { background: var(--ad-color-primary-soft); }
footer { margin-top: 12px; padding-top: 14px; justify-content: flex-end; border-top: 1px solid var(--ad-border); }
</style>
