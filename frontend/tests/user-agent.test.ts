// User-Agent 展示归类测试：常见浏览器、非浏览器客户端与空值。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatUserAgent, parseUserAgent, operationSource, sessionSource } from '../src/utils/user-agent.ts';

const CHROME_WIN = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36';
const EDGE_WIN = `${CHROME_WIN} Edg/120.0.2210.91`;
const SAFARI_IOS = 'Mozilla/5.0 (iPhone; CPU iPhone OS 17_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.1 Mobile/15E148 Safari/604.1';
const FIREFOX_MAC = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 14.1; rv:121.0) Gecko/20100101 Firefox/121.0';

test('主流浏览器提取名称、主版本与系统', () => {
  assert.equal(formatUserAgent(CHROME_WIN), 'Chrome 120 · Windows 10/11');
  assert.equal(formatUserAgent(EDGE_WIN), 'Edge 120 · Windows 10/11');
  assert.equal(formatUserAgent(SAFARI_IOS), 'Safari 17 · iOS');
  assert.equal(formatUserAgent(FIREFOX_MAC), 'Firefox 121 · macOS');
});

test('非浏览器客户端回落为首段产品名', () => {
  assert.deepEqual(parseUserAgent('curl/8.4.0'), { browser: 'curl/8.4.0', os: '' });
  assert.equal(formatUserAgent('node'), 'node');
});

test('空值统一显示占位符', () => {
  assert.equal(formatUserAgent(null), '-');
  assert.equal(formatUserAgent('   '), '-');
});

test('会话来源区分原生应用、手机浏览器、旧客户端和不一致标识', () => {
  for (const os of ['Android', 'iOS']) assert.equal(sessionSource('ZcMobile/1 (' + os + ')'), 'mobile');
  for (const os of ['Windows', 'macOS', 'Linux']) assert.equal(sessionSource('ZcDesktop/1 (' + os + ')'), 'desktop');
  assert.equal(formatUserAgent('ZcDesktop/1 (Windows)'), 'Flutter · Windows');
  for (const ua of [SAFARI_IOS, CHROME_WIN, FIREFOX_MAC]) assert.equal(sessionSource(ua), 'browser');
  for (const ua of [null, '', 'Dart/3.5 (dart:io)', 'ZcDesktop/1 (Android)', 'curl/8.4.0', 'Fake ZcMobile/1 (iOS)']) {
    assert.equal(sessionSource(ua), 'unknown');
  }
});

test('操作来源只读白名单摘要，区分会话、未识别和未采集', () => {
  for (const value of ['mobile', 'desktop', 'browser', 'api', 'unknown']) {
    assert.equal(operationSource({ requestOrigin: value }), value);
  }
  for (const detail of [null, {}, { userAgent: CHROME_WIN }, { requestOrigin: 'forged' }]) {
    assert.equal(operationSource(detail), 'unrecorded');
  }
});
