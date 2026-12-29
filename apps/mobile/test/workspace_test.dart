// 工作台布局回归：模拟服务端数据，不访问实际用户、数据库或安全存储。
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:zcadmin_mobile/api_client.dart';
import 'package:zcadmin_mobile/pages/home_page.dart';
import 'package:zcadmin_mobile/ui/reading_history.dart';
import 'package:zcadmin_mobile/ui/workspace.dart';

/// 仅提供组件测试所需的读写契约，记录写入目标用于断言。
class SampleApi extends ApiClient {
  @override
  bool can(String code) => true;
  final calls = <String>[];
  @override
  Future<Map<String, dynamic>> dashboardSummary() async => {
        'contractAmountCents': 86320000,
        'paidCents': 52000000,
        'remainingCents': 34320000,
        'customerCount': 186,
        'opportunityCount': 48,
        'contractCount': 97,
        'months': [
          for (int i = 0; i < 6; i++)
            <String, dynamic>{
              'month': '2026-${(7 + i).toString().padLeft(2, '0')}',
              'contractCents': [9, 16, 12, 17, 14, 18][i] * 1000000,
              'paymentCents': [5, 8, 7, 10, 9, 13][i] * 1000000
            }
        ]
      };
  @override
  Future<Map<String, dynamic>> operationsObject(String path) async {
    calls.add(path);
    if (path.endsWith('/messages?before=42')) {
      return {
        'items': [
          <String, dynamic>{'seq': 40, 'body': '早上的交接记录', 'mine': false},
          <String, dynamic>{'seq': 41, 'body': '已查看', 'mine': true}
        ],
        'has_next': false
      };
    }
    if (path.endsWith('/messages')) {
      return {
        'has_next': true,
        'items': [
          <String, dynamic>{
            'id': 'message-42',
            'seq': 42,
            'body': '下午的设备巡检安排好了吗？',
            'mine': false,
            'created_at': '2026-12-24T11:03:00'
          },
          <String, dynamic>{
            'seq': 43,
            'body': '已经安排好了，我会把巡检记录发到这里。',
            'mine': true,
            'created_at': '2026-12-24T11:10:00'
          },
        ]
      };
    }
    if (path.startsWith('/api/im/')) {
      return {
        'items': [
          for (final name in ['林晓', '陈远', '沈宁'])
            <String, dynamic>{
              'id': name,
              'username': 'user${name.length}',
              'name': name,
              'active': true,
              'last_at': '2026-12-24T11:10:00',
              'unread': name == '沈宁' ? 3 : 0
            }
        ]
      };
    }
    if (path.contains('/alarms')) return {'items': <Map<String, dynamic>>[]};
    return {
      'items': [
        for (int i = 0; i < 4; i++)
          <String, dynamic>{
            'id': 'd$i',
            'name': '${i + 1} 号仓库',
            'code': 'TEMP-00$i',
            'unit': '°C',
            'metric': '环境温度',
            'last_value': [23.4, 32.6, 31.9, null][i],
            'upper_limit': 30,
            'alarm_id': i == 1 || i == 2 ? 'a$i' : null,
            'ack_at': i == 2 ? '2026-12-24T11:10:00' : null,
            'last_at': i == 3 ? null : '2026-12-24T11:10:00'
          }
      ]
    };
  }

  @override
  Future<List<Map<String, dynamic>>> operationsList(String path) async {
    calls.add(path);
    if (path.contains('/d3/')) return [];
    if (path.contains('/d2/')) {
      return [
        {'value': 30, 'event': 'normal'}
      ];
    }
    return [
      for (final (i, value)
          in [23.4, 30.2, 32.8, 31.2, 29.3, 25.9, 27.4, 25.8, 24.3].indexed)
        {
          'value': value,
          'event': const [
            'cleared',
            'high',
            'high',
            'raised',
            'normal',
            'normal',
            'normal',
            'normal',
            'normal'
          ][i],
          'created_at': '2026-12-24T11:0${8 - i}:00'
        }
    ];
  }

  @override
  Future<void> operationsPost(String path, Map<String, dynamic> body) async {
    calls.add(path);
  }
}

/// 按逻辑像素测试窗口，结束后恢复默认尺寸。
Future<void> resize(WidgetTester t, Size size) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = size;
  addTearDown(t.view.reset);
  await t.pumpAndSettle();
}

