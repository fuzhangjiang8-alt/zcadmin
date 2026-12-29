// 账单金额上限、请求编号和下载错误处理，真实并发由内核的 PostgreSQL 测试负责。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { entryLimit, newEntryId } from '../src/features/tenants/bill-entry.ts';
import { ApiError, http } from '../src/api/client.ts';

test('只允许按整数分登记剩余应收或净收款退款，异常余额不能继续录入', () => {
  const bill = { totalCents: 100, paidCents: 60 };
  assert.equal(entryLimit(bill, false), 40);
  assert.equal(entryLimit(bill, true), 60);
  for (const paidCents of [-1, 200, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    assert.equal(entryLimit({ ...bill, paidCents }, true), 0);
  }
  assert.equal(entryLimit({ ...bill, paidCents: 0 }, true), 0);
});

test('新表单各自使用独立 UUID', () => {
  const a = newEntryId();
  assert.match(a, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  assert.notEqual(a, newEntryId());
});

test('GET 导出传递取消信号、保留 422 错误，不保存失败响应', async t => {
  const { signal } = new AbortController();
  t.mock.method(globalThis, 'fetch', async (_path: string, init: RequestInit) => {
    assert.equal(init.method, 'GET');
    assert.equal(init.credentials, 'include');
    assert.equal(init.signal, signal);
    return Response.json({ code: 'sys.validation.invalid', detail: 'limit' }, { status: 422 });
  });
  await assert.rejects(http.getBlob('/bills', signal), (e: unknown) => e instanceof ApiError && e.status === 422 && e.message === 'limit');
});
