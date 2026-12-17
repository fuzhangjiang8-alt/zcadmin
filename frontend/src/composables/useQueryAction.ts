// =============================================================================
// 路由 query 触发一次性动作（工作台快捷操作 → 目标页打开新建弹窗）
//
// 用法：useQueryAction('create', () => (createOpen.value = true))
// 行为：进入页面或 query 变化时若带 `?create=1` 则执行一次，随后用 replace 移除该参数，
//       避免刷新/后退重复弹窗，也不污染浏览器历史。
// 边界：只负责「打开界面」，不触发任何写请求；权限仍由按钮 v-perm 与后端校验兜底。
// =============================================================================

import { watch } from 'vue';
import { useRoute, useRouter } from 'vue-router';

/**
 * 监听路由 query 中的一次性开关。
 *
 * @param key query 参数名，值为 `'1'` 时触发
 * @param run 触发时执行的动作（应是幂等的界面操作，如打开弹窗）
 */
export function useQueryAction(key: string, run: () => void): void {
  const route = useRoute();
  const router = useRouter();
  watch(
    () => route.query[key],
    (value) => {
      if (value !== '1') return;
      run();
      const rest = { ...route.query };
      delete rest[key];
      void router.replace({ query: rest });
    },
    { immediate: true },
  );
}
