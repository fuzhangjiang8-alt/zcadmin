// Flutter 入口：桌面与移动端共享配色和登录流程。
import 'package:flutter/material.dart';
import 'pages/login_page.dart';
import 'ui/workspace.dart';

void main() => runApp(const ZcAdminApp());

/// 卓才智能客户端。
class ZcAdminApp extends StatelessWidget {
  const ZcAdminApp({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
        title: '卓才智能',
        debugShowCheckedModeBanner: false,
        theme: workspaceTheme(),
        home: const LoginPage(),
      );
}
