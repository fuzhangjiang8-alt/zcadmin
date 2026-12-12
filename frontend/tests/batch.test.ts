import { test } from 'node:test';
import assert from 'node:assert/strict';
import { settleBatch } from '../src/api/batch.ts';

test('批量请求限制并发且保留逐项结果', async () => {
  let active = 0;
  let peak = 0;
  const results = await settleBatch([1, 2, 3, 4, 5], async (item) => {
    active += 1;
    peak = Math.max(peak, active);
    await new Promise((resolve) => setTimeout(resolve, 2));
    active -= 1;
    if (item === 3) throw new Error('expected');
    return item * 2;
  }, 2);

  assert.equal(peak, 2);
  assert.deepEqual(results.map((result) => result.status), [
    'fulfilled',
    'fulfilled',
    'rejected',
    'fulfilled',
    'fulfilled',
  ]);
});
