// 单个聊天面板的输入、消息和发送状态只属于当前联系人。
import 'package:flutter/material.dart';
import '../api_client.dart';
import '../operations/retry.dart';
import 'workspace.dart';

/// 显示名为空时回退到账号，避免生成空头像。
String peerName(Map<String, dynamic> peer) {
  final name = peer['name']?.toString().trim() ?? '';
  return name.isEmpty ? '${peer['username'] ?? '同事'}' : name;
}

/// 调用方以联系人 ID 作为 key，避免异步响应更新其他会话。
class Conversation extends StatefulWidget {
  const Conversation(
      {super.key,
      required this.api,
      required this.peer,
      required this.revision,
      required this.onChanged,
      required this.refresh,
      this.back});
  final ApiClient api;
  final Map<String, dynamic> peer;
  final int revision;
  final VoidCallback onChanged, refresh;
  final VoidCallback? back;
  @override
  State<Conversation> createState() => _ConversationState();
}

class _ConversationState extends State<Conversation> {
  final _pending = PendingWrite<String>();
  final _text = TextEditingController();
  final _focus = FocusNode();
  String get _id => widget.peer['id'].toString();
  late Future<Map<String, dynamic>> _history = widget.api.imMessages(_id);
  final _older = <Map<String, dynamic>>[];
  bool? _more;
  bool _paging = false;
  bool _busy = false;

