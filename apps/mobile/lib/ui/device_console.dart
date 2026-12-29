// 移动端设备操作。权限和能力共同决定入口，最终执行结果以设备回执为准。
import 'dart:async';
import 'package:flutter/material.dart';
import '../api_client.dart';
import '../operations/retry.dart';

/// 从设备列表打开，只对当前设备执行操作。
class DeviceConsole extends StatefulWidget {
  const DeviceConsole({super.key, required this.api, required this.device});
  final ApiClient api;
  final Map<String, dynamic> device;
  @override
  State<DeviceConsole> createState() => _DeviceConsoleState();
}

const _actions = {
  'light': '灯光',
  'screen': '屏幕亮度',
  'volume': '音量',
  'relay': '继电器',
  'sensor': '读取传感器',
  'boot_image': '开机画面',
  'logo': '标志图案',
  'expression': '表情',
  'wake_word': '唤醒词',
  'persona': '语音角色',
  'ota': '固件升级',
};
const _states = {
  'review': '待审批',
  'queued': '排队中',
  'sent': '已下发',
  'succeeded': '执行成功',
  'failed': '执行失败',
  'expired': '已过期',
  'unknown': '结果未知',
  'cancelled': '已取消',
};

class _DeviceConsoleState extends State<DeviceConsole> {
  String get id => widget.device['id'].toString();
  final pending = PendingWrite<String>();
  Map<String, dynamic>? data;
  bool loading = false, saving = false;
  String? error;
  late final Timer timer;
  late final VoidCallback stopEvents;

  @override
  void initState() {
    super.initState();
    _load();
    stopEvents = widget.api.watchDevice(id, () {
      if (mounted && WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
        _load();
      }
    });
    timer = Timer.periodic(const Duration(seconds: 15), (_) {
      if (ModalRoute.of(context)?.isCurrent == true &&
          WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed) {
        _load();
      }
    });
  }

  @override
  void dispose() {
    stopEvents();
    timer.cancel();
    super.dispose();
  }

  /// 避免并发刷新覆盖操作结果，读取失败时关闭操作入口。
  Future<void> _load() async {
    if (loading || saving) return;
    setState(() {
      loading = true;
    });
    try {
      final snapshot = await widget.api.deviceConsole(id);
      if (mounted) {
        setState(() {
          data = snapshot;
          error = null;
        });
      }
    } catch (_) {
      if (mounted) {
        setState(() {
          error = '状态获取失败，请刷新';
          data = null;
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          loading = false;
        });
      }
    }
  }

  bool _allowed(String kind) {
    if (kind == 'ota') return widget.api.can('iot:firmware:manage');
    return widget.api.can(
        ['light', 'relay', 'screen', 'volume', 'sensor'].contains(kind)
            ? 'iot:device:control'
            : 'iot:device:customize');
  }

