<template>
  <!--
    应用凭据管理（F4）：创建/轮换时令牌只展示一次；停用立即失效。
    边界：只负责凭据管理 UI；鉴权本身在后端 Bearer/HMAC。
  -->
  <a-card v-if="canManage" :bordered="false" :title="t('securityCenter.appCredentials')" class="section-card">
    <template #extra>
      <a-button type="primary" size="small" @click="createOpen = true">
        {{ t('securityCenter.createCredential') }}
      </a-button>
    </template>

    <a-alert
      v-if="issuedToken"
      type="warning"
      show-icon
      closable
      class="token-alert"
      @close="issuedToken = ''"
    >
      <template #message>
        {{ t('securityCenter.tokenOnce') }}
        <a-typography-paragraph copyable :content="issuedToken" class="token-text" />
      </template>
    </a-alert>

    <a-table
      v-bind="TABLE_PROPS"
      :columns="columns"
      :data-source="credentials"
      :loading="loading"
      :pagination="false"
      row-key="id"
      size="small"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'enabled'">
          <a-tag :color="record.enabled ? 'green' : 'default'">
            {{ record.enabled ? t('mfa.enabled') : t('mfa.disabled') }}
          </a-tag>
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-space>
            <a-popconfirm :title="t('securityCenter.rotateCredential')" :ok-text="t('common.confirm')" @confirm="rotate(record.id)">
              <a-button type="link" size="small">
                {{ t('securityCenter.rotateCredential') }}
              </a-button>
            </a-popconfirm>
            <a-popconfirm :title="t('securityCenter.disableCredential')" @confirm="disable(record.id)">
              <a-button type="link" size="small" danger>
                {{ t('securityCenter.disableCredential') }}
              </a-button>
            </a-popconfirm>
          </a-space>
        </template>
      </template>
    </a-table>

    <a-modal
      v-model:open="createOpen"
      :title="t('securityCenter.createCredential')"
      :confirm-loading="creating"
      @ok="submitCreate"
    >
      <a-form layout="vertical">
        <a-form-item :label="t('securityCenter.appId')" required>
          <a-input v-model:value="form.appId" placeholder="svc-integration" />
        </a-form-item>
        <a-form-item :label="t('securityCenter.credentialName')" required>
          <a-input v-model:value="form.name" />
        </a-form-item>
        <a-form-item :label="t('securityCenter.bindUser')" required>
          <a-select v-model:value="form.userId" show-search :filter-option="false" :placeholder="t('securityCenter.selectUser')" @search="onUserSearch" @focus="() => onUserSearch('')">
            <a-select-option v-for="u in userOptions" :key="u.id" :value="u.id">
              {{ u.username }}（{{ u.displayName }}）
            </a-select-option>
          </a-select>
        </a-form-item>
        <a-form-item :label="t('securityCenter.scopesHint')">
          <a-input v-model:value="form.scopes" placeholder="system:user:list" />
        </a-form-item>
      </a-form>
    </a-modal>
  </a-card>
</template>

<script setup lang="ts">
import { computed, reactive, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { formatDateTime } from '../../utils/datetime';
import { TABLE_PROPS } from '../../components/layout/table';
import type { PageResult } from '../../types/page';
import { hasPerm } from '../../stores/session';
import { runWithStepUp } from '../../composables/useStepUp';

interface AppCredential {
  id: string;
  appId: string;
  name: string;
  userId: string;
  scopes: string[];
  enabled: boolean;
  expiresAt: string | null;
  lastUsedAt: string | null;
  createdAt: string;
}
interface CreatedCredential extends AppCredential {
  token: string;
}
interface UserOption {
  id: string;
  username: string;
  displayName: string;
}

const { t } = useI18n();
const queryClient = useQueryClient();
const createOpen = ref(false);
const issuedToken = ref('');
const form = reactive({ appId: '', name: '', userId: undefined as string | undefined, scopes: '' });

const canManage = computed(() => hasPerm('system:app_credential:manage'));
const listQuery = useQuery({
  enabled: canManage,
  queryKey: ['app-credentials'],
  queryFn: ({ signal }) => http.get<AppCredential[]>('/api/system/app-credentials', signal),
});
const credentials = computed(() => listQuery.data.value ?? []);
const loading = computed(() => listQuery.isFetching.value);

const userOptions = ref<UserOption[]>([]);
let userSearchTimer: ReturnType<typeof setTimeout> | undefined;
function onUserSearch(keyword: string): void {
  clearTimeout(userSearchTimer);
  userSearchTimer = setTimeout(() => {
    void http
      .get<PageResult<UserOption>>(`/api/system/users?page=1&size=50&keyword=${encodeURIComponent(keyword.trim())}`)
      .then((page) => { userOptions.value = page.data; })
      .catch(() => {});
  }, 250);
}

const columns = computed(() => [
  { title: t('securityCenter.appId'), dataIndex: 'appId', key: 'appId', width: 180 },
  { title: t('securityCenter.credentialName'), dataIndex: 'name', key: 'name' },
  { title: t('securityCenter.colRead'), dataIndex: 'enabled', key: 'enabled', width: 110 },
  { title: t('securityCenter.colTime'), dataIndex: 'lastUsedAt', key: 'lastUsedAt', width: 180, customRender: ({ text }: { text: string | null }) => formatDateTime(text) },
  { title: t('common.actions'), key: 'actions', width: 180, fixed: 'right' as const },
]);

function invalidate(): void {
  void queryClient.invalidateQueries({ queryKey: ['app-credentials'] });
}
function failure(error: unknown): void {
  message.error(error instanceof ApiError ? error.message : t('securityCenter.loadFailed'));
}

const createMutation = useMutation({
  mutationFn: () =>
    runWithStepUp(() => http.post<CreatedCredential>('/api/system/app-credentials', {
      appId: form.appId.trim(),
      name: form.name.trim(),
      userId: form.userId,
      scopes: form.scopes.split(',').map((s) => s.trim()).filter(Boolean),
    })),
  onSuccess: (resp) => {
    issuedToken.value = resp.token;
    createOpen.value = false;
    invalidate();
  },
  onError: failure,
});
const creating = computed(() => createMutation.isPending.value);

function submitCreate(): void {
  if (!form.appId.trim() || !form.name.trim() || !form.userId) return;
  createMutation.mutate();
}

async function rotate(id: string): Promise<void> {
  try {
    const resp = await runWithStepUp(() => http.post<CreatedCredential>(`/api/system/app-credentials/${id}/rotate`));
    issuedToken.value = resp.token;
    invalidate();
  } catch (error) {
    failure(error);
  }
}

async function disable(id: string): Promise<void> {
  try {
    await http.delete(`/api/system/app-credentials/${id}`);
    invalidate();
  } catch (error) {
    failure(error);
  }
}
</script>

<style scoped>
.section-card {
  margin-bottom: 16px;
}
.token-alert {
  margin-bottom: 16px;
}
.token-text {
  margin-top: 8px;
  margin-bottom: 0;
  word-break: break-all;
}
</style>
