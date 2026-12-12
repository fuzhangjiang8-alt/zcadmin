<template>
  <a-card :bordered="false" :title="t('sessions.tokenTitle')" style="margin-top: 16px">
    <template #extra>
      <a-button type="primary" @click="openTokenModal">{{ t('sessions.tokenNew') }}</a-button>
    </template>

    <a-alert
      type="warning"
      show-icon
      :message="t('sessions.tokenInfo')"
      style="margin-bottom: 16px"
    />

    <a-table v-bind="TABLE_PROPS"
      :columns="columns"
      :data-source="tokens"
      :loading="loading"
      row-key="id"
      :pagination="false"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'createdAt'">{{ format(record.createdAt) }}</template>
        <template v-else-if="column.key === 'expiresAt'">
          {{ record.expiresAt ? format(record.expiresAt) : t('sessions.neverExpires') }}
        </template>
        <template v-else-if="column.key === 'lastUsedAt'">
          {{ record.lastUsedAt ? format(record.lastUsedAt) : t('sessions.neverUsed') }}
        </template>
        <template v-else-if="column.key === 'scopes'">
          {{ record.scopes.length ? record.scopes.join(', ') : t('sessions.allScopes') }}
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-popconfirm :title="t('sessions.revokeTokenConfirm')" @confirm="revokeToken(record)">
            <a-button type="link" size="small" danger>{{ t('sessions.revokeToken') }}</a-button>
          </a-popconfirm>
        </template>
      </template>
    </a-table>

    <a-modal
      v-model:open="tokenModalOpen"
      :title="t('sessions.tokenModalTitle')"
      :confirm-loading="tokenSaving"
      @ok="createToken"
    >
      <a-form layout="vertical">
        <a-form-item :label="t('sessions.tokenName')">
          <a-input v-model:value="tokenForm.name" :placeholder="t('sessions.tokenNamePlaceholder')" :maxlength="100" />
        </a-form-item>
        <a-form-item :label="t('sessions.tokenDays')">
          <a-input-number v-model:value="tokenForm.days" :min="1" :max="3650" style="width: 100%" />
        </a-form-item>
        <a-form-item :label="t('sessions.tokenScopes')">
          <a-input v-model:value="tokenForm.scopes" :placeholder="t('sessions.tokenScopesPlaceholder')" />
        </a-form-item>
      </a-form>
    </a-modal>

    <a-modal v-model:open="tokenResultOpen" :title="t('sessions.tokenCreatedTitle')" :footer="null" width="640px">
      <a-alert type="warning" show-icon :message="t('sessions.tokenCopyHint')" style="margin-bottom: 12px" />
      <a-textarea :value="createdToken" :rows="3" readonly />
      <a-button type="primary" style="margin-top: 12px" @click="copyToken">{{ t('sessions.copy') }}</a-button>
    </a-modal>
  </a-card>
</template>

<script setup lang="ts">
// =============================================================================
// 个人访问令牌（PAT）卡片
//
// 职责：列出当前用户的令牌、新建（一次性明文展示）、撤销。
// 边界：与会话管理无关；从这里拆出是因为 views/SessionsView.vue 接近 300 行上限。
// 关键约束：令牌明文只在创建后展示一次，关闭弹窗即不可再取，不要缓存到本地存储。
// =============================================================================

import { computed, reactive, ref, watch } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { TABLE_PROPS } from '../../components/layout/table';

interface TokenVo {
  id: string;
  name: string;
  createdAt: string;
  expiresAt: string | null;
  lastUsedAt: string | null;
  scopes: string[];
}

const { t } = useI18n();
const queryClient = useQueryClient();

const tokensQuery = useQuery({
  queryKey: ['tokens'],
  queryFn: ({ signal }) => http.get<TokenVo[]>('/api/auth/tokens', signal),
});
const tokens = computed(() => tokensQuery.data.value ?? []);
const loading = computed(() => tokensQuery.isFetching.value);

watch(tokensQuery.error, (error) => {
  if (error) message.error(error instanceof ApiError ? error.message : t('sessions.tokenLoadFailed'));
});

const columns = computed(() => [
  { title: t('sessions.colName'), dataIndex: 'name', key: 'name' },
  { title: t('sessions.colCreated'), dataIndex: 'createdAt', key: 'createdAt', width: 190 },
  { title: t('sessions.colExpires'), dataIndex: 'expiresAt', key: 'expiresAt', width: 190 },
  { title: t('sessions.colLastUsed'), dataIndex: 'lastUsedAt', key: 'lastUsedAt', width: 190 },
  { title: t('sessions.colScopes'), dataIndex: 'scopes', key: 'scopes' },
  { title: t('sessions.colActions'), key: 'actions', width: 90, fixed: 'right' as const },
]);

const tokenModalOpen = ref(false);
const tokenSaving = ref(false);
const tokenForm = reactive<{ name: string; days: number | null; scopes: string }>({
  name: '',
  days: 90,
  scopes: '',
});
const tokenResultOpen = ref(false);
const createdToken = ref('');

function format(value: string): string {
  return value.replace('T', ' ').slice(0, 19);
}

function openTokenModal(): void {
  tokenForm.name = '';
  tokenForm.days = 90;
  tokenForm.scopes = '';
  tokenModalOpen.value = true;
}

const createTokenMutation = useMutation({
  mutationFn: () =>
    http.post<{ token: string }>('/api/auth/tokens', {
      name: tokenForm.name.trim(),
      expiresInDays: tokenForm.days,
      scopes: tokenForm.scopes
        ? tokenForm.scopes.split(',').map((s) => s.trim()).filter(Boolean)
        : null,
    }),
  onSuccess: (res) => {
    createdToken.value = res.token;
    tokenModalOpen.value = false;
    tokenResultOpen.value = true;
    void queryClient.invalidateQueries({ queryKey: ['tokens'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('sessions.createFailed'));
  },
  onSettled: () => {
    tokenSaving.value = false;
  },
});

function createToken(): void {
  if (!tokenForm.name.trim()) {
    message.warning(t('sessions.nameRequired'));
    return;
  }
  tokenSaving.value = true;
  createTokenMutation.mutate();
}

const revokeTokenMutation = useMutation({
  mutationFn: (id: string) => http.delete(`/api/auth/tokens/${id}`),
  onSuccess: () => {
    message.success(t('sessions.tokenRevoked'));
    void queryClient.invalidateQueries({ queryKey: ['tokens'] });
  },
  onError: (error) => {
    message.error(error instanceof ApiError ? error.message : t('sessions.revokeFailed'));
  },
});

function revokeToken(record: TokenVo): void {
  revokeTokenMutation.mutate(record.id);
}

async function copyToken(): Promise<void> {
  await navigator.clipboard.writeText(createdToken.value);
  message.success(t('sessions.copied'));
}
</script>