void main() {
  testWidgets('向前翻页保留新消息，旧消息按序排列，末页无继续入口', (t) async {
    final api = SampleApi();
    await resize(t, const Size(1280, 720));
    await t.pumpWidget(
        MaterialApp(theme: workspaceTheme(), home: HomePage(api: api)));
    await t.pumpAndSettle();
    await t.tap(find.text('即时通讯'));
    await t.pumpAndSettle();
    await t.tap(find.text('林晓'));
    await t.pumpAndSettle();
    await t.tap(find.text('查看更早消息'));
    await t.pumpAndSettle();
    expect(api.calls.last, '/api/im/peers/林晓/messages?before=42');
    expect(find.text('查看更早消息'), findsNothing);
    expect(t.getTopLeft(find.text('早上的交接记录')).dy,
        lessThan(t.getTopLeft(find.text('已查看')).dy));
    expect(t.getTopLeft(find.text('已查看')).dy,
        lessThan(t.getTopLeft(find.text('下午的设备巡检安排好了吗？')).dy));
  });

  testWidgets('设备趋势使用正确设备编号，支持告警入口、持平值和无数据', (t) async {
    final api = SampleApi();
    await resize(t, const Size(360, 640));
    for (final id in ['d0', 'd2', 'd3']) {
      await t.pumpWidget(MaterialApp(
          theme: workspaceTheme(),
          home: ReadingHistory(key: ValueKey(id), api: api, device: {
            'device_id': id,
            'alarm_id': 'alarm',
            'name': '仓库',
            'unit': '°C',
            'code': 'T-02',
            'metric': '温度',
            'upper_limit': 30
          })));
      await t.pumpAndSettle();
      expect(api.calls.last, '/api/iot/devices/$id/readings');
      expect(
          find.text(switch (id) { 'd0' => '已恢复', 'd2' => '正常', _ => '暂无采样记录' }),
          findsOneWidget);
    }
  });

  testWidgets('聊天切换不串输入，窄屏可返回列表和打开菜单', (t) async {
    final api = SampleApi();
    await resize(t, const Size(1280, 720));
    await t.pumpWidget(
        MaterialApp(theme: workspaceTheme(), home: HomePage(api: api)));
    await t.pumpAndSettle();
    expect(api.calls, isEmpty);
    await t.tap(find.text('即时通讯'));
    await t.pumpAndSettle();
    await t.tap(find.text('通讯录'));
    await t.pumpAndSettle();
    expect(api.calls.last, contains('directory=true'));
    await t.tap(find.text('林晓'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField).last, '只发给林晓');
    await t.tap(find.text('陈远'));
    await t.pumpAndSettle();
    expect(find.text('只发给林晓'), findsNothing);
    await resize(t, const Size(360, 700));
    await t.tap(find.byTooltip('返回会话'));
    await t.pumpAndSettle();
    expect(find.text('林晓'), findsOneWidget);
    await t.tap(find.byTooltip('打开导航'));
    await t.pumpAndSettle();
    await t.tap(find.text('设备监测'));
    await t.pumpAndSettle();
    expect(find.text('全部设备'), findsOneWidget);
  });
  testWidgets('读数取消不残留，无效值不提交，确认状态不重复操作', (t) async {
    final api = SampleApi();
    await resize(t, const Size(1280, 720));
    await t.pumpWidget(
        MaterialApp(theme: workspaceTheme(), home: HomePage(api: api)));
    await t.pumpAndSettle();
    await t.tap(find.text('设备监测'));
    await t.pumpAndSettle();
    expect(find.text('确认告警'), findsOneWidget);
    await t.tap(find.text('录入读数').first);
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextFormField), '28.6');
    await t.tap(find.text('取消'));
    await t.pumpAndSettle();
    await t.tap(find.text('录入读数').at(1));
    await t.pumpAndSettle();
    expect(find.text('28.6'), findsNothing);
    await t.enterText(find.byType(TextFormField), 'NaN');
    await t.tap(find.text('保存'));
    await t.pumpAndSettle();
    expect(api.calls.length, 1);
    await t.enterText(find.byType(TextFormField), '23.8');
    await t.tap(find.text('保存'));
    await t.pumpAndSettle();
    expect(api.calls, contains('/api/iot/devices/d1/readings'));
    await t.tap(find.text('告警历史'));
    await t.pumpAndSettle();
    expect(find.text('暂无告警记录'), findsOneWidget);
  });
}
