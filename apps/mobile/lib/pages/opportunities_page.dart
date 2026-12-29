// =============================================================================
// 商机列表页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import '../ui/crm_list.dart';
import 'opportunity_detail_page.dart';

class OpportunitiesPage extends StatelessWidget {
  const OpportunitiesPage({super.key, required this.api});
  final ApiClient api;

  String _money(dynamic cents) {
    final value = (cents as num? ?? 0) / 100;
    return '¥${value.toStringAsFixed(2)}';
  }

  @override
  Widget build(BuildContext context) => CrmList(
      title: '销售商机',
      load: api.opportunityList,
      keys: const ['name', 'stage'],
      tile: (context, o) {
        return ListTile(
          leading: const Icon(Icons.trending_up_rounded),
          title: Text('${o['name']}'),
          subtitle: Text('${o['stage']}'),
          trailing: Text(_money(o['amountCents'])),
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute(
              builder: (_) => OpportunityDetailPage(
                api: api,
                opportunityId: '${o['id']}',
              ),
            ),
          ),
        );
      });
}
