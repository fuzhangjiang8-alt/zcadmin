// WebSocket 只负责触发控制台重新读取，不在 URL 中携带凭据。
part of '../api_client.dart';

/// 与当前会话绑定的单设备订阅。凭据失效或页面关闭后停止重连。
extension DeviceEvents on ApiClient {
  /// 开启只读刷新，返回关闭方法。网络失败保留原轮询，最多每 30 秒重试。
  VoidCallback watchDevice(String id, VoidCallback changed) {
    final cookie = _cookie;
    if (cookie == null) return () {};
    final base = Uri.parse(apiBase);
    if (base.scheme != 'https' && !kDebugMode) return () {};
    final uri = Uri.parse('$apiBase/api/iot/devices/$id/events')
        .replace(scheme: base.scheme == 'https' ? 'wss' : 'ws');
    WebSocket? socket;
    Timer? reconnect;
    Timer? pending;
    int delay = 1;
    bool closed = false;
    bool active() => !closed && _cookie == cookie;

    void refresh() {
      if (!active()) return;
      pending ??= Timer(const Duration(milliseconds: 150), () {
        pending = null;
        if (active()) changed();
      });
    }

    Future<void> connect() async {
      if (!active()) return;
      try {
        final ws = await WebSocket.connect(uri.toString(),
            headers: {'Cookie': cookie, 'X-ZC-Native': '1'});
        if (!active()) {
          await ws.close();
          return;
        }
        socket = ws;
        delay = 1;
        refresh();
        await for (final event in ws) {
          if (!active()) break;
          if (event == 'changed') refresh();
        }
      } on IOException {
        // 网络切换或网关未升级时，由周期读取保持可用。
      } on TimeoutException {
        // 独立退避，不重放操作。
      } finally {
        socket = null;
        if (active()) {
          reconnect = Timer(Duration(seconds: delay), connect);
          delay = math.min(30, delay * 2);
        }
      }
    }

    unawaited(connect());
    return () {
      closed = true;
      pending?.cancel();
      reconnect?.cancel();
      unawaited(socket?.close());
    };
  }
}
