// 站内聊天路由由插件清单和后端权限共同控制。
import type { FrontendPlugin } from '../types';
import { PERMS } from '../../permissions';

/** 站内聊天的按需加载入口及工作台快捷操作。 */
export const imPlugin: FrontendPlugin = {
  id: 'im',
  routes: [{
    path: 'im/messages', name: 'im-messages',
    component: () => import('./ImView.vue'),
    meta: { perm: PERMS.MESSAGE_LIST },
  }],
  actions: [{ key: 'im-messages', labelKey: 'im.title', perm: PERMS.MESSAGE_LIST, to: { name: 'im-messages' } }],
};
