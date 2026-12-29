// 只读设备趋势：按录入顺序等距展示最近 50 条采样，时间与事件以列表为准。
import 'dart:math' as math;
import 'package:flutter/material.dart';
import '../api_client.dart';
import 'workspace.dart';

/// 从设备或告警打开同一设备的读数，不对单轮告警做推测。
class ReadingHistory extends StatefulWidget {
  const ReadingHistory({super.key, required this.api, required this.device});
  final ApiClient api;
  final Map<String, dynamic> device;

  @override
  State<ReadingHistory> createState() => _ReadingHistoryState();
}

class _ReadingHistoryState extends State<ReadingHistory> {
  late Future<List<Map<String, dynamic>>> _future = _fetch();

  /// 告警列表以 device_id 标识设备，不能使用告警自身的 ID。
  Future<List<Map<String, dynamic>>> _fetch() {
    final row = widget.device;
    return widget.api.iotReadings((row['device_id'] ?? row['id']).toString());
  }

  @override
  Widget build(BuildContext context) {
    final row = widget.device;
    return Dialog(
      backgroundColor: Colors.white,
      insetPadding: const EdgeInsets.all(14),
      clipBehavior: Clip.antiAlias,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 580, maxHeight: 600),
        child: Column(children: [
          ListTile(
              title: Text('${row['name']} · 读数趋势',
                  style: strong, maxLines: 1, overflow: TextOverflow.ellipsis),
              subtitle: Text(
                  '${row['code']}  /  ${row['metric']}（${row['unit']}）',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis),
              trailing: IconButton(
                  tooltip: '关闭',
                  onPressed: () => Navigator.pop(context),
                  icon: const Icon(Icons.close))),
          const Divider(height: 1),
          Expanded(
              child: FutureBuilder(
                  future: _future,
                  builder: (context, snap) {
                    if (snap.connectionState != ConnectionState.done) {
                      return const Center(child: CircularProgressIndicator());
                    }
                    if (snap.hasError) {
                      return PlaceholderView(Icons.cloud_off_outlined, '读数加载失败',
                          detail: '${snap.error}',
                          retry: () => setState(() => _future = _fetch()));
                    }
                    if (snap.requireData.isEmpty) {
                      return const PlaceholderView(
                          Icons.insights_rounded, '暂无采样记录');
                    }
                    return _records(snap.requireData);
                  })),
        ]),
      ),
    );
  }

  /// 接口按时间倒序，图从左到右由旧到新；下方明细优先显示最新事件。
  Widget _records(List<Map<String, dynamic>> records) {
    final values =
        records.reversed.map((r) => (r['value'] as num).toDouble()).toList();
    final limit = (widget.device['upper_limit'] as num).toDouble();
    return ListView(padding: const EdgeInsets.all(18), children: [
      Wrap(
          alignment: WrapAlignment.spaceBetween,
          spacing: 12,
          runSpacing: 4,
          children: [
            Text('最近 ${records.length} 次采样 · 从旧到新',
                style: const TextStyle(fontSize: 13, color: muted)),
            Text('上限 $limit', style: const TextStyle(fontSize: 13, color: red))
          ]),
      const SizedBox(height: 12),
      Container(
          height: 138,
          decoration: BoxDecoration(
              color: canvas, borderRadius: BorderRadius.circular(12)),
          padding: const EdgeInsets.all(14),
          child: CustomPaint(painter: _Trend(values, limit))),
      const SizedBox(height: 8),
      Wrap(alignment: WrapAlignment.spaceBetween, spacing: 12, children: [
        Text('最低 ${values.reduce(math.min)}',
            style: const TextStyle(color: muted, fontSize: 12)),
        Text('最高 ${values.reduce(math.max)}',
            style: const TextStyle(color: muted, fontSize: 12)),
      ]),
      const SizedBox(height: 20),
      const Text('采样明细', style: strong),
      for (final record in records) ...[
        _reading(record),
        const Divider(height: 1),
      ]
    ]);
  }

  /// 事件由服务端产生，不用当前值重算过去的告警状态。
  Widget _reading(Map<String, dynamic> record) {
    final (label, color) = switch (record['event']) {
      'raised' => ('首次超限', red),
      'high' => ('持续超限', amber),
      'cleared' => ('已恢复', teal),
      'normal' => ('正常', teal),
      _ => ('未知', muted)
    };
    return ListTile(
        contentPadding: EdgeInsets.zero,
        title:
            Text('${record['value']} ${widget.device['unit']}', style: strong),
        subtitle: Text(shortTime(record['created_at'])),
        trailing: Text(label, style: TextStyle(color: color, fontSize: 13)));
  }
}

/// 共用纵轴刻度，阈值始终可见；单点和整段持平时不构造假波动。
class _Trend extends CustomPainter {
  const _Trend(this.values, this.limit);
  final List<double> values;
  final double limit;

  @override
  void paint(Canvas canvas, Size size) {
    final low = values.fold<double>(limit, math.min);
    final high = values.fold<double>(limit, math.max);
    double y(double v) =>
        high == low ? size.height / 2 : size.height * (high - v) / (high - low);
    final points = [
      for (var i = 0; i < values.length; i++)
        Offset(
            values.length == 1
                ? size.width / 2
                : size.width * i / (values.length - 1),
            y(values[i]))
    ];
    final path = Path()..addPolygon(points, false);
    final paint = Paint()
      ..color = blue
      ..strokeWidth = 2.3
      ..style = PaintingStyle.stroke
      ..strokeJoin = StrokeJoin.round;
    canvas.drawPath(path, paint);
    paint
      ..color = red
      ..strokeWidth = 1.2;
    for (double x = 0; x < size.width; x += 9) {
      canvas.drawLine(Offset(x, y(limit)),
          Offset(math.min(x + 5, size.width), y(limit)), paint);
    }
    paint.style = PaintingStyle.fill;
    for (var i = 0; i < points.length; i++) {
      canvas.drawCircle(points[i], i == points.length - 1 ? 4 : 2.5,
          paint..color = values[i] > limit ? red : blue);
    }
  }

  @override
  bool shouldRepaint(_Trend oldDelegate) =>
      oldDelegate.values != values || oldDelegate.limit != limit;
}
