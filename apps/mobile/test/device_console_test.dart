// 移动端控制台只模拟 API，验证能力、人工确认和发往目标设备的绝对值。
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:zcadmin_mobile/api_client.dart';
import 'package:zcadmin_mobile/ui/device_console.dart';

class _BoardApi extends ApiClient {
  final writes = <Map<String, dynamic>>[];
  @override
  bool can(String code) => code == 'iot:device:control';
  @override
  Future<Map<String, dynamic>> operationsObject(String path) async {
    expect(path, '/api/iot/devices/a/console');
    return {
      'health': {
        'online': true,
        'heartbeat_at': '2026-12-29T12:00:00Z',
        'battery': 0,
        'rssi': -55,
        'firmware': '1.0',
        'board': 'test',
        'capabilities': ['light', 'logo']
      },
      'jobs': [],
      'releases': [],
    };
  }

  @override
  Future<void> operationsPost(String path, Map<String, dynamic> body) async {
    expect(path, '/api/iot/devices/a/commands');
    writes.add(body);
  }
}

void main() {
  testWidgets('仅显示授权能力，点击不会立即发送，确认后发送一次', (tester) async {
    final api = _BoardApi();
    await tester.pumpWidget(MaterialApp(
        home: Scaffold(
            body: DeviceConsole(
                api: api, device: const {'id': 'a', 'name': '测试设备'}))));
    await tester.pumpAndSettle();
    expect(find.textContaining('电量 0%'), findsOneWidget);
    expect(find.text('标志图案'), findsNothing);
    expect(find.text('继电器'), findsNothing);
    await tester.tap(find.text('灯光'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('开启'));
    await tester.pumpAndSettle();
    expect(api.writes, isEmpty);
    await tester.tap(find.text('确认'));
    await tester.pumpAndSettle();
    expect(api.writes.single['argument'], 'on');
    expect(api.writes.single['kind'], 'light');
    expect(api.writes.single['request_id'], isNotEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
