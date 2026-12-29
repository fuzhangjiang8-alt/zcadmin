// 会话列表与通讯录复用 IM 分页；窄屏仅显示当前一栏。
import 'package:flutter/material.dart';
import '../api_client.dart';
import '../ui/workspace.dart';
import '../ui/conversation.dart';

/// 宽屏双栏聊天，联系人按账号或名称查询。
class ImPage extends StatefulWidget {
  const ImPage({super.key, required this.api});
  final ApiClient api;
  @override
  State<ImPage> createState() => _ImPageState();
}

class _ImPageState extends State<ImPage> {
  final _search = TextEditingController();
  String _query = '';
  int _mode = 0, _page = 1, _revision = 0;
  Map<String, dynamic>? _peer;
  late Future<Map<String, dynamic>> _peers = widget.api.imPeers();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  /// 切换筛选时从首页查询，通讯录不传未读条件。
  void _load({int? mode, int? page, bool refreshChat = false}) => setState(() {
        if (refreshChat) _revision++;
        if (mode != null) _mode = mode;
        final next = _search.text.trim();
        _page = next == _query ? page ?? 1 : 1;
        _query = next;
        _peers = widget.api.imPeers(
            directory: _mode == 2,
            unreadOnly: _mode == 1,
            page: _page,
            query: _query);
      });

  @override
  Widget build(BuildContext context) => Scaffold(
      appBar: MediaQuery.sizeOf(context).width < 700 && _peer != null
          ? null
          : workspaceBar(
              context, '即时通讯', () => _load(page: _page, refreshChat: true)),
      body: SafeArea(
          child: Padding(
              padding: MediaQuery.sizeOf(context).width < 700
                  ? EdgeInsets.zero
                  : gutters(context),
              child: Card(
                  clipBehavior: Clip.antiAlias,
                  child: LayoutBuilder(builder: (context, box) {
                    final narrow = box.maxWidth < 680;
                    final chatting = _peer != null;
                    return Row(children: [
                      Offstage(
                          offstage: narrow && chatting,
                          child: SizedBox(
                              width: narrow ? box.maxWidth : 284,
                              child: _list())),
                      if (!narrow) const VerticalDivider(width: 1),
                      if (!narrow || chatting)
                        Expanded(
                            child: chatting
                                ? Conversation(
                                    key: ValueKey(_peer!['id']),
                                    api: widget.api,
                                    peer: _peer!,
                                    revision: _revision,
                                    refresh: () =>
                                        _load(page: _page, refreshChat: true),
                                    onChanged: () => _load(page: _page),
                                    back: narrow
                                        ? () => setState(() => _peer = null)
                                        : null)
                                : const PlaceholderView(
                                    Icons.forum_outlined, '选择一位同事开始聊天',
                                    detail: '在通讯录中查找新的联系人')),
                    ]);
                  })))));

  Widget _list() => Column(children: [
        Padding(
            padding: const EdgeInsets.fromLTRB(14, 16, 14, 10),
            child: TextField(
                controller: _search,
                maxLength: 64,
                onSubmitted: (_) => _load(),
                textInputAction: TextInputAction.search,
                decoration: InputDecoration(
                    isDense: true,
                    fillColor: canvas,
                    counterText: '',
                    hintText: '搜索姓名或账号',
                    prefixIcon: IconButton(
                        tooltip: '搜索',
                        onPressed: () => _load(),
                        icon: const Icon(Icons.search, size: 20)),
                    suffixIcon: _query.isEmpty
                        ? null
                        : IconButton(
                            tooltip: '清空搜索',
                            onPressed: () {
                              _search.clear();
                              _load();
                            },
                            icon: const Icon(Icons.close, size: 18))))),
        Row(mainAxisAlignment: MainAxisAlignment.spaceEvenly, children: [
          for (var i = 0; i < (widget.api.can('im:message:send') ? 3 : 2); i++)
            TextButton(
                onPressed: () => _load(mode: i),
                style: TextButton.styleFrom(
                    backgroundColor: _mode == i ? tint : null,
                    foregroundColor: _mode == i ? blue : muted),
                child: Text(const ['会话', '未读', '通讯录'][i]))
        ]),
        const SizedBox(height: 8),
        Expanded(
            child: FutureBuilder(
                future: _peers,
                builder: (context, snapshot) {
                  if (snapshot.connectionState != ConnectionState.done) {
                    return const Center(child: CircularProgressIndicator());
                  }
                  if (snapshot.hasError) {
                    return PlaceholderView(Icons.cloud_off_outlined, '联系人加载失败',
                        detail: '${snapshot.error}',
                        retry: () => _load(page: _page));
                  }
                  final rows = (snapshot.requireData['items'] as List)
                      .cast<Map<String, dynamic>>();
                  return Column(children: [
                    Expanded(
                        child: rows.isEmpty
                            ? PlaceholderView(
                                Icons.chat_bubble_outline_rounded,
                                _query.isNotEmpty
                                    ? '未找到匹配结果'
                                    : const ['暂无会话', '暂无未读会话', '暂无联系人'][_mode],
                                detail: _mode == 0 &&
                                        widget.api.can('im:message:send')
                                    ? '切换到通讯录发起聊天'
                                    : null)
                            : ListView.builder(
                                padding:
                                    const EdgeInsets.symmetric(horizontal: 10),
                                itemCount: rows.length,
                                itemBuilder: (_, i) => _contact(rows[i]))),
                    PageControls(
                        _page,
                        snapshot.requireData['has_next'] == true,
                        (page) => _load(page: page))
                  ]);
                }))
      ]);

  Widget _contact(Map<String, dynamic> peer) {
    final unread = peer['unread'] as int? ?? 0;
    final name = peerName(peer);
    return ListTile(
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
        contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 3),
        selected: peer['id'] == _peer?['id'],
        selectedTileColor: tint,
        leading: CircleAvatar(
            radius: 19,
            backgroundColor: tint,
            foregroundColor: blue,
            child: Text(name.characters.first)),
        title: Text(name,
            style: strong, maxLines: 1, overflow: TextOverflow.ellipsis),
        subtitle: Text(
            peer['active'] == false
                ? '账号已停用'
                : _mode == 2
                    ? '@${peer['username']}'
                    : shortTime(peer['last_at']),
            maxLines: 1,
            overflow: TextOverflow.ellipsis),
        trailing: unread > 0 ? Badge.count(count: unread) : null,
        onTap: () {
          FocusManager.instance.primaryFocus?.unfocus();
          setState(() => _peer = peer);
        });
  }
}
