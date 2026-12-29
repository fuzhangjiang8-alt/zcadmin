// =============================================================================
// 客户列表页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import '../ui/crm_list.dart';
import 'customer_detail_page.dart';

class CustomersPage extends StatelessWidget {
  const CustomersPage({super.key, required this.api});
  final ApiClient api;

  @override
  Widget build(BuildContext context) => CrmList(
      title: '客户管理',
      load: api.customers,
      keys: const ['name', 'code', 'level', 'status'],
      tile: (context, c) {
        return ListTile(
          leading: const Icon(Icons.people_alt_outlined),
          title: Text('${c['name']}'),
          subtitle: Text('${c['code']} · ${c['level']}'),
          trailing: Text('${c['status']}'),
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute(
              builder: (_) => CustomerDetailPage(
                api: api,
                customerId: '${c['id']}',
              ),
            ),
          ),
        );
      });
}
