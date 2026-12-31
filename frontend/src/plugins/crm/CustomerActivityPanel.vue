<template>
  <section class="activity-panel">
    <a-divider orientation="left">
      <span>{{ t('crm.activityTitle') }}</span>
      <a-badge v-if="activities.length" :count="activities.length" :overflow-count="99" />
    </a-divider>
    <a-alert v-if="query.isError.value" type="warning" :message="t('crm.activityLoadFailed')">
      <template #action><a-button @click="query.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <div class="activity-actions">
      <a-button v-if="canAdd" type="primary" @click="createOpen = true">{{ t('crm.newActivity') }}</a-button>
    </div>
    <a-list v-if="activities.length" :loading="query.isFetching.value" item-layout="horizontal">
      <a-list-item v-for="activity in activities" :key="activity.id">
        <a-list-item-meta>
          <template #title>
            <a-space wrap>
              <a-tag>{{ activityTypeText(activity.activityType) }}</a-tag>
              <strong>{{ activity.subject }}</strong>
              <span class="muted">{{ formatDateTime(activity.occurredAt) }}</span>
            </a-space>
          </template>
          <template #description>
            <div v-if="activity.content" class="activity-content">{{ activity.content }}</div>
            <a-space v-if="activity.nextActionAt" wrap>
              <span>{{ t('crm.nextActionAt') }} {{ formatDateTime(activity.nextActionAt) }}</span>
              <a-tag :color="activity.nextActionStatus === 'completed' ? 'green' : 'orange'">
                {{ activity.nextActionStatus === 'completed' ? t('crm.activityCompleted') : t('crm.activityPending') }}
              </a-tag>
              <a-button
                v-if="activity.nextActionStatus === 'pending' && canEdit"
                type="link"
                size="small"
                :loading="completingId === activity.id"
                @click="complete(activity.id, activity.version)"
              >
                {{ t('crm.completeActivity') }}
              </a-button>
            </a-space>
            <a-popconfirm
              v-if="canDelete"
              :title="t('crm.deleteConfirmActivity')"
              @confirm="remove(activity.id)"
            >
              <a-button type="link" size="small" danger :loading="deletingId === activity.id">
                {{ t('crm.delete') }}
              </a-button>
            </a-popconfirm>
          </template>
        </a-list-item-meta>
      </a-list-item>
    </a-list>
    <a-empty v-else :description="t('crm.activityEmpty')" />
    <ActivityCreateModal v-model:open="createOpen" :customer-id="customerId" @saved="query.refetch()" />
  </section>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useQuery } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { ApiError, http } from '../../api/client';
import { PERMS } from '../../permissions';
import { hasPerm } from '../../stores/session';
import type { components } from '../../types/api';
import { formatDateTime } from '../../utils/datetime';
import ActivityCreateModal from './ActivityCreateModal.vue';

type Activity = components['schemas']['ActivityVo'];
const props = defineProps<{ customerId: string }>();
const { t } = useI18n();
const createOpen = ref(false);
const completingId = ref<string | null>(null);
const deletingId = ref<string | null>(null);
const canAdd = computed(() => hasPerm(PERMS.ACTIVITY_ADD));
const canEdit = computed(() => hasPerm(PERMS.ACTIVITY_EDIT));
const canDelete = computed(() => hasPerm(PERMS.ACTIVITY_DELETE));
const query = useQuery({
  queryKey: computed(() => ['crm-customer-detail', props.customerId, 'activities'] as const),
  queryFn: ({ signal }) => http.get<Activity[]>(`/api/crm/customers/${props.customerId}/activities`, signal),
});
const activities = computed(() => query.data.value ?? []);
const labels: Record<string, string> = {
  phone: 'activityPhone',
  visit: 'activityVisit',
  email: 'activityEmail',
  meeting: 'activityMeeting',
  note: 'activityNote',
  system: 'activitySystem',
};

function activityTypeText(type: string): string {
  return t(`crm.${labels[type] ?? 'activityNote'}`);
}

async function complete(id: string, version: number): Promise<void> {
  if (completingId.value) return;
  completingId.value = id;
  try {
    await http.post(`/api/crm/activities/${id}/complete`, { expectedVersion: version });
    message.success(t('crm.activityCompleted'));
    await query.refetch();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('crm.activityCompleteFailed'));
  } finally {
    completingId.value = null;
  }
}

async function remove(id: string): Promise<void> {
  if (deletingId.value) return;
  deletingId.value = id;
  try {
    await http.delete(`/api/crm/activities/${id}`);
    message.success(t('crm.activityDeleted'));
    await query.refetch();
  } catch (error) {
    message.error(error instanceof ApiError ? error.message : t('crm.activityDeleteFailed'));
  } finally {
    deletingId.value = null;
  }
}
</script>

<style scoped>
.activity-panel {
  margin-top: 18px;
}

.activity-actions {
  margin-bottom: 8px;
}

.activity-content {
  white-space: pre-wrap;
  color: #475569;
}

.muted {
  color: #94a3b8;
}

:deep(.ant-badge) {
  margin-left: 8px;
}
</style>
