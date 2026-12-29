// 设备监测路由由插件清单和后端权限共同控制。
import type { FrontendPlugin } from '../types';
import { PERMS } from '../../permissions';

/** 设备监测的按需加载入口及工作台快捷操作。 */
export const iotPlugin: FrontendPlugin = {
  id: 'iot',
  routes: [{
    path: 'iot/devices', name: 'iot-devices',
    component: () => import('./IotView.vue'),
    meta: { perm: PERMS.DEVICE_LIST },
  }],
  actions: [{ key: 'iot-devices', labelKey: 'iot.title', perm: PERMS.DEVICE_LIST, to: { name: 'iot-devices' } }],
};