  @override
  void didUpdateWidget(Conversation oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.revision != oldWidget.revision) {
      _reload();
    }
  }

  /// 显式刷新切回最新一页；旧的翻页响应不能拼入新的快照。
  void _reload() {
    _older.clear();
    _confirmed.clear();
    _more = null;
    _paging = false;
    _history = widget.api.imMessages(_id);
  }

  /// 反向列表从底部定位，历史页追加在顶部，不挪动正在阅读的消息。
  Future<void> _previous(int before) async {
    if (_paging) return;
    final current = _history;
    setState(() => _paging = true);
    try {
      final page = await widget.api.imMessages(_id, before: before);
      if (!mounted || current != _history) return;
      final messages = (page['items'] as List).cast<Map<String, dynamic>>();
      _older.insertAll(0, messages);
      _more = messages.isNotEmpty && page['has_next'] == true;
    } catch (error) {
      if (mounted && current == _history) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('历史消息加载失败：$error')));
      }
    } finally {
      if (mounted && current == _history) setState(() => _paging = false);
    }
  }

  @override
  void dispose() {
    _text.dispose();
    _focus.dispose();
    super.dispose();
  }

  /// 只提交点选的未读消息 ID，不自动确认尚未滚动到的历史记录。
  Future<void> _read(Map<String, dynamic> message) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await widget.api.readIm(_id, message['id'].toString());
      if (!mounted) return;
      _confirmed.add(message['id'].toString());
      widget.onChanged();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  final _confirmed = <String>{};

  /// 发送和撤回成功后刷新当前消息与左侧列表，失败保留输入。
  Future<void> _submit({String? recall}) async {
    final body = _text.text.trim();
    if (_busy || recall == null && body.isEmpty) return;
    setState(() => _busy = true);
    try {
      if (recall == null) {
        final request = _pending.begin(_id, body, widget.api.operationsId);
        await widget.api.sendIm(_id, body, request);
        _pending.finish(_id, request);
      } else {
        await widget.api.recallIm(recall);
      }
      if (!mounted) return;
      if (recall == null) {
        _text.clear();
        _focus.requestFocus();
      }
      _reload();
      widget.onChanged();
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) => Column(children: [
        ListTile(
            trailing: widget.back == null
                ? null
                : IconButton(
                    tooltip: '刷新消息',
                    onPressed: widget.refresh,
                    icon: const Icon(Icons.refresh)),
            leading: widget.back == null
                ? null
                : IconButton(
                    tooltip: '返回会话',
                    icon: const Icon(Icons.arrow_back),
                    onPressed: widget.back),
            title: Text(peerName(widget.peer),
                style: strong, maxLines: 1, overflow: TextOverflow.ellipsis),
            subtitle: Text('@${widget.peer['username']}',
                maxLines: 1, overflow: TextOverflow.ellipsis)),
        const Divider(height: 1),
        Expanded(
            child: ColoredBox(
                color: canvas,
                child: FutureBuilder(
                    future: _history,
                    builder: (context, snapshot) {
                      if (snapshot.connectionState != ConnectionState.done) {
                        return const Center(child: CircularProgressIndicator());
                      }
                      if (snapshot.hasError) {
                        return PlaceholderView(
                            Icons.cloud_off_outlined, '消息加载失败',
                            detail: '${snapshot.error}',
                            retry: () => setState(_reload));
                      }
                      final rows = (snapshot.requireData['items'] as List)
                          .cast<Map<String, dynamic>>();
                      if (rows.isEmpty) {
                        return const PlaceholderView(
                            Icons.waving_hand_outlined, '发送第一条消息');
                      }
                      return _timeline(rows,
                          _more ?? (snapshot.requireData['has_next'] == true));
                    }))),
        const Divider(height: 1),
        if (!widget.api.can('im:message:send'))
          const Padding(
              padding: EdgeInsets.all(14),
              child: Text('仅可查看消息', style: TextStyle(color: muted)))
        else if (widget.peer['active'] == false)
          const Padding(
              padding: EdgeInsets.all(16), child: Text('对方账号已停用，无法发送消息'))
        else
          Padding(
              padding: const EdgeInsets.all(14),
              child: Row(children: [
                Expanded(
                    child: TextField(
                        controller: _text,
                        focusNode: _focus,
                        maxLength: 2000,
                        readOnly: _busy,
                        textInputAction: TextInputAction.send,
                        onSubmitted: (_) => _submit(),
                        decoration: const InputDecoration(
                            hintText: '输入消息',
                            counterText: '',
                            isDense: true,
                            fillColor: canvas))),
                const SizedBox(width: 10),
                IconButton.filled(
                    tooltip: '发送',
                    onPressed: _busy ? null : () => _submit(),
                    icon: const Icon(Icons.send_rounded, size: 20))
              ]))
      ]);

  /// 保留消息的服务端序号顺序，不依赖设备时间戳排序。
  Widget _timeline(List<Map<String, dynamic>> latest, bool hasNext) {
    final count = latest.length + _older.length;
    return ListView.builder(
        reverse: true,
        padding: const EdgeInsets.all(16),
        itemCount: count + (hasNext ? 1 : 0),
        itemBuilder: (_, i) {
          if (i < latest.length) return _bubble(latest[latest.length - 1 - i]);
          if (i < count) return _bubble(_older[count - 1 - i]);
          final first = _older.isEmpty ? latest.first : _older.first;
          return Center(
              child: TextButton.icon(
                  onPressed:
                      _paging ? null : () => _previous(first['seq'] as int),
                  icon: const Icon(Icons.history_rounded, size: 17),
                  label: Text(_paging ? '加载中…' : '查看更早消息')));
        });
  }

  /// 仅本人两分钟内未撤回的消息显示操作，最终资格由服务端校验。
  Widget _bubble(Map<String, dynamic> m) {
    final mine = m['mine'] == true;
    final time = DateTime.tryParse('${m['created_at']}');
    if (m['recalled_at'] != null) {
      return const Center(
          child: Padding(
              padding: EdgeInsets.all(8),
              child:
                  Text('消息已撤回', style: TextStyle(color: muted, fontSize: 12))));
    }
    final recall =
        mine && time != null && DateTime.now().difference(time).inSeconds < 120;
    return Align(
        alignment: mine ? Alignment.centerRight : Alignment.centerLeft,
        child: FractionallySizedBox(
            widthFactor: .85,
            child: Column(
                crossAxisAlignment:
                    mine ? CrossAxisAlignment.end : CrossAxisAlignment.start,
                children: [
                  Container(
                      padding: const EdgeInsets.symmetric(
                          horizontal: 15, vertical: 11),
                      decoration: BoxDecoration(
                          color: mine ? blue : Colors.white,
                          borderRadius: BorderRadius.circular(14)),
                      child: SelectableText('${m['body']}',
                          style: TextStyle(
                              color: mine ? Colors.white : ink, height: 1.55))),
                  Padding(
                      padding: const EdgeInsets.only(top: 4, bottom: 9),
                      child: Wrap(
                          crossAxisAlignment: WrapCrossAlignment.center,
                          children: [
                            Text(
                                '${shortTime(m['created_at'])}${mine && m['read_at'] != null ? '  ·  已读' : ''}',
                                style: const TextStyle(
                                    color: muted, fontSize: 11)),
                            if (!mine &&
                                m['id'] != null &&
                                m['read_at'] == null &&
                                !_confirmed.contains(m['id']) &&
                                widget.api.can('im:message:read'))
                              TextButton(
                                  onPressed: _busy ? null : () => _read(m),
                                  child: const Text('标为已读',
                                      style: TextStyle(fontSize: 12))),
                            if (recall && widget.api.can('im:message:recall'))
                              TextButton(
                                  onPressed: _busy
                                      ? null
                                      : () => _submit(recall: '${m['id']}'),
                                  child: const Text('撤回',
                                      style: TextStyle(fontSize: 12)))
                          ]))
                ])));
  }
}
