<template>
  <a-card v-if="canManage" :bordered="false" :title="t('oidcAdmin.title')" class="section-card">
    <template #extra>
      <a-button type="primary" size="small" @click="openCreate">{{ t('oidcAdmin.add') }}</a-button>
    </template>
    <a-table
      :columns="columns"
      :data-source="providers"
      :loading="isFetching"
      :pagination="false"
      row-key="id"
      size="small"
    >
      <template #bodyCell="{ column, record }">
        <template v-if="column.key === 'enabled'">
          <a-tag :color="record.enabled ? 'green' : 'default'">{{ record.enabled ? t('oidcAdmin.enabled') : '-' }}</a-tag>
        </template>
        <template v-else-if="column.key === 'secret'">
          <a-tag :color="record.hasSecret ? 'blue' : 'orange'">
            {{ record.hasSecret ? t('oidcAdmin.hasSecret') : t('oidcAdmin.noSecret') }}
          </a-tag>
        </template>
        <template v-else-if="column.key === 'actions'">
          <a-button type="link" size="small" @click="openEdit(record)">{{ t('common.edit') }}</a-button>
        </template>
      </template>
    </a-table>

    <a-modal
      v-model:open="editorOpen"
      :title="editing?.id ? t('oidcAdmin.edit') : t('oidcAdmin.add')"
      :confirm-loading="saving"
      @ok="save"
    >
      <a-form layout="vertical">
        <a-form-item :label="t('oidcAdmin.name')"><a-input v-model:value="form.name" /></a-form-item>
        <a-form-item :label="t('oidcAdmin.issuer')"><a-input v-model:value="form.issuer" placeholder="https://login.example.com/" /></a-form-item>
        <a-form-item :label="t('oidcAdmin.clientId')"><a-input v-model:value="form.clientId" /></a-form-item>
        <a-form-item :label="t('oidcAdmin.clientSecret')" :extra="t('oidcAdmin.secretHint')">
          <a-input-password v-model:value="form.clientSecret" autocomplete="new-password" />
        </a-form-item>
        <a-form-item :label="t('oidcAdmin.defaultRole')">
          <a-select v-model:value="form.defaultRoleId" allow-clear :options="roleOptions" />
        </a-form-item>
        <a-form-item :label="t('oidcAdmin.domains')" :extra="t('oidcAdmin.domainsHint')">
          <a-input v-model:value="domainsText" placeholder="corp.example, partner.example" />
        </a-form-item>
        <a-space>
          <a-checkbox v-model:checked="form.enabled">{{ t('oidcAdmin.enabled') }}</a-checkbox>
          <a-checkbox v-model:checked="form.jitProvision">{{ t('oidcAdmin.jit') }}</a-checkbox>
          <a-checkbox v-model:checked="form.autoBindEmail">{{ t('oidcAdmin.autoBind') }}</a-checkbox>
        </a-space>
      </a-form>
    </a-modal>
  </a-card>
</template>

<script setup lang="ts">
// OIDC 身份源管理（P1-6）：增删改 + 启停 + JIT/域名策略；保存时后端会拉取发现文档校验连通性。
import { computed, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { hasPerm } from '../../stores/session';

const { t } = useI18n();
const queryClient = useQueryClient();
const canManage = computed(() => hasPerm('system:audit:alert'));

interface Provider {
  id: string; name: string; issuer: string; clientId: string; hasSecret: boolean;
  enabled: boolean; jitProvision: boolean; defaultRoleId: string | null;
  allowedEmailDomains: string[]; autoBindEmail: boolean; createdAt: string;
}
interface RoleOption { id: string; name: string; code?: string }

const { data: providers, isFetching } = useQuery({
  queryKey: ['oidc-providers'],
  enabled: canManage,
  queryFn: ({ signal }) => http.get<Provider[]>('/api/system/oidc-providers', signal),
});
const { data: roles } = useQuery({
  queryKey: ['roles-for-oidc'],
  enabled: canManage,
  queryFn: ({ signal }) => http.get<{ data: RoleOption[] }>('/api/system/roles?page=1&size=100', signal),
});
const roleOptions = computed(() =>
  (roles.value?.data ?? []).map((r) => ({ label: r.name, value: r.id })),
);

const columns = computed(() => [
  { title: t('oidcAdmin.name'), dataIndex: 'name', key: 'name' },
  { title: t('oidcAdmin.issuer'), dataIndex: 'issuer', key: 'issuer' },
  { title: t('oidcAdmin.clientId'), dataIndex: 'clientId', key: 'clientId' },
  { title: t('oidcAdmin.title'), key: 'secret', width: 130 },
  { title: t('oidcAdmin.enabled'), key: 'enabled', width: 90 },
  { title: t('common.actions'), key: 'actions', width: 90 },
]);

const editorOpen = ref(false);
const editing = ref<Provider | null>(null);
const domainsText = ref('');
const form = ref({
  name: '', issuer: '', clientId: '', clientSecret: '',
  enabled: true, jitProvision: false, autoBindEmail: false,
  defaultRoleId: undefined as string | undefined,
});

function openCreate(): void {
  editing.value = null;
  domainsText.value = '';
  form.value = { name: '', issuer: '', clientId: '', clientSecret: '', enabled: true, jitProvision: false, autoBindEmail: false, defaultRoleId: undefined };
  editorOpen.value = true;
}
function openEdit(record: Provider): void {
  editing.value = record;
  domainsText.value = (record.allowedEmailDomains ?? []).join(', ');
  form.value = {
    name: record.name, issuer: record.issuer, clientId: record.clientId, clientSecret: '',
    enabled: record.enabled, jitProvision: record.jitProvision,
    autoBindEmail: record.autoBindEmail ?? false,
    defaultRoleId: record.defaultRoleId ?? undefined,
  };
  editorOpen.value = true;
}

const saveMutation = useMutation({
  mutationFn: async () => {
    const body = {
      name: form.value.name.trim(),
      issuer: form.value.issuer.trim(),
      clientId: form.value.clientId.trim(),
      clientSecret: form.value.clientSecret || undefined,
      enabled: form.value.enabled,
      jitProvision: form.value.jitProvision,
      autoBindEmail: form.value.autoBindEmail,
      defaultRoleId: form.value.defaultRoleId ?? null,
      allowedEmailDomains: domainsText.value.split(',').map((s) => s.trim()).filter(Boolean),
    };
    if (editing.value) {
      return http.put(`/api/system/oidc-providers/${editing.value.id}`, body);
    }
    return http.post('/api/system/oidc-providers', body);
  },
  onSuccess: async () => {
    message.success(t('oidcAdmin.saved'));
    editorOpen.value = false;
    await queryClient.invalidateQueries({ queryKey: ['oidc-providers'] });
  },
  onError: (error) => message.error(error instanceof ApiError ? error.message : t('oidcAdmin.saved')),
});
const saving = computed(() => saveMutation.isPending.value);
function save(): void { saveMutation.mutate(); }
</script>
