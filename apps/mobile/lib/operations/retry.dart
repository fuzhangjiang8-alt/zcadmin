// 仅在本次页面生命周期内保留未确认操作，成功或主动放弃后再分配新编号。
/// 按业务目标隔离进行中的操作，弱网重试同一内容时复用请求号。
class PendingWrite<T> {
  final _pending = <String, (T, String)>{};

  /// 相同目标与内容属于同一次手工重试。改变输入视为新操作。
  String begin(String target, T value, String Function() create) {
    final old = _pending[target];
    if (old != null && old.$1 == value) return old.$2;
    final id = create();
    _pending[target] = (value, id);
    return id;
  }

  /// 成功后只清理匹配的操作，迟到的返回不得清理后一次提交。
  void finish(String target, String id) {
    if (_pending[target]?.$2 == id) _pending.remove(target);
  }
}
