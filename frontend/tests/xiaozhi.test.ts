// 串口解析、敏感字段过滤和读锁释放的离线回归。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createDecoder, listen, parseObservation } from '../src/plugins/iot/xiaozhi.ts';

test('分片、颜色及多行输入只产生白名单数值和型号', () => {
  const values: unknown[] = [];
  const decode = createDecoder(v => values.push(v));
  const bytes = new TextEncoder();
  decode(bytes.encode('ESP-ROM:esp32s3-20210327\r\nI (83) Board: UUID=12345678-1234-1234-1234-123456789abc SKU=sample-v1\n'));
  decode(bytes.encode('other private data\n\x1b[0;32mI (201) SystemInfo: free sr'));
  decode(bytes.encode('am: 31234 minimal sram: 20000\x1b[0m\r\n'));
  assert.deepEqual(values, [{ chip: 'ESP32-S3' }, { sku: 'sample-v1' }, { free: 31234 }]);
});

test('拒绝不可能的数值、非系统日志和超长行，下一条可恢复', () => {
  const log = 'SystemInfo: free sram: 123 minimal sram: 65';
  for (const raw of ['free sram: 1 minimal sram: 0', log + ' other', log.replace('123', '1'), log.replace('123', '9999999')]) {
    assert.equal(parseObservation(raw), undefined);
  }
  const data: unknown[] = [];
  const send = createDecoder(x => data.push(x));
  send(new TextEncoder().encode('x'.repeat(513) + ' ' + log + '\n' + log + '\n'));
  assert.deepEqual(data, [{ free: 123 }]);
});

test('用户停止后先取消挂起的读取再释放端口', async () => {
  const events: string[] = [];
  const abort = new AbortController();
  const stream = new ReadableStream<Uint8Array>({ cancel() { events.push('cancel'); } });
  await listen({ requestPort: async () => ({
    readable: stream, open: async opts => { assert.equal(opts.baudRate, 115200); },
    close: async () => { assert.equal(stream.locked, false); events.push('close'); },
  }) }, abort.signal, () => queueMicrotask(() => abort.abort()), () => assert.fail());
  assert.deepEqual(events, ['cancel', 'close']);
});
