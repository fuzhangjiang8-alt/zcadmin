// User-Agent 展示归类测试：常见浏览器、非浏览器客户端与空值。
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { formatUserAgent, parseUserAgent } from '../src/utils/user-agent.ts';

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
