<template>
  <section class="page-card">
    <header class="page-card-head">
      <div class="page-card-text">
        <h2 class="page-card-title">{{ title }}</h2>
        <p v-if="description" class="page-card-desc">{{ description }}</p>
      </div>
      <div v-if="$slots.actions" class="page-card-actions">
        <slot name="actions" />
      </div>
    </header>

    <div v-if="$slots.filters" class="page-card-filters">
      <slot name="filters" />
    </div>

    <div class="page-card-body">
      <slot />
    </div>
  </section>
</template>

<script setup lang="ts">
// =============================================================================
// 页面骨架：标题 / 说明 / 操作区 / 筛选区 / 主体
//
// 为什么要它：列表页原来把 5~12 个按钮塞进 `a-card` 的 `#extra`，会和标题抢同一行，
// 窄屏直接挤压换行，主操作也不突出。这里把操作区独立成行右对齐，并允许换行。
//
// 边界：只负责版式，不持有任何业务状态；页面仍自己管理工具栏内容与权限指令。
// 关键约束：`actions` 插槽内的按钮顺序即视觉优先级——主操作放最后（最右），
//          危险操作靠左并保持二次确认，不要为了好看把 popconfirm 去掉。
// =============================================================================

defineProps<{
  /** 页面标题，通常是列表名；不要与顶栏面包屑重复堆叠层级。 */
  title: string;
  /** 一句话说明这页能做什么，新人靠它判断是否需要进来。 */
  description?: string;
}>();
</script>

<style scoped>
.page-card {
  background: var(--ad-color-surface);
  border: 1px solid var(--ad-border);
  border-radius: var(--ad-radius-md);
  box-shadow: var(--ad-shadow-card);
  /* 裁掉表格最后一行与圆角的毛边 */
  overflow: hidden;
  /* 纵向布局：父级限高时主体区吃满剩余高度（全高列表页），父级不限高时按内容自然高度 */
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.page-card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  padding: 16px 20px;
  border-bottom: 1px solid #f1f3f7;
}

.page-card-text {
  min-width: 0;
}

.page-card-title {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  line-height: 24px;
  color: var(--ad-color-text);
}

.page-card-desc {
  margin: 4px 0 0;
  font-size: 12.5px;
  line-height: 18px;
  color: var(--ad-color-text-secondary);
}

/* 操作区：右对齐 + 允许换行，窄屏时整块掉到标题下面而不是把标题挤断 */
.page-card-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  flex: none;
}

.page-card-filters {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px 20px;
  border-bottom: 1px dashed #eef0f5;
}

.page-card-body {
  padding: 4px 20px 20px;
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  /* 非表格直挂页面（多卡片堆叠）时主体区内部滚动，不撑出整页滚动条；
     表格直挂页面由 styles.css 改为 overflow hidden + 表格体内部滚动 */
  overflow-y: auto;
}

@media (max-width: 768px) {
  .page-card-head {
    flex-direction: column;
    align-items: stretch;
    padding: 12px 14px;
  }
  .page-card-actions {
    justify-content: flex-start;
  }
  .page-card-filters {
    padding: 10px 14px;
  }
  .page-card-body {
    padding: 4px 14px 14px;
  }
}
</style>
