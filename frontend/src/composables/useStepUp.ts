// =============================================================================
// 全局 Step-Up 二次验证（P1-6）：敏感操作认证过期时弹出验证框，验证后由调用方显式重试。
//
// 设计要点：
// - 不在 api/client 层自动重放请求（非幂等写请求自动重放是危险行为，见 AGENTS.md）；
// - 调用方以 `runWithStepUp(() => 原操作)` 包裹：首次抛 sys.auth.step_up_required 时
//   打开弹窗，验证通过后才由同一编排函数重新执行原操作一次；
// - 并发触发共享同一等待（同一 resolver），避免多弹窗叠加。
// =============================================================================

import { ref } from 'vue';
import { ApiError } from '../api/client';

/** 弹窗是否可见（StepUpModal 与本组合式逻辑共享同一引用）。 */
export const stepUpVisible = ref(false);

let pending: ((ok: boolean) => void) | null = null;
let pendingPromise: Promise<boolean> | null = null;

/** 验证成功：关闭弹窗并放行等待中的操作。 */
export function completeStepUp(): void {
  stepUpVisible.value = false;
  pending?.(true);
  pending = null;
  pendingPromise = null;
}

/** 用户取消：关闭弹窗，等待中的操作收到原始错误码。 */
export function cancelStepUp(): void {
  stepUpVisible.value = false;
  pending?.(false);
  pending = null;
  pendingPromise = null;
}

/** 打开验证框并等待结果（并发调用复用同一 Promise）。 */
function requestStepUp(): Promise<boolean> {
  if (!pendingPromise) {
    pendingPromise = new Promise<boolean>((resolve) => {
      pending = resolve;
    });
  }
  stepUpVisible.value = true;
  return pendingPromise;
}

/**
 * 带 Step-Up 的操作编排：原操作 → 如需二次验证则弹窗 → 通过后原操作重新执行一次。
 * 非 Step-Up 错误原样抛出；用户取消时抛出原始错误。
 */
export async function runWithStepUp<T>(action: () => Promise<T>): Promise<T> {
  try {
    return await action();
  } catch (error) {
    if (!(error instanceof ApiError) || error.code !== 'sys.auth.step_up_required') {
      throw error;
    }
    const ok = await requestStepUp();
    if (!ok) {
      throw error;
    }
    return action();
  }
}

/** 组合式入口（保持与其它 composables 一致的调用形态）。 */
export function useStepUp() {
  return { visible: stepUpVisible, runWithStepUp, completeStepUp, cancelStepUp };
}
