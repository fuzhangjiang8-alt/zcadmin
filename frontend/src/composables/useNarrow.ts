// 统一侧栏和用户行的窄屏断点，跨断点时更新布局，不重挂页面或清空表单。
import { onBeforeUnmount, ref } from 'vue';

/** 返回当前窗口是否为窄屏；组件卸载时自动解除监听。 */
export function useNarrow() {
  const query = window.matchMedia('(max-width: 768px)');
  const narrow = ref(query.matches);
  function update(event: MediaQueryListEvent) {
    narrow.value = event.matches;
  }
  query.addEventListener('change', update);
  onBeforeUnmount(() => query.removeEventListener('change', update));
  return narrow;
}