  /// 先弹窗确认，拒绝无意点击。后台近期认证不足时不自动重放。
  Future<void> _execute(String label, Future<void> Function() action) async {
    if (saving || loading) return;
    setState(() {
      saving = true;
    });
    try {
      final ok = await showDialog<bool>(
          context: context,
          builder: (ctx) => AlertDialog(
                  title: Text('${widget.device['name']} · $label'),
                  content: const Text('设备领取后无法撤销，请确认。'),
                  actions: [
                    TextButton(
                        onPressed: () => Navigator.pop(ctx, false),
                        child: const Text('返回')),
                    FilledButton(
                        onPressed: () => Navigator.pop(ctx, true),
                        child: const Text('确认')),
                  ]));
      if (ok != true || !mounted) return;
      await action();
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(const SnackBar(content: Text('已受理，请核对任务状态')));
      }
    } catch (_) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: Text('请核对任务状态及权限，敏感操作需近期登录验证')));
      }
    } finally {
      if (mounted) {
        setState(() {
          saving = false;
        });
        await _load();
      }
    }
  }

  Future<void> _command(String k, String value, {String? display}) =>
      _execute('${_actions[k]} · ${display ?? value}', () async {
        final key = pending.begin(id, '$k:$value', widget.api.operationsId);
        await widget.api.sendDeviceCommand(id, k, value, key);
        pending.finish(id, key);
      });

  /// 硬件仅接受绝对值，资源仅接受设备内预置键。
  Future<void> _input(String k) async {
    final binary = ['light', 'relay'].contains(k);
    final numeric = ['screen', 'volume'].contains(k);
    String text = '';
    final value = await showDialog<String>(
        context: context,
        builder: (ctx) => AlertDialog(
                title: Text(_actions[k]!),
                content: binary
                    ? null
                    : TextField(
                        maxLength: 64,
                        onChanged: (v) => text = v.trim(),
                        keyboardType:
                            numeric ? TextInputType.number : TextInputType.text,
                        decoration: InputDecoration(
                            labelText: numeric ? '目标值 0–100' : '板上预置键名')),
                actions: [
                  TextButton(
                      onPressed: () => Navigator.pop(ctx),
                      child: const Text('取消')),
                  if (binary) ...[
                    TextButton(
                        onPressed: () => Navigator.pop(ctx, 'off'),
                        child: const Text('关闭')),
                    TextButton(
                        onPressed: () => Navigator.pop(ctx, 'on'),
                        child: const Text('开启')),
                  ] else
                    FilledButton(
                        onPressed: () => Navigator.pop(ctx, text),
                        child: const Text('下一步')),
                ]));
    if (!mounted || value == null) return;
    final valid = numeric
        ? RegExp(r'^(0|[1-9][0-9]?|100)$').hasMatch(value)
        : RegExp(r'^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$').hasMatch(value) &&
            !value.contains('..');
    if (!valid) {
      ScaffoldMessenger.of(context)
          .showSnackBar(const SnackBar(content: Text('目标值或键名无效')));
      return;
    }
    await _command(k, value);
  }

  @override
  Widget build(BuildContext context) => Dialog(
      child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 580, maxHeight: 680),
          child: Column(children: [
            ListTile(
                title: Text('${widget.device['name']} · 设备控制台'),
                trailing: IconButton(
                    onPressed: () => Navigator.pop(context),
                    icon: const Icon(Icons.close))),
            if (loading || saving) const LinearProgressIndicator(),
            if (error != null) Text(error!),
            Expanded(
                child: ListView(padding: const EdgeInsets.all(16), children: [
              if (data != null) ..._details(data!),
              OutlinedButton(
                  onPressed: loading || saving ? null : _load,
                  child: const Text('刷新状态')),
            ])),
          ])));

  /// 只允许在没有未决任务时提交新请求。语音审核独立于本地操作。
  List<Widget> _details(Map<String, dynamic> snapshot) {
    final h = snapshot['health'] as Map<String, dynamic>;
    final caps = List<String>.from(h['capabilities'] as List);
    final jobs = (snapshot['jobs'] as List).cast<Map<String, dynamic>>();
    final online = h['online'] == true;
    final enabled = online &&
        !loading &&
        !saving &&
        !jobs.any((j) => ['review', 'queued', 'sent'].contains(j['status']));
    final state = h['heartbeat_at'] == null
        ? '未收到心跳'
        : online
            ? '在线'
            : '离线';
    return [
      Text('$state · ${h['board'] ?? '—'} · 固件 ${h['firmware'] ?? '—'}'),
      Text(
          '电量 ${h['battery'] == null ? '—' : "${h['battery']}%"} · Wi-Fi ${h['rssi'] == null ? '—' : "${h['rssi']} dBm"}'),
      Text('最近心跳 ${h['heartbeat_at'] ?? '—'}'),
      const SizedBox(height: 12),
      Wrap(spacing: 8, children: [
        for (final k in caps)
          if (k != 'ota' && _actions.containsKey(k) && _allowed(k))
            OutlinedButton(
                onPressed: enabled ? () => _input(k) : null,
                child: Text(_actions[k]!)),
      ]),
      if (caps.contains('ota') && _allowed('ota'))
        for (final r in snapshot['releases'] as List)
          if (r['board'] == h['board'] && r['target'] != h['firmware'])
            TextButton(
                onPressed: enabled
                    ? () => _command('ota', r['id'], display: r['target'])
                    : null,
                child: Text('升级至 ${r['target']}')),
      const Divider(),
      for (final j in jobs)
        ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(
                "${j['voice'] == true ? '语音申请 · ' : ''}${_actions[j['kind']] ?? j['kind']} · ${j['target'] ?? j['argument']}"),
            subtitle:
                Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(
                  "${_states[j['status']] ?? j['status']} ${j['result'] ?? ''}"),
              if (_allowed(j['kind']) &&
                  ['queued', 'review'].contains(j['status']))
                Wrap(children: [
                  if (j['status'] == 'review')
                    TextButton(
                        onPressed: !online || loading || saving
                            ? null
                            : () => _execute(
                                '批准 ${_actions[j['kind']]} · ${j['argument']}',
                                () => widget.api
                                    .decideDeviceCommand(id, j['id'], true)),
                        child: const Text('批准')),
                  TextButton(
                      onPressed: loading || saving
                          ? null
                          : () => _execute(
                              '取消任务',
                              () => widget.api
                                  .decideDeviceCommand(id, j['id'], false)),
                      child: const Text('取消任务')),
                ]),
            ])),
    ];
  }
}
