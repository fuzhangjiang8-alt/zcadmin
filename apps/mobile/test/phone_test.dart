// 手机导航、客户端标识、受限账号和已读范围，无真实服务器写入。
import 'dart:convert';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:zcadmin_mobile/api_client.dart';
import 'package:zcadmin_mobile/pages/home_page.dart';
import 'package:zcadmin_mobile/ui/workspace.dart';
import 'workspace_test.dart' show SampleApi, resize;

/// 用只读账号验证入口和请求，不放宽生产权限。
class _Restricted extends SampleApi {
  @override
  bool can(String code) =>
      {'im:message:list', 'im:message:read', 'iot:device:list'}.contains(code);
  Map<String, dynamic>? written;
  @override
  Future<void> operationsPost(String path, Map<String, dynamic> body) async {
    written = body;
    await super.operationsPost(path, body);
  }

  @override
  Future<Map<String, dynamic>> dashboardSummary() =>
      throw StateError('禁止请求无权访问的看板');
}

void main() {
  testWidgets('来源按平台而非视口宽度，登录与 MFA 同步声明且不携带旧 Cookie', (t) async {
    final api = ApiClient();
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final requests = <http.Request>[];
    final mock = MockClient((request) async {
      requests.add(request);
      return http.Response(
          jsonEncode({
            'data': {'requiresMfa': true, 'mfaChallengeToken': 'sample'}
          }),
          200);
    });
    await http.runWithClient(() async {
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      await api.login('sample', '', '');
      await expectLater(
          api.verifyMfa('sample', ''), throwsA(isA<ApiException>()));
      debugDefaultTargetPlatformOverride = TargetPlatform.windows;
      await api.login('sample', '', '');
    }, () => mock);
    expect(requests.map((r) => r.headers['user-agent']), [
      'ZcMobile/1 (Android)',
      'ZcMobile/1 (Android)',
      'ZcDesktop/1 (Windows)'
    ]);
    expect(requests.any((r) => r.headers.containsKey('cookie')), isFalse);
  });

  testWidgets('手机只读账号不加载 CRM、不显示写入口，单条回执不扩大范围', (t) async {
    final api = _Restricted();
    await resize(t, const Size(360, 720));
    await t.pumpWidget(
        MaterialApp(theme: workspaceTheme(), home: HomePage(api: api)));
    await t.pumpAndSettle();
    expect(find.text('看板'), findsNothing);
    expect(find.text('通讯录'), findsNothing);
    await t.tap(find.text('林晓'));
    await t.pumpAndSettle();
    expect(find.byTooltip('发送'), findsNothing);
    expect(api.written, isNull);
    await t.tap(find.text('标为已读'));
    await t.pumpAndSettle();
    expect(api.written, {
      'ids': ['message-42']
    });
    expect(api.calls, contains('/api/im/peers/林晓/read'));
    expect(find.text('标为已读'), findsNothing);
    await t.tap(find.text('设备'));
    await t.pumpAndSettle();
    expect(find.text('录入读数'), findsNothing);
    expect(find.text('确认告警'), findsNothing);
    await t.enterText(find.byType(TextField), '仓库 A&1');
    await t.testTextInput.receiveAction(TextInputAction.search);
    await t.pumpAndSettle();
    expect(Uri.parse(api.calls.last).queryParameters['q'], '仓库 A&1');
    await t.tap(find.text('告警历史'));
    await t.pumpAndSettle();
    await t.tap(find.text('全部告警'));
    await t.pumpAndSettle();
    await t.tap(find.text('待确认').last);
    await t.pumpAndSettle();
    expect(api.calls.last, '/api/iot/alarms?page=1&status=pending');
  });

  testWidgets('打开软键盘保留输入区，收起后恢复底部导航', (t) async {
    await resize(t, const Size(360, 640));
    await t.pumpWidget(
        MaterialApp(theme: workspaceTheme(), home: HomePage(api: SampleApi())));
    await t.pumpAndSettle();
    await t.tap(find.text('设备'));
    await t.pumpAndSettle();
    await t.tap(find.text('消息'));
    await t.pumpAndSettle();
    await t.tap(find.text('林晓'));
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField).last, '手机草稿');
    t.view.viewInsets = const FakeViewPadding(bottom: 290);
    await t.pumpAndSettle();
    expect(find.byType(NavigationBar), findsNothing);
    expect(t.getBottomRight(find.byTooltip('发送')).dy, lessThan(350));
    t.view.resetViewInsets();
    await t.pumpAndSettle();
    expect(find.text('手机草稿'), findsOneWidget);
    expect(find.byType(NavigationBar), findsOneWidget);
  });
}
