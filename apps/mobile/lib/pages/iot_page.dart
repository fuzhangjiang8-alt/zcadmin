// 物联网工作区：设备快照与历史告警分别分页，不把采样记录当作在线状态。
import 'package:flutter/material.dart';
import '../api_client.dart';
import '../operations/retry.dart';
import '../ui/workspace.dart';
import '../ui/device_panel.dart';
import '../ui/device_console.dart';
import '../ui/reading_history.dart';

/// 设备、超限设备和历史告警共用响应式网格。
class IotPage extends StatefulWidget {
  const IotPage({super.key, required this.api});
  final ApiClient api;
  @override
  State<IotPage> createState() => _IotPageState();
}

class _IotPageState extends State<IotPage> {
  final _pending = PendingWrite<double>();
  int _mode = 0, _page = 1;
  bool _saving = false;
  final _search = TextEditingController();
  String _query = '', _status = 'all';
  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  /// 搜索仅作用于设备清单，不将设备关键词错误套到告警接口。
  void _find() {
    FocusScope.of(context).unfocus();
    _query = _search.text.trim();
    _load(page: 1);
  }

  late Future<Map<String, dynamic>> _future = widget.api.iotDevices();

  /// 切换视图回到首页，录入/确认后保留当前筛选和页码。
  Future<void> _load({int? mode, int? page}) async {
    setState(() {
      if (mode != null) {
        _mode = mode;
        _page = 1;
      }
      if (page != null) _page = page;
      _future = _mode == 2
          ? widget.api.iotAlarms(page: _page, status: _status)
          : widget.api
              .iotDevices(alarms: _mode == 1, page: _page, query: _query);
    });
    try {
      await _future;
    } catch (_) {
      return; /* FutureBuilder 显示失败与重试入口。 */
    }
  }

  /// 操作绑定到弹窗打开时的设备或告警，不随视图切换而改变。
  Future<void> _act(Map<String, dynamic> row, {required bool ack}) async {
    if (_saving) return;
    final device = (row['device_id'] ?? row['id']).toString();
    double? value;
    if (ack) {
      final yes = await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
                  title: const Text('确认告警'),
                  content: Text('确认已知悉「${row['name']}」的本轮超限告警？确认不会解除超限状态。'),
                  actions: [
                    TextButton(
                        onPressed: () => Navigator.pop(ctx),
                        child: const Text('取消')),
                    FilledButton(
                        onPressed: () => Navigator.pop(ctx, true),
                        child: const Text('确认'))
                  ]));
      if (yes != true) return;
    } else {
      value = await showDialog<double>(
          context: context, builder: (_) => ReadingDialog(row));
      if (value == null) return;
    }
    if (!mounted || _saving) return;
    setState(() => _saving = true);
    try {
      if (ack) {
        await widget.api.ackIot(device, '${row['alarm_id']}');
      } else {
        final request = _pending.begin(device, value!, widget.api.operationsId);
        await widget.api.recordIot(device, value, request);
        _pending.finish(device, request);
      }
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text(ack ? '告警已确认' : '读数已录入')));
      await _load();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
      appBar: workspaceBar(context, '设备监测', () => _load()),
      body: Padding(
          padding: gutters(context),
          child:
              Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            Wrap(spacing: 8, runSpacing: 4, children: [
              for (var i = 0; i < 3; i++)
                ChoiceChip(
                    showCheckmark: false,
                    selectedColor: tint,
                    side: BorderSide(color: _mode == i ? blue : line),
                    label: Text(const ['全部设备', '当前超限', '告警历史'][i],
                        style: TextStyle(color: _mode == i ? blue : muted)),
                    selected: _mode == i,
                    onSelected: (_) => _load(mode: i))
            ]),
            const SizedBox(height: 8),
            if (_mode == 2)
              DropdownButtonFormField<String>(
                  initialValue: _status,
                  decoration: const InputDecoration(
                      isDense: true,
                      prefixIcon: Icon(Icons.filter_alt_outlined)),
                  items: [
                    for (final entry in const {
                      'all': '全部告警',
                      'pending': '待确认',
                      'acknowledged': '已确认',
                      'cleared': '已恢复'
                    }.entries)
                      DropdownMenuItem(
                          value: entry.key, child: Text(entry.value))
                  ],
                  onChanged: (value) {
                    if (value != null) {
                      _status = value;
                      _load(page: 1);
                    }
                  })
            else
              TextField(
                  controller: _search,
                  maxLength: 80,
                  textInputAction: TextInputAction.search,
                  onSubmitted: (_) => _find(),
                  decoration: InputDecoration(
                      isDense: true,
                      hintText: '按设备名称或编码搜索',
                      counterText: '',
                      prefixIcon: IconButton(
                          tooltip: '查找设备',
                          icon: const Icon(Icons.search),
                          onPressed: _find),
                      suffixIcon: _query.isEmpty
                          ? null
                          : IconButton(
                              tooltip: '清除搜索',
                              icon: const Icon(Icons.close),
                              onPressed: () {
                                _search.clear();
                                _find();
                              }))),
            const SizedBox(height: 12),
            Expanded(
                child: FutureBuilder(
                    future: _future,
                    builder: (context, snapshot) {
                      if (snapshot.connectionState != ConnectionState.done) {
                        return const Center(child: CircularProgressIndicator());
                      }
                      if (snapshot.hasError) {
                        return PlaceholderView(
                            Icons.cloud_off_outlined, '数据加载失败',
                            detail: '${snapshot.error}', retry: () => _load());
                      }
                      return _results(snapshot.requireData);
                    }))
          ])));

  /// 告警被确认或设备恢复后仍能从空白尾页返回上一页。
  Widget _results(Map<String, dynamic> data) {
    final rows = (data['items'] as List).cast<Map<String, dynamic>>();
    return Column(children: [
      Expanded(
          child: rows.isEmpty
              ? PlaceholderView(
                  Icons.sensors_rounded,
                  _mode != 2 && _query.isNotEmpty
                      ? '未找到匹配设备'
                      : const ['暂无设备', '暂无超限设备', '暂无告警记录'][_mode],
                  detail: _mode == 0 && _query.isEmpty ? '请先在管理端登记设备' : null)
              : RefreshIndicator(
                  onRefresh: _load,
                  child: ListView(
                      physics: const AlwaysScrollableScrollPhysics(),
                      children: [_grid(rows)]))),
      PageControls(
          _page, data['has_next'] == true, (page) => _load(page: page)),
    ]);
  }

  /// 不固定卡片高度，给长设备名、历史时间和大字体留出空间。
  Widget _grid(List<Map<String, dynamic>> rows) =>
      LayoutBuilder(builder: (context, box) {
        final count = ((box.maxWidth + 16) / 342).floor().clamp(1, 4);
        final width = (box.maxWidth - 16 * (count - 1)) / count;
        return Wrap(spacing: 16, runSpacing: 16, children: [
          for (final row in rows)
            SizedBox(
                width: width,
                child: DevicePanel(
                  row: row,
                  history: _mode == 2,
                  onHistory: () => showDialog<void>(
                      context: context,
                      builder: (_) =>
                          ReadingHistory(api: widget.api, device: row)),
                  onConsole: () => showDialog<void>(
                      context: context,
                      builder: (_) => DeviceConsole(api: widget.api, device: row)),
                  canRecord: widget.api.can('iot:reading:add'),
                  canAck: widget.api.can('iot:alarm:ack'),
                  record: _saving ? null : () => _act(row, ack: false),
                  ack: _saving ? null : () => _act(row, ack: true),
                )),
        ]);
      });
}
