// 登录、二次验证和首登改密共用的自适应窗口，窄屏压缩品牌区并保留表单滚动。
import 'package:flutter/material.dart';
import 'workspace.dart';

/// 以实际窗口空间决定插画可见性，不限制表单滚动和键盘导航。
class AuthLayout extends StatelessWidget {
  const AuthLayout(
      {super.key,
      required this.title,
      required this.subtitle,
      required this.children,
      this.back = false});
  final String title, subtitle;
  final List<Widget> children;
  final bool back;

  /// 键盘弹起时压缩插图而不替换表单，保证焦点和输入连续。
  Widget _mobile(BuildContext context, double height) {
    final compact = height < 660;
    return Center(
        child: SingleChildScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            padding: const EdgeInsets.all(14),
            child: Container(
                clipBehavior: Clip.antiAlias,
                constraints: const BoxConstraints(maxWidth: 460),
                decoration: BoxDecoration(
                    color: Colors.white,
                    borderRadius: BorderRadius.circular(22)),
                child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Container(
                          height: compact ? 78 : 142,
                          alignment: Alignment.topLeft,
                          decoration: const BoxDecoration(
                              color: blue,
                              image: DecorationImage(
                                  image: AssetImage('assets/horizon.webp'),
                                  fit: BoxFit.cover,
                                  alignment: Alignment(0, -.45)),
                              gradient: LinearGradient(colors: [blue, tint])),
                          child: Container(
                              padding: const EdgeInsets.all(20),
                              alignment: Alignment.topLeft,
                              decoration: const BoxDecoration(
                                  gradient: LinearGradient(colors: [
                                Color(0x9c153490),
                                Colors.transparent
                              ])),
                              child: const Brand(inverse: true))),
                      Padding(
                          padding: const EdgeInsets.all(22),
                          child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                if (back)
                                  Align(
                                      alignment: Alignment.centerLeft,
                                      child: TextButton.icon(
                                          onPressed: () =>
                                              Navigator.maybePop(context),
                                          icon: const Icon(Icons.arrow_back,
                                              size: 16),
                                          label: const Text('返回登录'))),
                                Text(title,
                                    style: strong.copyWith(fontSize: 24)),
                                const SizedBox(height: 6),
                                Text(subtitle,
                                    style: const TextStyle(color: muted)),
                                const SizedBox(height: 22),
                                ...children
                              ]))
                    ]))));
  }

  @override
  Widget build(BuildContext context) => Scaffold(
          body: DecoratedBox(
        decoration: const BoxDecoration(
            gradient: LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: [
              Color(0xffe3ebff),
              Color(0xfff6f9ff),
              Color(0xffe4efff)
            ])),
        child: SafeArea(child: LayoutBuilder(builder: (context, box) {
          final wide = box.maxWidth >= 900;
          if (!wide) return _mobile(context, box.maxHeight);

          return Center(
              child: SingleChildScrollView(
                  padding: const EdgeInsets.all(32),
                  child: Container(
                    constraints: const BoxConstraints(maxWidth: 1010),
                    clipBehavior: Clip.antiAlias,
                    decoration: BoxDecoration(
                        color: Colors.white,
                        borderRadius: BorderRadius.circular(24),
                        boxShadow: const [
                          BoxShadow(
                              color: Color(0x19264496),
                              blurRadius: 54,
                              offset: Offset(0, 20))
                        ]),
                    child: IntrinsicHeight(
                        child: Row(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                          const Expanded(flex: 48, child: _Landscape()),
                          Expanded(
                              flex: 52,
                              child: Padding(
                                  padding: const EdgeInsets.symmetric(
                                      horizontal: 54, vertical: 40),
                                  child: Column(
                                      mainAxisAlignment:
                                          MainAxisAlignment.center,
                                      crossAxisAlignment:
                                          CrossAxisAlignment.stretch,
                                      children: [
                                        if (back)
                                          Align(
                                              alignment: Alignment.centerLeft,
                                              child: TextButton.icon(
                                                  onPressed: () =>
                                                      Navigator.maybePop(
                                                          context),
                                                  icon: const Icon(
                                                      Icons.arrow_back,
                                                      size: 16),
                                                  label: const Text('返回登录'))),
                                        Text(title,
                                            style: strong.copyWith(
                                                fontSize: 29,
                                                fontWeight: FontWeight.w700)),
                                        const SizedBox(height: 8),
                                        Text(subtitle,
                                            style: const TextStyle(
                                                color: muted,
                                                fontSize: 14,
                                                height: 1.5)),
                                        const SizedBox(height: 30),
                                        ...children,
                                      ]))),
                        ])),
                  )));
        })),
      ));
}

/// 插图为本地资源，不依赖登录前的外网连接。
class _Landscape extends StatelessWidget {
  const _Landscape();
  @override
  Widget build(BuildContext context) => Container(
      constraints: const BoxConstraints(minHeight: 586),
      decoration: const BoxDecoration(
          color: blue,
          image: DecorationImage(
              image: AssetImage('assets/horizon.webp'), fit: BoxFit.cover)),
      padding: const EdgeInsets.fromLTRB(40, 38, 18, 0),
      child:
          const Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Brand(inverse: true),
        SizedBox(height: 42),
        Text('让协作更简单',
            style: TextStyle(
                color: Colors.white,
                fontSize: 32,
                fontWeight: FontWeight.bold,
                letterSpacing: 1.5)),
        SizedBox(height: 10),
        Text('客户管理   ·   即时通讯   ·   设备监测',
            style: TextStyle(
                color: Color(0xffe0edff), fontSize: 14, letterSpacing: 0.6)),
      ]));
}
