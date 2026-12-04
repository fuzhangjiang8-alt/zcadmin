// =============================================================================
// CRM 导航及当前会话的退出入口。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import 'contracts_page.dart';
import 'dashboard_page.dart';
import 'customers_page.dart';
import 'opportunities_page.dart';
import 'payments_page.dart';

class HomePage extends StatefulWidget {
  const HomePage({super.key, required this.api});
  final ApiClient api;

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> {
  int _index = 0;
  bool _loggingOut = false;

  /// 页面退出前撤销服务端会话，失败时保留页面和当前身份。
  Future<void> _logout() async {
    setState(() => _loggingOut = true);
    try {
      await widget.api.logout();
      if (mounted) Navigator.of(context).pop();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) setState(() => _loggingOut = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: IndexedStack(
        index: _index,
        children: [
          DashboardPage(api: widget.api),
          CustomersPage(api: widget.api),
          OpportunitiesPage(api: widget.api),
          ContractsPage(api: widget.api),
          PaymentsPage(api: widget.api),
        ],
      ),
      bottomNavigationBar: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Align(
            alignment: Alignment.centerRight,
            child: TextButton(
              onPressed: _loggingOut ? null : _logout,
              child: const Text('退出登录'),
            ),
          ),
          NavigationBar(
            selectedIndex: _index,
            onDestinationSelected: (index) => setState(() => _index = index),
            destinations: const [
              NavigationDestination(icon: Icon(Icons.dashboard), label: '看板'),
              NavigationDestination(icon: Icon(Icons.people), label: '客户'),
              NavigationDestination(icon: Icon(Icons.trending_up), label: '商机'),
              NavigationDestination(icon: Icon(Icons.description), label: '合同'),
              NavigationDestination(icon: Icon(Icons.payments), label: '回款'),
            ],
          ),
        ],
      ),
    );
  }
}
