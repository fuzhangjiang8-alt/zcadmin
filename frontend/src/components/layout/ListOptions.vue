<template>
  <!-- 首列为记录标识、操作列固定，避免隐藏后无法定位或操作。 -->
  <a-space>
    <a-button @click="emit('reset')">{{ t('common.reset') }}</a-button>
    <a-popover trigger="click" placement="bottomRight">
      <template #content>
        <a-space direction="vertical">
          <a-checkbox v-for="col in options" :key="col.key" :checked="!hidden.includes(col.key)" @change="toggle(col.key)">{{ col.title }}</a-checkbox>
        </a-space>
      </template>
      <a-button>{{ t('common.columnSettings') }}</a-button>
    </a-popover>
  </a-space>
</template>
<script setup lang="ts">
// 列显示设置只改变界面，字段和数据仍由调用方提供。
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
const props = defineProps<{ columns: { key: string; title: string }[]; hidden: string[] }>();
const emit = defineEmits<{ reset: []; 'update:hidden': [keys: string[]] }>();
const { t } = useI18n();
const options = computed(() => props.columns.slice(1).filter(col => col.key !== 'actions'));
function toggle(key: string) {
  const next = new Set(props.hidden);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  emit('update:hidden', [...next]);
}
</script>
