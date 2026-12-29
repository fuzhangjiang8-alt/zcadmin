// 发送与采样同用的幂等生命周期回归，不访问网络或设备。
import 'package:flutter_test/flutter_test.dart';
import 'package:zcadmin_mobile/operations/retry.dart';

void main() {
  test('弱网后同操作复用，设备隔离，修改后新建，旧回执不清掉新请求', () {
    final pending = PendingWrite<double>();
    var n = 0;
    String next() => (++n).toString();
    final a = pending.begin('a', 81, next);
    expect(pending.begin('a', 81, next), a);
    expect(pending.begin('b', 81, next), isNot(a));
    final newer = pending.begin('a', 82, next);
    expect(newer, isNot(a));
    pending.finish('a', a);
    expect(pending.begin('a', 82, next), newer);
    pending.finish('a', newer);
    expect(pending.begin('a', 82, next), isNot(newer));
  });
}
