<template>
  <a-drawer
    v-model:open="open"
    :title="t('notifyChannel.title')"
    width="560"
    @close="emit('update:open', false)"
  >
    <a-empty v-if="!canManage" :description="t('notifyChannel.manage')" />
    <template v-else>
      <a-table
        :columns="columns"
        :data-source="rows"
        :loading="isFetching"
        :pagination="false"
        row-key="channel"
        size="small"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'enabled'">
            <a-tag :color="record.enabled ? 'green' : 'default'">{{ record.enabled ? t('notifyChannel.enabled') : '—' }}</a-tag>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-button type="link" size="small" @click="openEdit(record)">{{ t('common.edit') }}</a-button>
          </template>
        </template>
      </a-table>

      <a-modal
        v-model:open="editorOpen"
        :title="`${t('notifyChannel.manage')} · ${form.channel}`"
        :confirm-loading="saving"
        @ok="save"
      >
        <a-form layout="vertical">
          <a-form-item :label="t('notifyChannel.url')">
            <a-input v-model:value="form.url" placeholder="https://gateway.example.com/..." />
          </a-form-item>
          <a-form-item :label="t('notifyChannel.secret')" :extra="t('notifyChannel.secretHint')">
            <a-input-password v-model:value="form.secret" autocomplete="new-password" />
          </a-form-item>
          <a-form-item>
            <a-checkbox v-model:checked="form.enabled">{{ t('notifyChannel.enabled') }}</a-checkbox>
          </a-form-item>
        </a-form>
      </a-modal>
    </template>
  </a-drawer>
</template>

<script setup lang="ts">
// 通知渠道配置抽屉（P1-6）：webhook/email/sms 渠道增改（密钥只在保存时上送，列表只回 hasSecret）。
import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { hasPerm } from '../../stores/session';

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ 'update:open': [value: boolean] }>();

const { t } = useI18n();
const queryClient = useQueryClient();
const canManage = computed(() => hasPerm('system:audit:alert'));
const open = computed({
  get: () => props.open,
  set: (v) => emit('update:open', v),
});

interface ChannelRow { channel: string; enabled: boolean; url?: string | null; hasSecret: boolean }
const ALL_CHANNELS = ['webhook', 'email', 'sms'];

const { data: channels, isFetching } = useQuery({
  queryKey: ['notify-channels'],
  enabled: computed(() => props.open && canManage.value),
  queryFn: ({ signal }) => http.get<ChannelRow[]>('/api/system/notify-channels', signal),
});
const rows = computed<ChannelRow[]>(() => {
  const byChannel = new Map((channels.value ?? []).map((c) => [c.channel, c]));
  return ALL_CHANNELS.map((channel) => byChannel.get(channel) ?? { channel, enabled: false, url: null, hasSecret: false });
});

const columns = computed(() => [
  { title: t('notifyChannel.channel'), dataIndex: 'channel', key: 'channel' },
  { title: t('notifyChannel.url'), dataIndex: 'url', key: 'url' },
  { title: t('notifyChannel.enabled'), key: 'enabled', width: 90 },
  { title: t('common.actions'), key: 'actions', width: 90 },
]);

const editorOpen = ref(false);
const form = ref({ channel: 'webhook', url: '', secret: '', enabled: true });


function openEdit(record: ChannelRow): void {
  form.value = { channel: record.channel, url: record.url ?? '', secret: '', enabled: record.enabled };
  editorOpen.value = true;
}

const saveMutation = useMutation({
  mutationFn: async () => {
    const config: Record<string, unknown> = { url: form.value.url.trim() };
    if (form.value.secret) config.secret = form.value.secret;
    return http.put('/api/system/notify-channels', {
      channel: form.value.channel,
      enabled: form.value.enabled,
      config,
    });
  },
  onSuccess: async () => {
    message.success(t('notifyChannel.saved'));
    editorOpen.value = false;
    await queryClient.invalidateQueries({ queryKey: ['notify-channels'] });
  },
  onError: (error) => message.error(error instanceof ApiError ? error.message : t('notifyChannel.saved')),
});
const saving = computed(() => saveMutation.isPending.value);
function save(): void { saveMutation.mutate(); }
</script>
