// 使用仓库真实 Markdown 和模拟身份，检查管理员阅读与未授权路由拦截；不访问业务库。
import { test, expect } from '@playwright/test';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { mock, ok } from './system-mock';

test.use({ channel: process.env.E2E_CHANNEL || undefined });
const root = join(process.cwd(), '..', 'docs');
const docs = readdirSync(root, { recursive: true, encoding: 'utf8' }).filter(p => p.endsWith('.md'))
  .map(path => ({ path: path.replaceAll('\\','/'), content: readFileSync(join(root,path), 'utf8') }));

test('目录、接口锚点、全文命中、分享定位和移动端大纲', async ({ page }) => {
  await mock(page);
  await page.route('**/api/system/documents', route => ok(route, docs));
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/system/documents');
  await expect(page.locator('article h1')).toHaveText('文档目录');
  await expect(page.locator('article li a')).toHaveCount(docs.length - 1);
  await page.locator('article').getByRole('link', {name:'接口文档'}).click();
  await expect(page.locator('article h1')).toHaveText('接口文档');
  expect(await page.locator('.outline .box').evaluate(el => el.clientHeight)).toBeLessThan(56);
  await page.locator('article').getByRole('link', {name:'GET /api/system/users',exact:true}).click();
  await expect(page.locator('[data-section="get-api-system-users"]')).toBeInViewport();
  await page.keyboard.press('/');
  const search = page.locator('.find-row input');
  await search.fill('sys_user_identity');
  await page.locator('.hit').filter({ hasText: 'sys.sys_user_identity' }).first().click();
  await expect(page.locator('article h3 mark').first()).toBeVisible();
  await expect(page.locator('article h1')).toHaveText('数据库表文档');
  await page.reload();
  await expect(page.locator('[data-section="table-sys-sys_user_identity"]')).toBeInViewport();
  await page.setViewportSize({width:390,height:844});
  await page.getByRole('button',{name:'本页大纲'}).click();
  await page.locator('.outline input').fill('sys.sys_user_identity');
  await page.locator('.outline nav button').first().click();
  await expect(page.locator('.outline')).toBeHidden();
  expect(await page.locator('.library-shell').evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
});

test('普通审计用户直达文档页被拦截，不请求正文',async ({page}) => {
  await mock(page, ['system:audit:list']);
  let requests = 0;
  await page.route('**/api/system/documents', route => { requests++; return ok(route, []); });
  await page.goto('/system/documents');
  await expect(page).toHaveURL(/\/403$/);
  expect(requests).toBe(0);
});

test('从菜单进入，代码块与原始 HTML 仅显示内容，专注阅读和返回可用', async ({page}) => {
  await mock(page);
  await page.route('**/api/system/menus', route => ok(route, [{id:'s',path:'/system',title:'系统管理',icon:'setting',children:[
    {id:'users',path:'/system/users',title:'用户管理',icon:'team',children:[]},
    {id:'doc',path:'/system/documents',title:'系统文档',icon:'book',children:[]},
  ]}]));
  await page.route('**/api/system/documents', route => ok(route, [
    {path:'文档目录.md',content:'# 文档目录\n## 常用参考\n- [示例](example.md)'},
    {path:'example.md',content:'# 示例\n## 预览\n<strong>原样显示</strong>\n\n~~~sql\nSELECT 1;\n~~~'},
  ]));
  await page.goto('/system/users');
  await page.getByText('系统文档',{exact:true}).first().click();
  await page.locator('article a').first().click();
  await expect(page.locator('article p')).toHaveText('<strong>原样显示</strong>');
  await expect(page.locator('article pre')).toHaveText('SELECT 1;');
  await page.getByRole('button',{name:'专注阅读'}).click();
  await expect(page.locator('.files')).toBeHidden();
  await page.getByRole('button',{name:'退出专注'}).click();
  await page.goBack();
  await expect(page.locator('article h1')).toHaveText('文档目录');
});
