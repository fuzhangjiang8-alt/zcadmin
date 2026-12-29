<!-- 只有打开时才挂载审计查询，列表渲染不会逐行请求。 -->
<template>
  <template v-if="hasPerm(PERMS.AUDIT_LIST)">
    <a-button type="link" size="small" @click="open = true">{{ t('origin.trail') }}</a-button>
    <OperationHistory v-if="open" :key="resourceType + resourceId" :resource-type="resourceType"
      :resource-id="resourceId" @close="open = false" />
  </template>
</template>
<script setup lang="ts">
import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { hasPerm } from '../stores/session';
import { PERMS } from '../permissions';
import OperationHistory from './OperationHistory.vue';
defineProps<{ resourceType: string; resourceId: string }>();
const { t } = useI18n();
const open = ref(false);
</script>
