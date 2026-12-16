# ADR-0016：前端 Lint 与浏览器 E2E 工具链选型

- 状态：已采纳（2026-12-16，P1-6/P2-1 落地：oxlint + Playwright 冒烟）
- 相关代码：`frontend/.oxlintrc.json`、`frontend/playwright.config.ts`、`frontend/e2e/`、`.github/workflows/e2e.yml`
- 相关文档：[商业级中台全面优化方案](../商业级中台全面优化方案-2026-12-16.md)（P2-1）

## 背景

前端原先无静态 Lint 脚本，Node 单测无法覆盖 DOM 渲染与交互；同时无浏览器级回归，页面级缺陷只能靠人工冒烟发现。

## 决策

1. **Lint 选 oxlint**（Rust 实现、无运行时依赖、与现有 Vite 栈同源）：`npm run lint`（`oxlint src`）；correctness/suspicious 类别为 warn 级别——错误级问题阻断、存量警告（如闭包修改的循环条件误报）仅提示，避免为清零警告大面积改动无关代码。
2. **E2E 选 Playwright**（`@playwright/test`，Chromium 单项目起步）：配置见 `playwright.config.ts`（`E2E_BASE_URL` 指向本地 compose 或预发环境）。门禁分级：
   - PR：仅 `npm test`（Node 内置测试）+ `npm run build`（含 vue-tsc）+ lint；
   - 夜间/手动：`e2e.yml` 拉起整栈跑冒烟；真实登录旅程用例待专用测试库夹具就绪后加入，不以无栈环境强推 PR 门禁。

## 影响与回滚

- 新增 devDependencies：`oxlint`、`@playwright/test`（均不进生产 bundle）；
- 回滚：删除两项 devDependency 与 lint/e2e 脚本即可，业务代码零影响。
