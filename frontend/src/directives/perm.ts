// =============================================================================
// v-perm 指令：按钮级权限
//
// 用法：
//   <a-button v-perm="'system:user:add'">新建用户</a-button>
//
// 行为：无权限时**摘除 DOM 节点**（而不是隐藏，隐藏容易被误认为可用）；
// 权限变化时在 updated 复评——恢复权限则把节点挂回原父节点（父节点引用
// 暂存于 WeakMap，不在元素上留标记，避免污染 DOM）。
//
// 重要：前端权限只影响"看不看得见"，不是安全边界。
//       后端每个写接口都必须独立校验（见 kernel/src/system.rs 的 require_perm）。
// =============================================================================

import type { Directive } from 'vue';
import { hasPerm } from '../stores/session';

/** 被摘除节点原父节点暂存（节点被回收时 WeakMap 自动清理）。 */
const parents = new WeakMap<HTMLElement, Node>();

export const vPerm: Directive<HTMLElement, string> = {
  mounted(el, binding) {
    const code = binding.value;
    if (code && !hasPerm(code) && el.parentNode) {
      parents.set(el, el.parentNode);
      el.parentNode.removeChild(el);
    }
  },
  updated(el, binding) {
    const code = binding.value;
    const allowed = !code || hasPerm(code);
    if (allowed) {
      const parent = parents.get(el);
      if (parent && !el.isConnected) {
        parent.appendChild(el);
        parents.delete(el);
      }
    } else if (el.isConnected && el.parentNode) {
      parents.set(el, el.parentNode);
      el.parentNode.removeChild(el);
    }
  },
};
