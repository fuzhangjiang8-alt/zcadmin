# ADR-0007：菜单图标统一用 @ant-design/icons-vue，不引入独立图标库

- 状态：已采纳（2026-11-27）
- 相关代码：`frontend/src/components/layout/menu-icons.ts`、`frontend/package.json`、`frontend/src/components/layout/AppSider.vue`、`frontend/src/views/HomeView.vue`、`frontend/src/views/AuditLogsView.vue`
- 相关规范：[02 前端 §0 UI 选型与封装边界](../02-前端架构.md#0-ui-选型与封装边界)

## 背景

侧边栏菜单此前**只渲染文字标题**（`{{ item.title }}`），后端 `sys_menu.icon` 里返回的字符串 key 在前端没有任何映射，等于字段空转：菜单没有视觉锚点，首页与审计页也只用了零散的内联图形，风格不统一。

后端存的是图标 key（如 `home` / `team`），不是前端组件名，因此需要一个「key → 组件」的解析层，并明确图标来源，避免后续各页面各引一套。

## 决策

1. 图标来源统一为 **`@ant-design/icons-vue`**，并在 `frontend/package.json` 中声明为**直接依赖**。
2. 该包本就是 `ant-design-vue@4.2.6` 的依赖（`^7.0.0`，实际安装 7.0.1）。本次只是把既有的传递依赖提升为显式直接依赖——`package-lock.json` 中仅根 `dependencies` 增加一行，**依赖树没有新增包**。
3. 解析集中在一个文件 `components/layout/menu-icons.ts`：顺序为 `icon key → 路径 → 默认图标`，未知 key **静默降级**而不是抛错，避免一个脏数据让整个菜单渲染失败。
4. 新增图标只需在 `ICON_BY_KEY` / `ICON_BY_PATH` 两个映射表各补一行，不在页面里 import 图标。

## 备选方案

| 方案 | 不选原因 |
|---|---|
| 手写内联 SVG | 每个图标都要维护 path，视觉风格难统一，新增菜单就得改布局组件 |
| 引入 `lucide-vue-next` / `unplugin-icons` | 等于引入第二套图标体系与额外构建插件，视觉风格与 antd 不一致，违反「单一 UI 库」边界 |
| 只用传递依赖、不写进 `package.json` | 依赖 hoisting 或 antd 升级后可能静默失效，属于隐性依赖 |
| 不做图标 | 菜单靠纯文字区分层级，导航成本高；后端 icon 字段继续空转 |

## 影响

- **不增加依赖树体积**：锁文件零新增包，前端包体不因本 ADR 变大；具体图标组件按需 import，由 Vite 在打包时 tree-shake。
- 前端多一个纯函数映射模块，`icon key → 组件`、`路径 → 组件` 都有 Node 单测覆盖（`frontend/tests/menu.test.ts`）。
- 边界：只解析「key/path → 组件」，不承担菜单结构、权限、排序与导航。
- 图标语义由后端 `sys_menu.icon` 与前端映射表共同约定，新增 key 需前后端同轮次补齐，否则回退到默认图标（不报错，但会看不出差异）。

## 回滚

移除 `menu-icons.ts` 中的图标 import 与两个映射表、改为默认图标即可；从 `package.json` 删除该依赖后，antd 仍会以传递依赖形式保留它，既有组件不受影响。
