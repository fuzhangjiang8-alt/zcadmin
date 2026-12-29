// =============================================================================
// 合同列表页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import '../ui/crm_list.dart';
import 'contract_detail_page.dart';

class ContractsPage extends StatelessWidget {
  const ContractsPage({super.key, required this.api});
  final ApiClient api;

  String _money(dynamic cents) {
    final value = (cents as num? ?? 0) / 100;
    return '¥${value.toStringAsFixed(2)}';
  }

  @override
  Widget build(BuildContext context) => CrmList(
      title: '合同管理',
      load: api.contractList,
      keys: const ['contractNo', 'name'],
      tile: (context, c) {
        return ListTile(
          leading: const Icon(Icons.description_outlined),
          title: Text('${c['contractNo']}'),
          subtitle: Text('${c['name']}'),
          trailing: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Text(_money(c['amountCents'])),
              Text(
                '已回 ${_money(c['paidCents'])}',
                style: const TextStyle(fontSize: 12, color: Colors.blueGrey),
              ),
            ],
          ),
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute(
              builder: (_) => ContractDetailPage(
                api: api,
                contractId: '${c['id']}',
              ),
            ),
          ),
        );
      });
}
