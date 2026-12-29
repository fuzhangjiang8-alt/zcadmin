// =============================================================================
// 按需挂载各模块，宽屏固定导航、窄屏使用可收起的抽屉。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import '../ui/workspace.dart';
import 'contracts_page.dart';
import 'dashboard_page.dart';
import 'customers_page.dart';
import 'opportunities_page.dart';
import 'payments_page.dart';
import 'im_page.dart';
import 'iot_page.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key, required this.api});
  final ApiClient api;

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  late int _index;
  final _visited = <int>{};
  static const _permissions = [
    'crm:customer:list',
    'crm:customer:list',
    'crm:opportunity:list',
    'crm:contract:list',
    'crm:payment:list',
    'im:message:list',
    'iot:device:list'
  ];
  bool _allowed(int index) => widget.api.can(_permissions[index]);

  @override
  void initState() {
    super.initState();
    _index = List.generate(_entries.length, (i) => i)
        .firstWhere(_allowed, orElse: () => -1);
    if (_index >= 0) _visited.add(_index);
  }

  bool _loggingOut = false;

  /// 页面退出前撤销服务端会话，失败时保留页面和当前身份。
  Future<void> _logout() async {
    setState(() => _loggingOut = true);
    try {
      await widget.api.logout();
      if (mounted) Navigator.of(context).pop();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) setState(() => _loggingOut = false);
    }
  }

  static const _entries = [
    ('经营看板', Icons.space_dashboard_outlined),
    ('客户管理', Icons.people_alt_outlined),
    ('销售商机', Icons.trending_up_rounded),
    ('合同管理', Icons.description_outlined),
    ('回款记录', Icons.account_balance_wallet_outlined),
    ('即时通讯', Icons.chat_bubble_outline_rounded),
    ('设备监测', Icons.sensors_rounded),
  ];

  /// 切换时保留已访问页面的筛选和会话；未访问模块不发请求。
  void _select(int index) {
    if (!_allowed(index)) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _visited.add(index);
      _index = index;
    });
  }

  @override
  Widget build(BuildContext context) {
    final compact = MediaQuery.sizeOf(context).width < 920;
    if (_index < 0) {
      return Scaffold(
          body: SafeArea(
              child: Center(
                  child: Column(mainAxisSize: MainAxisSize.min, children: [
        const Text('当前账号暂无可访问的业务模块'),
        TextButton(
            onPressed: _loggingOut ? null : _logout, child: const Text('退出登录'))
      ]))));
    }
    final pages = [
      DashboardPage(api: widget.api, openSection: _select),
      CustomersPage(api: widget.api),
      OpportunitiesPage(api: widget.api),
      ContractsPage(api: widget.api),
      PaymentsPage(api: widget.api),
      ImPage(api: widget.api),
      IotPage(api: widget.api)
    ];
    return PopScope(
        canPop: false,
        child: Scaffold(
          resizeToAvoidBottomInset: false,
          bottomNavigationBar:
              compact && MediaQuery.viewInsetsOf(context).bottom == 0
                  ? Builder(builder: (ctx) => _tabs(ctx))
                  : null,
          drawer: compact ? Drawer(width: 246, child: _navigation(true)) : null,
          body: Row(children: [
            SizedBox(
                width: compact ? 0 : 214,
                child: compact ? null : _navigation(false)),
            Expanded(
                child: IndexedStack(index: _index, children: [
              for (var i = 0; i < pages.length; i++)
                _visited.contains(i)
                    ? MediaQuery(
                        data: i == _index
                            ? MediaQuery.of(context)
                            : MediaQuery.of(context)
                                .removeViewInsets(removeBottom: true),
                        child: pages[i])
                    : const SizedBox.shrink()
            ])),
          ]),
        ));
  }

  /// 手机上把常用模块放在拇指可达区域，保留完整菜单与账号入口。
  Widget _tabs(BuildContext ctx) {
    final crm = [1, 2, 3, 4].where(_allowed).toList();
    final shortcuts = [
      if (_allowed(0)) (0, '看板'),
      if (crm.isNotEmpty)
        (_index >= 1 && _index <= 4 ? _index : crm.first, '业务'),
      if (_allowed(5)) (5, '消息'),
      if (_allowed(6)) (6, '设备'),
    ];
    return NavigationBar(
        height: 64,
        backgroundColor: Colors.white,
        indicatorColor: tint,
        selectedIndex: shortcuts.indexWhere((e) => e.$1 == _index),
        onDestinationSelected: (i) {
          if (i == shortcuts.length ||
              (shortcuts[i].$2 == '业务' && crm.length > 1)) {
            Scaffold.of(ctx).openDrawer();
          } else {
            _select(shortcuts[i].$1);
          }
        },
        destinations: [
          for (final (id, title) in shortcuts)
            NavigationDestination(
                icon: Icon(_entries[id].$2, color: _index == id ? blue : muted),
                label: title),
          const NavigationDestination(
              icon: Icon(Icons.menu_rounded, color: muted), label: '更多')
        ]);
  }

  /// 只在分组内第一个有权限的入口上方显示组标题。
  bool _first(int i) {
    final start = i == 0
        ? 0
        : i < 5
            ? 1
            : 5;
    for (var n = start; n < i; n++) {
      if (_allowed(n)) return false;
    }
    return true;
  }

  /// 让导航自身滚动，缩小窗口后仍能退出及打开最底部功能。
  Widget _navigation(bool drawer) => Material(
      color: Colors.white,
      child: SafeArea(
          child: Container(
              decoration: const BoxDecoration(
                  border: Border(right: BorderSide(color: line))),
              child: ListView(
                  padding: const EdgeInsets.fromLTRB(14, 22, 14, 16),
                  children: [
                    const Padding(
                        padding: EdgeInsets.only(left: 9, bottom: 9),
                        child: Brand()),
                    if (widget.api.username != null)
                      ListTile(
                          leading: const Icon(Icons.account_circle_outlined,
                              color: blue),
                          title: Text(widget.api.username!,
                              maxLines: 1, overflow: TextOverflow.ellipsis),
                          subtitle: Text(ApiClient.clientAgent
                              .split(' ')
                              .last
                              .replaceAll(RegExp(r'[()]'), ''))),
                    for (var i = 0; i < _entries.length; i++)
                      if (_allowed(i)) ...[
                        if (_first(i))
                          Padding(
                              padding: const EdgeInsets.fromLTRB(14, 22, 8, 7),
                              child: Text(
                                  switch (i) {
                                    0 => '工作台',
                                    <= 4 => '客户关系',
                                    _ => '协作与物联'
                                  },
                                  style: const TextStyle(
                                      color: muted,
                                      fontSize: 12,
                                      letterSpacing: 1))),
                        Padding(
                            padding: const EdgeInsets.symmetric(vertical: 2),
                            child: ListTile(
                              shape: RoundedRectangleBorder(
                                  borderRadius: BorderRadius.circular(11)),
                              selected: i == _index,
                              selectedTileColor: tint,
                              selectedColor: blue,
                              minTileHeight: 46,
                              contentPadding:
                                  const EdgeInsets.symmetric(horizontal: 14),
                              minLeadingWidth: 20,
                              leading: Icon(_entries[i].$2,
                                  size: 21, color: i == _index ? blue : muted),
                              title: Text(_entries[i].$1,
                                  style: TextStyle(
                                      fontSize: 15,
                                      fontWeight: i == _index
                                          ? FontWeight.w700
                                          : FontWeight.w500,
                                      color: i == _index ? blue : ink)),
                              onTap: () {
                                if (drawer) Navigator.pop(context);
                                _select(i);
                              },
                            )),
                      ],
                    const Divider(height: 32),
                    ListTile(
                        contentPadding:
                            const EdgeInsets.symmetric(horizontal: 14),
                        minLeadingWidth: 20,
                        leading: const Icon(Icons.logout_rounded, size: 20),
                        title: const Text('退出登录',
                            style: TextStyle(fontSize: 14, color: muted)),
                        onTap: _loggingOut
                            ? null
                            : () {
                                if (drawer) Navigator.pop(context);
                                _logout();
                              }),
                  ]))));
}
