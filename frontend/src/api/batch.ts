/**
 * 批量请求辅助：限制并发数量，避免用户一次选择大量记录时耗尽浏览器连接和服务端并发额度。
 */

/** 执行一组异步操作并返回与输入一一对应的 settled 结果。 */
export async function settleBatch<T>(
  items: readonly T[],
  operation: (item: T) => Promise<unknown>,
  concurrency = 4,
): Promise<PromiseSettledResult<unknown>[]> {
  const limit = Math.max(1, Math.floor(concurrency));
  const results: PromiseSettledResult<unknown>[] = Array.from({ length: items.length });
  let cursor = 0;

  async function worker(): Promise<void> {
    while (cursor < items.length) {
      const index = cursor++;
      try {
        results[index] = { status: 'fulfilled', value: await operation(items[index]) };
      } catch (reason) {
        results[index] = { status: 'rejected', reason };
      }
    }
  }

  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, () => worker()));
  return results;
}
