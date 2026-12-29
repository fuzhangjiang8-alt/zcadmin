// =============================================================================
// 前端入口
//
// 职责：注册组件、指令、路由，挂载应用。业务逻辑一律不写在这里。
//
// 组件注册策略：**按需注册**（不是 `app.use(Antd)` 全量）。
// 全量引入会让首屏多出 ~400KB gzip；按需注册只打进真正用到的组件。
// 新增页面用到新组件时，在这里补一行 —— 这是刻意保留的显式成本。
// =============================================================================

import { createApp } from 'vue';
import type { Plugin } from 'vue';
import {
  Alert,
  AutoComplete,
  Badge,
  Breadcrumb,
  Button,
  Card,
  Checkbox,
  Col,
  ConfigProvider,
  Descriptions,
  Divider,
  Drawer,
  Dropdown,
  Empty,
  Form,
  Input,
  InputNumber,
  Layout,
  Menu,
  Modal,
  Pagination,
  Popconfirm,
  Popover,
  Progress,
  Radio,
  Result,
  Row,
  Select,
  Skeleton,
  Space,
  Spin,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  Upload,
} from 'ant-design-vue';
import 'ant-design-vue/dist/reset.css';
import 'dayjs/locale/zh-cn';
import 'dayjs/locale/en';

import App from './App.vue';
import { router } from './router';
import { i18n } from './i18n';
import { VueQueryPlugin } from '@tanstack/vue-query';
import { setServiceErrorText } from './api/client';
import { queryClient, setUnauthorizedHandler } from './api/query-client';
import { clearSession } from './stores/session';
import { vPerm } from './directives/perm';
import './styles.css';

setServiceErrorText(reason => i18n.global.t(`serviceUnavailable.${reason}`));
const app = createApp(App);

// 按需注册：每个组件自带其子组件（如 Layout 会注册 Header/Sider/Content）
const antdComponents: Plugin[] = [
  Alert,
  AutoComplete,
  Badge,
  Breadcrumb,
  Button,
  Card,
  Checkbox,
  Col,
  ConfigProvider,
  Descriptions,
  Divider,
  Drawer,
  Dropdown,
  Empty,
  Form,
  Input,
  InputNumber,
  Layout,
  Menu,
  Modal,
  Pagination,
  Popconfirm,
  Popover,
  Progress,
  Radio,
  Result,
  Row,
  Select,
  Skeleton,
  Space,
  Spin,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
  Upload,
];
antdComponents.forEach((component) => app.use(component));

// 全局指令：按钮级权限
app.directive('perm', vPerm);

app.use(router);

// 401 统一出口：会话被服务端撤销（过期/被注销/异地登录）后任一查询或变更报 401，
// 先清内存身份与全部缓存再跳登录，避免页面壳留在已失效会话上逐个弹错。
setUnauthorizedHandler(() => {
  clearSession();
  if (router.currentRoute.value.name !== 'login') {
    void router.replace({ name: 'login' }).catch(() => undefined);
  }
});

// 服务端状态统一走 vue-query（见 docs/adr/0003）
app.use(VueQueryPlugin, { queryClient });
app.use(i18n);
app.mount('#app');
