// 经营看板：按当前用户可见范围显示真实汇总，趋势共用金额刻度。
import 'dart:math' as math;
import 'package:flutter/material.dart';
import '../api_client.dart';
import '../ui/workspace.dart';
import 'alerts_page.dart';

/// 查看当前合同收款情况、客户规模和近六个月变化。
class DashboardPage extends StatefulWidget {
  const DashboardPage(
      {super.key, required this.api, required this.openSection});
  final ApiClient api;
  final ValueChanged<int> openSection;
  @override
  State<DashboardPage> createState() => _DashboardPageState();
}

class _DashboardPageState extends State<DashboardPage> {
  late Future<Map<String, dynamic>> _future = widget.api.dashboardSummary();

  /// 错误由快照展示，避免下拉刷新把网络异常抛给框架。
  Future<void> _refresh() async {
    setState(() => _future = widget.api.dashboardSummary());
    try {
      await _future;
    } catch (_) {
      return;
    }
  }

  /// API 金额以分计；完整金额可通过提示查看。
  String _money(dynamic cents, {bool exact = false}) {
    final yuan = (cents as num? ?? 0) / 100;
    if (!exact && yuan.abs() >= 10000) {
      return '¥${(yuan / 10000).toStringAsFixed(2)} 万';
    }
    return '¥${yuan.toStringAsFixed(2)}';
  }

