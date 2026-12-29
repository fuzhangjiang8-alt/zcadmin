// 小智串口接收。仅提取受限的型号和 SRAM 数值，不展示或持久化原始日志。
export const memoryMetric = 'free_sram';
export const upperLimit = 1024 * 1024;
export const sampleInterval = 60_000;

export interface Observation {
  sku?: string;
  chip?: string;
  free?: number;
}

/** 仅识别小智和 ESP 启动日志中的白名单字段，屏蔽控制符和串口中的其它信息。 */
export function parseObservation(raw: string): Observation | undefined {
  const line = raw.replaceAll('\x1b', '').replace(/\[[\d;]*m/g, '').trim();
  const heap = /\bSystemInfo:\s*free sram:\s*(\d{1,7})\s+minimal sram:\s*(\d{1,7})$/i.exec(line);
  if (heap && +heap[1] <= upperLimit && +heap[2] <= +heap[1]) return { free: +heap[1] };
  const sku = /\bBoard:\s+UUID=[\da-f-]{36}\s+SKU=([a-z0-9._-]{1,64})$/i.exec(line);
  if (sku) return { sku: sku[1] };
  const chip = /^(?:ESP-ROM:|I \(\d+\) boot: )esp32(?:[-_]?([schp]\d{1,2}))?(?=[-:\s]|$)/i.exec(line);
  if (chip) return { chip: 'ESP32' + (chip[1] ? '-' + chip[1].toUpperCase() : '') };
}

/** 分片解码，超长行整行丢弃，断开时不拼接下一台设备的数据。 */
export function createDecoder(receive: (sample: Observation) => void) {
  const decoder = new TextDecoder();
  let pending = '';
  let skip = false;
  return (bytes: Uint8Array) => {
    const parts = decoder.decode(bytes, { stream: true }).split('\n');
    for (const [index, part] of parts.entries()) {
      if (pending.length + part.length > 512) skip = true;
      if (!skip) pending += part;
      if (index === parts.length - 1) break;
      const item = !skip && parseObservation(pending);
      if (item) receive(item);
      pending = '';
      skip = false;
    }
  };
}

// 浏览器只申请用户选择的端口，不提供写入、切换控制线或自动连接能力。
interface Port {
  open(options: { baudRate: number }): Promise<void>;
  close(): Promise<void>;
  readonly readable: ReadableStream<Uint8Array> | null;
}

export interface SerialPicker {
  requestPort(): Promise<Port>;
}

/** 用户点击后才调用。中止时取消读取，等待锁释放后关闭串口。 */
export async function listen(picker: SerialPicker, signal: AbortSignal, ready: () => void,
  receive: (sample: Observation) => void) {
  const port = await picker.requestPort();
  if (signal.aborted) return;
  await port.open({ baudRate: 115200 });
  try {
    if (signal.aborted) return;
    const reader = port.readable?.getReader();
    if (!reader) throw new Error('serial.unavailable');
    const cancel = () => { void reader.cancel().catch(() => undefined); };
    signal.addEventListener('abort', cancel, { once: true });
    try {
      const decode = createDecoder(receive);
      ready();
      while (!signal.aborted) {
        const { done, value } = await reader.read();
        if (done || signal.aborted) break;
        decode(value);
      }
    } finally {
      signal.removeEventListener('abort', cancel);
      reader.releaseLock();
    }
  } finally { await port.close(); }
}
