<template>
  <!--
    审批中心页（workflow 可插拔插件）
    职责：状态汇总统计卡片、审批单列表（支持状态/类型/关键字筛选）、发起申请、填写审批意见流转。
    边界：服务端状态统一走 @tanstack/vue-query；文案走 vue-i18n；保持组件 ≤ 300 行。
  -->
  <div class="page">
    <a-alert v-if="statsQuery.isError.value" type="warning" :message="t(statsQuery.data.value ? 'common.staleData' : 'common.loadError')">
      <template #action><a-button @click="statsQuery.refetch()">{{ t('common.refresh') }}</a-button></template>
    </a-alert>
    <a-skeleton v-if="statsQuery.isLoading.value" active />
    <a-row v-if="statsQuery.data.value" :gutter="16" style="margin-bottom: 16px">
      <a-col v-for="card in statCards" :key="card.key" :span="6">
        <a-card :bordered="false" size="small">
          <a-statistic :title="card.title" :value="card.value" />
        </a-card>
      </a-col>
    </a-row>

    <PageCard :title="t('workflow.title')" :description="t('pages.workflow')">
      <template #filters>
        <a-radio-group v-model:value="view" button-style="solid" @change="onViewChange">
          <a-radio-button v-for="key in views" :key="key" :value="key">{{ t('workflow.' + key) }}</a-radio-button>
        </a-radio-group>
        <a-tag v-if="data && !isPlaceholderData" color="blue">{{ t('workflow.totalCount', { n: total }) }}</a-tag>
        <a-select v-if="view !== 'todo'" v-model:value="statusFilter" style="width: 120px" allow-clear :placeholder="t('workflow.allStatus')" @change="onFilterChange">
          <a-select-option value="pending">{{ t('workflow.statusPending') }}</a-select-option>
          <a-select-option value="approved">{{ t('workflow.statusApproved') }}</a-select-option>
          <a-select-option value="rejected">{{ t('workflow.statusRejected') }}</a-select-option>
          <a-select-option value="cancelled">{{ t('workflow.statusCancelled') }}</a-select-option>
        </a-select>
        <a-select v-model:value="bizTypeFilter" style="width: 130px" allow-clear :placeholder="t('workflow.allBizTypes')" @change="onFilterChange">
          <a-select-option value="contract">{{ t('workflow.typeContract') }}</a-select-option>
          <a-select-option value="discount">{{ t('workflow.typeDiscount') }}</a-select-option>
          <a-select-option value="refund">{{ t('workflow.typeRefund') }}</a-select-option>
          <a-select-option value="general">{{ t('workflow.typeGeneral') }}</a-select-option>
        </a-select>
        <a-input-search
          v-model:value="keyword"
          :placeholder="t('workflow.searchPlaceholder')"
          allow-clear
          style="width: 210px"
          @search="onFilterChange"
        />
      </template>
      <template #actions>
        <a-button v-perm="PERMS.FLOW_MANAGE" @click="designerOpen = true">{{ t('flowDesigner.newFlow') }}</a-button>
        <a-button v-perm="PERMS.REQUEST_ADD" type="primary" @click="createOpen = true">
          {{ t('workflow.createBtn') }}
        </a-button>
      </template>

      <a-alert v-if="isError" :message="t('common.loadError')" type="error">
        <template #action><a-button @click="refetch()">{{ t('common.refresh') }}</a-button></template>
      </a-alert>
      <a-table
        v-bind="TABLE_PROPS"
        :columns="columns"
        :data-source="rows"
        :loading="isFetching"
        row-key="id"
        :pagination="{ current: page, pageSize: size, total, showSizeChanger: true }"
        @change="onTableChange"
      >
        <template #bodyCell="{ column, record }">
          <template v-if="column.key === 'bizType'">
            <a-tag>{{ bizTypeLabel(record.bizType) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'amountCents'">
            <span>{{ (record.amountCents / 100).toFixed(2) }}</span>
          </template>
          <template v-else-if="column.key === 'status'">
            <a-tag :color="statusColor(record.status)">{{ statusLabel(record.status) }}</a-tag>
          </template>
          <template v-else-if="column.key === 'decisionNote'">
            <span>{{ record.decisionNote || '—' }}</span>
          </template>
          <template v-else-if="column.key === 'title'">
            <a v-if="canRead" style="color: var(--ad-color-primary)" @click="flowRow = record">{{ record.title }}</a>
            <span v-else>{{ record.title }}</span>
          </template>
          <template v-else-if="column.key === 'actions'">
            <a-space>
              <a-button v-if="canRead" type="link" size="small" @click="flowRow = record">{{ t('workflow.viewFlowBtn') }}</a-button>
              <template v-if="record.status === 'pending' && !isPlaceholderData && !isError">
                <a-button v-for="key in decisions.filter(key => record.availableActions?.includes(key))" :key="key"
                  type="link" size="small" :danger="key === 'reject'" @click="decision?.open(record, key)">{{ t('workflow.' + key + 'Btn') }}</a-button>
                <a-button v-if="canRead && record.availableActions?.includes('addSign')" type="link" size="small"
                  @click="decision?.open(record, 'process')">{{ t('workflow.process') }}</a-button>
              </template>
            </a-space>
          </template>
        </template>
      </a-table>
    </PageCard>
    <a-modal v-model:open="createOpen" :title="t('workflow.modalCreateTitle')" :confirm-loading="creating" @ok="submitCreate">
      <a-form layout="vertical">
        <a-form-item :label="t('workflow.fieldCode')" required><a-input v-model:value="form.code" /></a-form-item>
        <a-form-item :label="t('workflow.fieldTitle')" required><a-input v-model:value="form.title" /></a-form-item>
        <a-form-item :label="t('workflow.fieldBizType')">
          <a-select v-model:value="form.bizType">
            <a-select-option value="contract">{{ t('workflow.typeContract') }}</a-select-option>
            <a-select-option value="discount">{{ t('workflow.typeDiscount') }}</a-select-option>
            <a-select-option value="refund">{{ t('workflow.typeRefund') }}</a-select-option>
            <a-select-option value="general">{{ t('workflow.typeGeneral') }}</a-select-option>
          </a-select>
        </a-form-item>
        <a-form-item :label="t('workflow.fieldBizId')"><a-input v-model:value="form.bizId" /></a-form-item>
        <a-form-item :label="t('workflow.fieldAmountYuan')">
          <a-input-number v-model:value="form.amountYuan" :min="0" :precision="2" style="width: 100%" />
        </a-form-item>
        <a-form-item :label="t('workflow.fieldRemark')"><a-input v-model:value="form.remark" /></a-form-item>
        <a-form-item :label="t('workflow.fieldFlow')">
          <a-select v-model:value="form.flowId" allow-clear :placeholder="t('workflow.flowPlaceholder')">
            <a-select-option v-for="flow in flowOptions" :key="flow.id" :value="flow.id">{{ flow.name }}</a-select-option>
          </a-select>
        </a-form-item>
      </a-form>
    </a-modal>

    <WorkflowDecision ref="decision" />
    <WorkflowFlowDesignerDrawer v-model:open="designerOpen" @saved="flowsQuery.refetch()" />
    <WorkflowFlowDetailModal :request="flowRow" @close="flowRow = null" />
  </div>
</template>
<script setup lang="ts">
import { Statistic as AStatistic } from 'ant-design-vue';
/*
 * 审批中心页面组件（插件 workflow）
 * 职责：承载企业级审批单统计、多维筛选、发起申请及带审批意见的状态机决议操作。
 */
import { computed, reactive, ref } from 'vue';
import { useMutation, useQuery, useQueryClient } from '@tanstack/vue-query';
import { message } from 'ant-design-vue';
import type { TablePaginationConfig } from 'ant-design-vue';
import { useI18n } from 'vue-i18n';
import { http } from '../../api/client';
import { PERMS } from '../../permissions';
import type { components } from '../../types/api';
import PageCard from '../../components/layout/PageCard.vue';
import { TABLE_PROPS } from '../../components/layout/table';

type WorkflowRequestVo = components['schemas']['WorkflowRequestVo'];
type WorkflowStatsVo = components['schemas']['WorkflowStatsVo'];

import type { PageResult } from '../../types/page';
import { formatDateTime } from '../../utils/datetime';
import { useRoute } from 'vue-router';
import { hasPerm } from '../../stores/session';
import WorkflowDecision from './WorkflowDecision.vue';
import { refreshWorkflow } from './queries';
import WorkflowFlowDesignerDrawer from './WorkflowFlowDesignerDrawer.vue';
import WorkflowFlowDetailModal from './WorkflowFlowDetailModal.vue';
import { useQueryAction } from '../../composables/useQueryAction';

interface FlowOption {
  id: string;
  name: string;
  bizType: string;
  enabled: boolean;
}

const { t } = useI18n();
const queryClient = useQueryClient();

const page = ref(1);
const size = ref(20);
const statusFilter = ref<string | undefined>(undefined);
const bizTypeFilter = ref<string | undefined>(undefined);
const keyword = ref('');
const createOpen = ref(false);
useQueryAction('create', () => (createOpen.value = hasPerm(PERMS.REQUEST_ADD)));
const designerOpen = ref(false);
const decision = ref<InstanceType<typeof WorkflowDecision>>();
const decisions = ['approve', 'reject', 'cancel'] as const;
const canRead = computed(() => hasPerm(PERMS.REQUEST_GET));
const views = ['todo', 'initiated', 'handled', 'all'];
const initialView = String(useRoute().query.view ?? '');
const view = ref(views.includes(initialView) ? initialView : 'all');
const flowRow = ref<WorkflowRequestVo | null>(null);

const form = reactive({ code: '', title: '', bizType: 'contract', bizId: '', amountYuan: 0, remark: '', flowId: undefined as string | undefined });
const flowsQuery = useQuery({ queryKey: ['workflow-flows'], queryFn: ({ signal }) => http.get<FlowOption[]>('/api/workflow/flows', signal) });
const flowOptions = computed(() => (flowsQuery.data.value ?? []).filter((f) => f.enabled));

const statsQuery = useQuery({
  queryKey: ['workflow-stats'],
  queryFn: ({ signal }) => http.get<WorkflowStatsVo>('/api/workflow/requests/stats', signal),
});
const stats = computed<WorkflowStatsVo>(
  () => statsQuery.data.value ?? { total: 0, pending: 0, approved: 0, rejected: 0, cancelled: 0 },
);
const statCards = computed(() => [
  { key: 'pending', title: t('workflow.statusPending'), value: stats.value.pending },
  { key: 'approved', title: t('workflow.statusApproved'), value: stats.value.approved },
  { key: 'rejected', title: t('workflow.statusRejected'), value: stats.value.rejected },
  { key: 'cancelled', title: t('workflow.statusCancelled'), value: stats.value.cancelled },
]);

const { data, isFetching, isError, refetch, isPlaceholderData } = useQuery({
  queryKey: computed(() => ['workflow-requests', view.value, page.value, size.value, statusFilter.value, bizTypeFilter.value, keyword.value]),
  queryFn: ({ signal }) => {
    const params = new URLSearchParams({ view: view.value, page: String(page.value), size: String(size.value) });
    if (statusFilter.value) params.set('status', statusFilter.value);
    if (bizTypeFilter.value) params.set('bizType', bizTypeFilter.value);
    if (keyword.value.trim()) params.set('keyword', keyword.value.trim());
    return http.get<PageResult<WorkflowRequestVo>>(`/api/workflow/requests?${params.toString()}`, signal);
  },
  placeholderData: (previous, query) => query?.queryKey[1] === view.value ? previous : undefined,
});

const rows = computed(() => data.value?.data ?? []);
const total = computed(() => data.value?.page.total ?? 0);

const columns = computed(() => [
  { title: t('workflow.colCode'), dataIndex: 'code', key: 'code', width: 140 },
  { title: t('workflow.colTitle'), dataIndex: 'title', key: 'title' },
  { title: t('workflow.colBizType'), dataIndex: 'bizType', key: 'bizType', width: 115 },
  { title: t('workflow.colAmount'), dataIndex: 'amountCents', key: 'amountCents', width: 115 },
  { title: t('workflow.colStatus'), dataIndex: 'status', key: 'status', width: 100 },
  { title: t('workflow.colDecisionNote'), dataIndex: 'decisionNote', key: 'decisionNote', width: 160 },
  { title: t('workflow.colCreatedAt'), dataIndex: 'createdAt', key: 'createdAt', width: 170, customRender: ({ text }: { text: string | null }) => formatDateTime(text) },
  { title: t('workflow.colActions'), key: 'actions', width: 320, fixed: 'right' as const },
]);

function statusColor(status: string): string {
  const colors: Record<string, string> = { approved: 'green', rejected: 'red', cancelled: 'default' };
  return colors[status] ?? 'processing';
}

function statusLabel(status: string): string {
  const keys: Record<string, string> = { approved: 'statusApproved', rejected: 'statusRejected', cancelled: 'statusCancelled' };
  return t(`workflow.${keys[status] ?? 'statusPending'}`);
}

function bizTypeLabel(bizType: string): string {
  const keys: Record<string, string> = { contract: 'typeContract', discount: 'typeDiscount', refund: 'typeRefund' };
  return t(`workflow.${keys[bizType] ?? 'typeGeneral'}`);
}

// 切到待办时不带入已结束等互斥条件，切换视图一律回到首页。
function onViewChange() {
  statusFilter.value = undefined;
  page.value = 1;
}
function onFilterChange(): void { page.value = 1; }

function onTableChange(pagination: TablePaginationConfig) {
  page.value = pagination.current ?? 1;
  size.value = pagination.pageSize ?? 20;
}

const { mutate: createMutate, isPending: creating } = useMutation({
  mutationFn: () =>
    http.post<WorkflowRequestVo>('/api/workflow/requests', {
      code: form.code.trim(),
      title: form.title.trim(),
      bizType: form.bizType,
      bizId: form.bizId.trim() || null,
      amountCents: Math.round((form.amountYuan || 0) * 100),
      remark: form.remark.trim() || null,
      flowId: form.flowId ?? null,
    }),
  onSuccess: () => {
    message.success(t('workflow.createdSuccess'));
    createOpen.value = false;
    Object.assign(form, { code: '', title: '', bizId: '', amountYuan: 0, remark: '', flowId: undefined });
    void refreshWorkflow(queryClient);
  },
  onError: (err: Error) => message.error(err.message),
});

function submitCreate() {
  if (!form.code.trim() || !form.title.trim()) {
    message.warning(t('workflow.requiredFields'));
    return;
  }
  createMutate();
}

</script>
