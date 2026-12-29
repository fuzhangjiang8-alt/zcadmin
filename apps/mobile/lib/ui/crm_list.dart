// CRM 查询页壳：只筛选已返回的列表，不假定服务端支持全库搜索。
import 'package:flutter/material.dart';
import 'workspace.dart';

/// 保留各业务页面的字段展示、详情跳转和请求方法。
class CrmList extends StatefulWidget {
  const CrmList(
      {super.key,
      required this.title,
      required this.load,
      required this.keys,
      required this.tile});
  final String title;
  final Future<List<Map<String, dynamic>>> Function() load;
  final List<String> keys;
  final Widget Function(BuildContext, Map<String, dynamic>) tile;
  @override
  State<CrmList> createState() => _CrmListState();
}

class _CrmListState extends State<CrmList> {
  late Future<List<Map<String, dynamic>>> _future = widget.load();
  String _filter = '';

  /// 刷新指示器等待同一请求，错误状态仍由 FutureBuilder 呈现。
  Future<void> _refresh() async {
    setState(() => _future = widget.load());
    try {
      await _future;
    } catch (_) {
      return;
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
      appBar: workspaceBar(context, widget.title, _refresh),
      body: Padding(
          padding: gutters(context),
          child: Card(
              clipBehavior: Clip.antiAlias,
              child: Column(children: [
                Padding(
                    padding: const EdgeInsets.all(16),
                    child: Align(
                        alignment: Alignment.centerLeft,
                        child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 350),
                            child: TextField(
                                decoration: const InputDecoration(
                                    isDense: true,
                                    prefixIcon: Icon(Icons.search),
                                    hintText: '筛选本页记录'),
                                onChanged: (v) => setState(
                                    () => _filter = v.trim().toLowerCase()))))),
                const Divider(height: 1),
                Expanded(
                    child: FutureBuilder(
                        future: _future,
                        builder: (context, snapshot) {
                          if (snapshot.connectionState !=
                              ConnectionState.done) {
                            return const Center(
                                child: CircularProgressIndicator());
                          }
                          if (snapshot.hasError) {
                            return PlaceholderView(
                                Icons.cloud_off_outlined, '列表加载失败',
                                detail: '${snapshot.error}', retry: _refresh);
                          }
                          final rows = snapshot.requireData
                              .where((row) => widget.keys.any((key) =>
                                  (row[key] ?? '')
                                      .toString()
                                      .toLowerCase()
                                      .contains(_filter)))
                              .toList();
                          if (rows.isEmpty) {
                            return PlaceholderView(Icons.folder_open_rounded,
                                _filter.isEmpty ? '暂无记录' : '本页没有匹配的记录');
                          }
                          return RefreshIndicator(
                              onRefresh: _refresh,
                              child: ListView.separated(
                                  physics:
                                      const AlwaysScrollableScrollPhysics(),
                                  itemCount: rows.length,
                                  separatorBuilder: (_, __) => const Divider(
                                      height: 1, indent: 16, endIndent: 16),
                                  itemBuilder: (context, i) =>
                                      widget.tile(context, rows[i])));
                        }))
              ]))));
}
