part of '../api_client.dart';

/// IM 与 IoT 的移动端业务接口，保持与 Web 插件同一套 HTTP 契约。
extension OperationsApi on ApiClient {
  /// 按页搜索本人会话或通讯录；未读筛选仅用于会话。
  Future<Map<String, dynamic>> imPeers(
          {bool unreadOnly = false,
          bool directory = false,
          int page = 1,
          String query = ''}) =>
      operationsObject(
          '/api/im/peers?page=$page&directory=$directory&unread_only=$unreadOnly&q=${Uri.encodeQueryComponent(query)}');

  /// 查看指定会话，比当前最早序号更早的消息由服务端按时间正序返回。
  Future<Map<String, dynamic>> imMessages(String peer, {int? before}) {
    final path = '/api/im/peers/$peer/messages';
    return operationsObject(before == null ? path : '$path?before=$before');
  }

  /// 发送一条可重试的幂等文本消息。
  Future<void> sendIm(String peer, String body, String clientId) =>
      operationsPost('/api/im/peers/$peer/messages', {
        'client_id': clientId,
        'body': body,
      });

  /// 仅确认调用者选择的入站消息，不能把并发到达的新消息标为已读。
  Future<void> readIm(String peer, String id) =>
      operationsPost('/api/im/peers/$peer/read', {
        'ids': [id]
      });

  /// 撤回本人两分钟内发送的消息。
  Future<void> recallIm(String id) =>
      operationsPost('/api/im/messages/$id/recall', {});

  /// 查询历史告警。
  Future<Map<String, dynamic>> iotAlarms(
          {String status = 'all', int page = 1}) =>
      operationsObject('/api/iot/alarms?page=$page&status=$status');

  /// 查询设备列表。
  Future<Map<String, dynamic>> iotDevices(
          {bool alarms = false, int page = 1, String query = ''}) =>
      operationsObject(
          '/api/iot/devices?page=$page&alarms=$alarms&q=${Uri.encodeQueryComponent(query)}');

  /// 查询设备心跳、已授权版本及最近指令。
  Future<Map<String, dynamic>> deviceConsole(String id) =>
      operationsObject('/api/iot/devices/$id/console');

  /// 提交绝对设定值，网络重试复用同一请求号。
  Future<void> sendDeviceCommand(String id, String kind, String argument, String requestId) =>
      operationsPost('/api/iot/devices/$id/commands',
        {'request_id': requestId, 'kind': kind, 'argument': argument});

  /// 审批语音申请或撤销尚未领取的任务。
  Future<void> decideDeviceCommand(String id, String job, bool approve) =>
      operationsPost('/api/iot/devices/$id/commands/$job/decision?approve=$approve', {});

  /// 查询设备近期读数。
  Future<List<Map<String, dynamic>>> iotReadings(String id) =>
      operationsList('/api/iot/devices/$id/readings');

  /// 确认指定活动告警。
  Future<void> ackIot(String device, String alarm) =>
      operationsPost('/api/iot/devices/$device/alarms/$alarm/ack', {});

  /// 录入一次测量值。
  Future<void> recordIot(String device, double value, String requestId) =>
      operationsPost('/api/iot/devices/$device/readings', {
        'request_id': requestId,
        'value': value,
      });
}
