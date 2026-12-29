// 只接收同源刷新信号。连接失败时原有 vue-query 轮询继续工作。
import { onBeforeUnmount, onMounted, ref } from 'vue';

/** 订阅单设备，合并短时间重复事件。返回连接状态，组件卸载后不再重连。 */
export function useDeviceEvents(path: string, refresh: () => void) {
  const connected = ref(false);
  let ws: WebSocket | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let debounce: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let delay = 1000;

  function changed() {
    if (debounce || stopped) return;
    debounce = setTimeout(() => {
      debounce = undefined;
      if (!stopped) refresh();
    }, 150);
  }

  function retry() {
    connected.value = false;
    if (stopped) return;
    timer = setTimeout(open, delay);
    delay = Math.min(delay * 2, 30000);
  }

  function open() {
    if (stopped || typeof WebSocket === 'undefined') return;
    const url = new URL(path + '/events', location.origin);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    try {
      ws = new WebSocket(url);
    } catch {
      retry();
      return;
    }
    ws.addEventListener('open', () => {
      connected.value = true;
      delay = 1000;
      changed();
    });
    ws.addEventListener('message', event => { if (event.data === 'changed') changed(); });
    ws.addEventListener('close', retry);
  }

  onMounted(open);
  onBeforeUnmount(() => {
    stopped = true;
    clearTimeout(timer);
    clearTimeout(debounce);
    ws?.close();
  });
  return connected;
}
