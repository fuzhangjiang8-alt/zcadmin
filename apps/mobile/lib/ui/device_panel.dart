// 设备与本轮告警的展示；读数表单按次创建，不在设备间共享输入。
import 'package:flutter/material.dart';
import 'workspace.dart';

/// 历史卡显示触发值，当前卡显示最新值；恢复与人工确认独立。
class DevicePanel extends StatelessWidget {
  const DevicePanel(
      {super.key,
      required this.row,
      required this.history,
      required this.onHistory,
      required this.onConsole,
      required this.canRecord,
      required this.canAck,
      required this.record,
      required this.ack});
  final Map<String, dynamic> row;
  final bool history, canRecord, canAck;
  final VoidCallback onHistory, onConsole;
  final VoidCallback? record, ack;

  @override
  Widget build(BuildContext context) {
    final active = history ? row['active'] == true : row['alarm_id'] != null;
    final confirmed = row['ack_at'] != null;
    final value = row[history ? 'value' : 'last_value'];
    final status = active
        ? (confirmed ? '超限 · 已确认' : '超限 · 待确认')
        : history
            ? '已恢复'
            : value == null
                ? '待采样'
                : '正常';
    final tone = active
        ? (confirmed ? amber : red)
        : value == null
            ? muted
            : teal;
    return Card(
        child: Padding(
            padding: const EdgeInsets.all(18),
            child:
                Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Row(children: [
                const CircleAvatar(
                    backgroundColor: tint,
                    foregroundColor: blue,
                    child: Icon(Icons.sensors_rounded)),
                const SizedBox(width: 12),
                Expanded(
                    child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                      Text('${row['name']}',
                          style: strong.copyWith(fontSize: 16),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis),
                      Text('${row['code']}',
                          style: const TextStyle(color: muted, fontSize: 12),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis)
                    ])),
                Container(
                    padding:
                        const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
                    decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(8),
                        color: tone.withAlpha(20)),
                    child: Text(status,
                        style: TextStyle(
                            fontSize: 12,
                            fontWeight: FontWeight.w600,
                            color: tone)))
              ]),
              const SizedBox(height: 22),
              Text('${row['metric']}  ·  ${history ? '触发值' : '最新值'}',
                  style: const TextStyle(color: muted, fontSize: 13)),
              const SizedBox(height: 4),
              Wrap(
                  spacing: 12,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text.rich(TextSpan(
                        text: '${value ?? '—'}',
                        style: strong.copyWith(
                            fontSize: 26, color: active ? tone : ink),
                        children: [
                          TextSpan(
                              text: ' ${row['unit']}',
                              style: const TextStyle(fontSize: 14))
                        ])),
                    Text('上限 ${row['upper_limit']} ${row['unit']}',
                        style: const TextStyle(color: muted, fontSize: 13))
                  ]),
              const SizedBox(height: 10),
              Text(
                  '${history ? '触发' : '采样'}时间  ${shortTime(row[history ? 'raised_at' : 'last_at'])}',
                  style: const TextStyle(color: muted, fontSize: 12)),
              if (history && confirmed)
                Text('确认时间  ${shortTime(row['ack_at'])}',
                    style: const TextStyle(color: muted, fontSize: 12)),
              if (history && !active)
                Text('恢复时间  ${shortTime(row['cleared_at'])}',
                    style: const TextStyle(color: muted, fontSize: 12)),
              const Divider(height: 24),
              Row(children: [
                IconButton(
                    tooltip: '读数趋势',
                    onPressed: onHistory,
                    icon: const Icon(Icons.insights_rounded, color: blue)),
                Expanded(
                    child: Wrap(
                        alignment: WrapAlignment.end,
                        spacing: 4,
                        children: [
                      if (!history)
                        TextButton(onPressed: onConsole, child: const Text('设备控制台')),
                      if (canAck && active && !confirmed)
                        TextButton(onPressed: ack, child: const Text('确认告警')),
                      if (!history && canRecord)
                        FilledButton.tonalIcon(
                            onPressed: record,
                            icon: const Icon(Icons.add, size: 18),
                            label: const Text('录入读数'))
                    ]))
              ])
            ])));
  }
}

/// 仅返回合法读数；取消关闭不会触发请求。
class ReadingDialog extends StatelessWidget {
  const ReadingDialog(this.device, {super.key});
  final Map<String, dynamic> device;
  @override
  Widget build(BuildContext context) {
    final form = GlobalKey<FormState>();
    double? value;
    void submit() {
      if (form.currentState!.validate()) Navigator.pop(context, value);
    }

    return AlertDialog(
        scrollable: true,
        title: const Text('录入读数'),
        content: SizedBox(
            width: 330,
            child: Form(
                key: form,
                child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('${device['name']} · ${device['code']}'),
                      const SizedBox(height: 20),
                      TextFormField(
                          autofocus: true,
                          keyboardType: const TextInputType.numberWithOptions(
                              decimal: true, signed: true),
                          onFieldSubmitted: (_) => submit(),
                          decoration: InputDecoration(
                              labelText: '${device['metric']}',
                              hintText: '输入测量值',
                              suffixText: '${device['unit']}'),
                          validator: (input) {
                            value = double.tryParse(input?.trim() ?? '');
                            if (value == null ||
                                !value!.isFinite ||
                                value!.abs() > 1e12) {
                              return '请填写绝对值不超过一万亿的数值';
                            }
                            return null;
                          })
                    ]))),
        actions: [
          TextButton(
              onPressed: () => Navigator.pop(context), child: const Text('取消')),
          FilledButton(onPressed: submit, child: const Text('保存'))
        ]);
  }
}
