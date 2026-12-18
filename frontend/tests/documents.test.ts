// 文档检索和 Markdown 行为回归；不依赖浏览器或服务端。
import test from 'node:test';
import assert from 'node:assert/strict';
import { directory } from '../src/i18n/document-names.ts';
import { article, categories, destination, parseMarkdown, searchArticles } from '../src/features/documents/markdown.ts';

test('代码块内的标题不入目录，显式锚点和同名标题分别定位', () => {
  const doc = article({ path: 'a.md', content: '# 说明\n~~~sql\n# ignored\n~~~\n<a id="schema-User"></a>\n\n### 用户\n## 标题\n## 标题' });
  assert.deepEqual(doc.headings.map(h => h.id), ['说明', 'schema-User', '标题', '标题-1']);
});
test('生成表格保留转义竖线，明确区分列表与引用', () => {
  const blocks = parseMarkdown('| 字段 | 说明 |\n| --- | --- |\n| a | a\\|b |\n\n- item\n> note');
  assert.deepEqual(blocks.map(b => b.kind), ['table','list','quote']);
  assert.deepEqual(blocks[0], { kind:'table', rows:[['字段','说明'], ['a','a|b']] });
});
test('文档内跳转支持上级同库路径，禁止外部协议、目录逃逸和未知文件', () => {
  const paths = new Set(['adr/rule.md','接口.md']);
  assert.deepEqual(destination('adr/rule.md','../接口.md#GET',paths), { path: '接口.md', id:'GET' });
  for (const href of ['../../接口.md','javascript:alert(1)','//example.test','%ZZ','../unknown.md']) {
    assert.equal(destination('adr/rule.md',href,paths), undefined);
  }
});
test('检索按标题优先、正文按章节去重；目录未登记的文档也可阅读', () => {
  const docs = [article({path: directory,content:'# 文档目录\n## 常用参考\n- [说明](a.md)'}),
    article({path:'a.md',content:'# 示例\n## 详情\nUserVo UserVo'}),article({path:'b.md',content:'# UserVO'})];
  assert.deepEqual(searchArticles(docs,'uservo').map(x => x.id), ['uservo', '详情']);
  assert.deepEqual(categories(docs,'其他',directory).map(g => g.name),['常用参考','其他']);
});
