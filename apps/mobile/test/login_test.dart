// 仅验证登录布局、客户端校验与二次验证，不连接真实后端。
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:zcadmin_mobile/api_client.dart';
import 'package:zcadmin_mobile/main.dart';
import 'package:zcadmin_mobile/pages/mfa_verify_page.dart';
import 'package:zcadmin_mobile/pages/change_password_page.dart';
import 'package:zcadmin_mobile/ui/workspace.dart';

void main() {
  testWidgets('登录页宽窄自适应，口令默认隐藏，空表单不提交', (t) async {
    SharedPreferences.setMockInitialValues({});
    t.view.devicePixelRatio = 1;
    t.view.physicalSize = const Size(1280, 720);
    addTearDown(t.view.reset);
    await t.pumpWidget(const ZcAdminApp());
    await t.pumpAndSettle();
    expect(find.text('让协作更简单'), findsOneWidget);
    expect(
        t.widget<TextField>(find.byType(TextField).last).obscureText, isTrue);
    await t.tap(find.text('登录'));
    await t.pumpAndSettle();
    expect(find.text('请填写用户名和密码'), findsOneWidget);
    t.view.physicalSize = const Size(360, 640);
    await t.pumpAndSettle();
    expect(find.text('让协作更简单'), findsNothing);
    await t.tap(find.text('租户编码（可选）'));
    await t.pumpAndSettle();
    expect(find.byType(TextField), findsNWidgets(3));
  });
  testWidgets('窄屏二次验证与强制改密可滚动访问', (t) async {
    t.view.devicePixelRatio = 1;
    t.view.physicalSize = const Size(360, 500);
    addTearDown(t.view.reset);
    await t.pumpWidget(MaterialApp(
        theme: workspaceTheme(),
        home: MfaVerifyPage(api: ApiClient(), challengeToken: 'test')));
    expect(find.text('验证并登录'), findsOneWidget);
    await t.pumpWidget(MaterialApp(
        theme: workspaceTheme(), home: ChangePasswordPage(api: ApiClient())));
    expect(find.byType(TextField), findsNWidgets(3));
    expect(find.text('返回登录'), findsNothing);
    await t.ensureVisible(find.text('确认修改'));
    await t.pumpAndSettle();
    expect(find.text('确认修改').hitTestable(), findsOneWidget);
  });
}