  @override
  Widget build(BuildContext context) => Scaffold(
      appBar: workspaceBar(context, '经营看板', _refresh, actions: [
        if (widget.api.can('system:audit:alert'))
          IconButton(
              tooltip: '审计告警',
              onPressed: () => Navigator.push(
                  context,
                  MaterialPageRoute(
                      builder: (_) => AlertsPage(api: widget.api))),
              icon: const Icon(Icons.notifications_none_rounded))
      ]),
      body: FutureBuilder(
          future: _future,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snapshot.hasError) {
              return PlaceholderView(Icons.cloud_off_outlined, '看板加载失败',
                  detail: '${snapshot.error}', retry: _refresh);
            }
            return _content(snapshot.requireData);
          }));

  /// 金额在窄屏纵排、宽屏等分；业务数量可直接跳转对应列表。
  Widget _content(Map<String, dynamic> data) {
    final months = (data['months'] as List? ?? []).cast<Map<String, dynamic>>();
    final metrics = [
      _amount('合同金额', data['contractAmountCents'], Icons.description_outlined,
          blue),
      _amount('已回款', data['paidCents'], Icons.account_balance_wallet_outlined,
          teal),
      _amount('未回款', data['remainingCents'], Icons.schedule_rounded, amber)
    ];
    final counts = Card(
        child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text('业务概览', style: strong.copyWith(fontSize: 17)),
                  const SizedBox(height: 14),
                  _link(1, '客户', Icons.people_alt_outlined,
                      data['customerCount']),
                  const Divider(),
                  _link(2, '商机', Icons.trending_up_rounded,
                      data['opportunityCount']),
                  const Divider(),
                  _link(3, '合同', Icons.description_outlined,
                      data['contractCount']),
                ])));
    return RefreshIndicator(
        onRefresh: _refresh,
        child: ListView(
            padding: gutters(context),
            physics: const AlwaysScrollableScrollPhysics(),
            children: [
              LayoutBuilder(
                  builder: (context, box) => box.maxWidth < 610
                      ? _mobileSummary(data)
                      : Wrap(spacing: 16, runSpacing: 12, children: [
                          for (final metric in metrics)
                            SizedBox(
                                width: (box.maxWidth - 32) / 3, child: metric)
                        ])),
              const SizedBox(height: 18),
              LayoutBuilder(
                  builder: (context, box) => box.maxWidth < 790
                      ? Column(children: [
                          _trend(months),
                          const SizedBox(height: 16),
                          counts
                        ])
                      : Row(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                              Expanded(flex: 2, child: _trend(months)),
                              const SizedBox(width: 16),
                              Expanded(child: counts)
                            ])),
            ]));
  }

  /// 手机端合并三张金额卡，首屏同时保留趋势与回款比例。
  Widget _mobileSummary(Map<String, dynamic> data) {
    final total = data['contractAmountCents'] as num? ?? 0;
    final paid = data['paidCents'] as num? ?? 0;
    Widget metric(String name, dynamic value, double size) =>
        Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(name,
              style: const TextStyle(color: Colors.white70, fontSize: 13)),
          const SizedBox(height: 4),
          Tooltip(
              message: _money(value, exact: true),
              child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(_money(value),
                      style: TextStyle(
                          color: Colors.white,
                          fontSize: size,
                          fontWeight: FontWeight.w700))))
        ]);
    return Container(
        padding: const EdgeInsets.all(18),
        decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(20),
            gradient: const LinearGradient(
                colors: [Color(0xff244bc9), Color(0xff527bfa)])),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          metric('合同金额', total, 27),
          const SizedBox(height: 14),
          LinearProgressIndicator(
              value: total > 0 ? (paid / total).clamp(0, 1).toDouble() : 0,
              color: Colors.white,
              backgroundColor: Colors.white24,
              borderRadius: BorderRadius.circular(4)),
          const SizedBox(height: 14),
          Row(children: [
            Expanded(child: metric('已回款', paid, 18)),
            Expanded(child: metric('未回款', data['remainingCents'], 18))
          ])
        ]));
  }

  Widget _amount(String label, dynamic value, IconData icon, Color color) {
    final main = color == blue;
    return Container(
        padding: const EdgeInsets.all(20),
        decoration: BoxDecoration(
            color: Colors.white,
            borderRadius: BorderRadius.circular(16),
            border: main ? null : Border.all(color: line),
            gradient: main
                ? const LinearGradient(
                    colors: [Color(0xff2b50d7), Color(0xff547af7)])
                : null),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Row(children: [
            CircleAvatar(
                radius: 17,
                backgroundColor: main ? Colors.white24 : color.withAlpha(22),
                child:
                    Icon(icon, color: main ? Colors.white : color, size: 19)),
            const SizedBox(width: 10),
            Expanded(
                child: Text(label,
                    style: TextStyle(color: main ? Colors.white : muted)))
          ]),
          const SizedBox(height: 15),
          Tooltip(
              message: _money(value, exact: true),
              child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(_money(value),
                      style: strong.copyWith(
                          fontSize: 26,
                          color: main ? Colors.white : ink,
                          fontWeight: FontWeight.w700))))
        ]));
  }

  Widget _link(int index, String label, IconData icon, dynamic count) =>
      ListTile(
          contentPadding: EdgeInsets.zero,
          minTileHeight: 77,
          leading: CircleAvatar(
              radius: 19,
              backgroundColor: tint,
              child: Icon(icon, size: 19, color: blue)),
          title: Text(label, style: const TextStyle(fontSize: 14)),
          trailing: Row(mainAxisSize: MainAxisSize.min, children: [
            Text('${count ?? 0}', style: strong.copyWith(fontSize: 19)),
            const Icon(Icons.chevron_right, size: 19)
          ]),
          onTap: widget.api.can(const [
            '',
            'crm:customer:list',
            'crm:opportunity:list',
            'crm:contract:list'
          ][index])
              ? () => widget.openSection(index)
              : null);

  /// 空月份不补数据；全零时保留零长度，避免除零和虚假最小值。
  Widget _trend(List<Map<String, dynamic>> months) {
    const keys = ['contractCents', 'paymentCents'];
    num peak = 1;
    for (final month in months) {
      for (final key in keys) {
        peak = math.max(peak, (month[key] as num?)?.abs() ?? 0);
      }
    }
    return Card(
        child: Padding(
            padding: const EdgeInsets.all(20),
            child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Wrap(
                      alignment: WrapAlignment.spaceBetween,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      runSpacing: 8,
                      children: [
                        Text('近 6 个月趋势', style: strong.copyWith(fontSize: 17)),
                        const Text.rich(
                            TextSpan(children: [
                              TextSpan(
                                  text: '●  合同    ',
                                  style: TextStyle(color: blue)),
                              TextSpan(
                                  text: '●  回款', style: TextStyle(color: teal))
                            ]),
                            style: TextStyle(fontSize: 12))
                      ]),
                  const SizedBox(height: 14),
                  if (months.isEmpty)
                    const SizedBox(
                        height: 218,
                        child:
                            PlaceholderView(Icons.bar_chart_rounded, '暂无趋势数据')),
                  for (final month in months)
                    Padding(
                        padding: const EdgeInsets.symmetric(vertical: 6),
                        child: Row(children: [
                          Text('${month['month']}',
                              style:
                                  const TextStyle(fontSize: 12, color: muted)),
                          const SizedBox(width: 14),
                          Expanded(
                              child: Column(children: [
                            for (final key in keys)
                              Row(children: [
                                Expanded(
                                    child: LinearProgressIndicator(
                                        minHeight: 7,
                                        borderRadius: BorderRadius.circular(6),
                                        backgroundColor: canvas,
                                        color: key == keys.first ? blue : teal,
                                        value:
                                            ((month[key] as num? ?? 0) / peak)
                                                .clamp(0, 1)
                                                .toDouble())),
                                SizedBox(
                                    width: 94,
                                    child: Tooltip(
                                        message:
                                            _money(month[key], exact: true),
                                        child: Text(_money(month[key]),
                                            style:
                                                const TextStyle(fontSize: 11),
                                            textAlign: TextAlign.end)))
                              ])
                          ]))
                        ]))
                ])));
  }
}
