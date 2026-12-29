// =============================================================================
// API 客户端：进程内会话和统一错误处理。
// =============================================================================

import 'dart:async';
import 'dart:io' show WebSocket, IOException;
import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import 'package:http/http.dart' as http;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:shared_preferences/shared_preferences.dart';

part 'operations/api.dart';
part 'operations/device_events.dart';

/// 后端地址：真机调试时改成局域网 IP。
const String apiBase = String.fromEnvironment(
  'API_BASE',
  defaultValue: 'http://10.0.2.2:8080',
);

/// 后端返回的业务错误。
class ApiException implements Exception {
  ApiException(this.message);
  final String message;

  @override
  String toString() => message;
}

/// 登录结果三态：直接登录成功 / 需要第二段 MFA / 需先完成 MFA 设置引导。
sealed class LoginOutcome {}

/// 已签发会话 Cookie（mustChangePassword 为真时须先改密才能进入主页）。
class LoggedIn extends LoginOutcome {
  LoggedIn({required this.mustChangePassword});
  final bool mustChangePassword;
}

/// 需要 TOTP/恢复码第二段校验（尚未签发 Cookie）。
class MfaRequired extends LoginOutcome {
  MfaRequired({required this.challengeToken});
  final String challengeToken;
}

/// 租户策略强制 MFA 但用户尚未设置：移动端暂不支持 enrollment，引导去网页端完成。
class MfaSetupRequired extends LoginOutcome {}

/// 会话 Cookie 经系统安全存储持久化（Keychain/Keystore），登出或 401 时清除。
class ApiClient {
  String? _cookie;
  Set<String> _permissions = const {};
  String? _username;

  /// 当前账号仅用于界面展示。权限最终以接口判断为准。
  String? get username => _username;

  /// 来源由实际运行平台决定，绝不依据窗口宽度推断手机或桌面。
  static String get clientAgent => switch (defaultTargetPlatform) {
    TargetPlatform.android => 'ZcMobile/1 (Android)',
    TargetPlatform.iOS => 'ZcMobile/1 (iOS)',
    TargetPlatform.windows => 'ZcDesktop/1 (Windows)',
    TargetPlatform.macOS => 'ZcDesktop/1 (macOS)',
    TargetPlatform.linux => 'ZcDesktop/1 (Linux)',
    _ => 'ZcClient/1',
  };

  /// 仅用于按会话裁剪客户端导航，支持服务端的前缀通配权限。
  bool can(String code) => _permissions.any((p) => p == code ||
    (p.endsWith('*') && code.startsWith(p.substring(0, p.length - 1))));

  /// 普通登录和 MFA 成功后统一读取同一份用户快照。
  LoggedIn _identity(Map<String, dynamic> user) {
    _permissions = (user['permissions'] as List? ?? const []).whereType<String>().toSet();
    _username = user['username'] as String?;
    return LoggedIn(mustChangePassword: user['mustChangePassword'] == true);
  }
  final FlutterSecureStorage _secure = const FlutterSecureStorage();

  /// 任一已登录请求收到 401 时回调（由登录页注册：清栈回登录页）。
  void Function()? onUnauthorized;

  /// 启动时恢复安全存储中的会话（无则保持未登录）。
  Future<void> restoreSession() async {
    _cookie = await _secure.read(key: 'zcadmin.cookie');
  }

  Future<void> _persistCookie() async {
    if (_cookie != null) {
      await _secure.write(key: 'zcadmin.cookie', value: _cookie!);
    }
  }

  Future<void> _dropSession() async {
    _cookie = null;
    _permissions = const {};
    _username = null;
    await _secure.delete(key: 'zcadmin.cookie');
  }

  /// 统一错误出口：401 且存在会话时全局退登，其余抛业务错误详情。
  void _ensureOk(http.Response resp) {
    if (resp.statusCode == 200) return;
    if (resp.statusCode == 401 && _cookie != null) {
      _cookie = null;
      _permissions = const {};
      _username = null;
      _secure.delete(key: 'zcadmin.cookie');
      onUnauthorized?.call();
    }
    throw ApiException(_problemDetail(resp));
  }

  bool _captureCookie(http.Response resp) {
    final setCookie = resp.headers['set-cookie'];
    if (setCookie == null) return false;
    _cookie = setCookie.split(';').first;
    return true;
  }

  /// 清理升级前遗留的持久化 Cookie，不将它恢复到当前会话。
  Future<void> clearLegacySession() async {
    final prefs = await SharedPreferences.getInstance();
    if (prefs.containsKey('zcadmin.cookie') && !await prefs.remove('zcadmin.cookie')) {
      throw ApiException('无法清理旧会话，请重试');
    }
  }

  /// 请求服务器撤销会话，成功或会话已过期后才清空本地凭据。
  Future<void> logout() async {
    final resp = await http.post(
      Uri.parse('$apiBase/api/auth/logout'),
      headers: _headers,
    ).timeout(const Duration(seconds: 30));
    if (resp.statusCode != 200 && resp.statusCode != 204 && resp.statusCode != 401) {
      throw ApiException(_problemDetail(resp));
    }
    await _dropSession();
  }

  /// 登录请求只声明客户端和内容格式，不附带已有会话。
  Map<String, String> get _publicHeaders => {
    'content-type': 'application/json',
    if (!kIsWeb) 'user-agent': clientAgent,
  };

  Map<String, String> get _headers => {
        ..._publicHeaders,
        if (_cookie != null) 'cookie': _cookie!,
      };

  /// 第一段登录：成功签发 Cookie 直接进入主页；需要 MFA 时返回挑战令牌走第二段。
  Future<LoginOutcome> login(String username, String password, String? tenant) async {
    final resp = await http.post(
      Uri.parse('$apiBase/api/auth/login'),
      headers: _publicHeaders,
      body: jsonEncode({
        'username': username,
        'password': password,
        'tenant': (tenant == null || tenant.isEmpty) ? null : tenant,
      }),
    ).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final data = body['data'] as Map<String, dynamic>? ?? <String, dynamic>{};
    if (data['mfaSetupRequired'] == true) {
      return MfaSetupRequired();
    }
    if (data['requiresMfa'] == true) {
      final token = data['mfaChallengeToken'] as String?;
      if (token == null || token.isEmpty) {
        throw ApiException('服务端未返回 MFA 挑战令牌');
      }
      return MfaRequired(challengeToken: token);
    }
    if (!_captureCookie(resp)) {
      throw ApiException('服务端未返回会话 Cookie');
    }
    await _persistCookie();
    final user = data['user'] as Map<String, dynamic>? ?? <String, dynamic>{};
    return _identity(user);
  }

  /// 第二段 MFA 校验（TOTP 或恢复码）：成功后签发正式会话 Cookie。
  Future<LoggedIn> verifyMfa(String challengeToken, String code) async {
    final resp = await http.post(
      Uri.parse('$apiBase/api/auth/mfa/verify'),
      headers: _publicHeaders,
      body: jsonEncode({'challengeToken': challengeToken, 'code': code.trim()}),
    ).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
    if (!_captureCookie(resp)) {
      throw ApiException('服务端未返回会话 Cookie');
    }
    await _persistCookie();
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final data = body['data'] as Map<String, dynamic>? ?? <String, dynamic>{};
    final user = data['user'] as Map<String, dynamic>? ?? <String, dynamic>{};
    return _identity(user);
  }

  /// 修改密码（首登强制改密拦截页使用）。
  Future<void> changePassword(String oldPassword, String newPassword) async {
    final resp = await http.post(
      Uri.parse('$apiBase/api/auth/change-password'),
      headers: _headers,
      body: jsonEncode({
        'oldPassword': oldPassword,
        'newPassword': newPassword,
        'revokeTokens': false,
      }),
    ).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
  }

  Future<List<Map<String, dynamic>>> customers() async {
    final resp = await http.get(
      Uri.parse('$apiBase/api/crm/customers?page=1&size=50'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final data = (body['data'] as Map<String, dynamic>)['data'] as List<dynamic>;
    return data.cast<Map<String, dynamic>>();
  }

  Future<Map<String, dynamic>> _getObject(String path) async {
    final resp = await http.get(Uri.parse('$apiBase$path'), headers: _headers).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    return body['data'] as Map<String, dynamic>;
  }

  Future<List<Map<String, dynamic>>> _getList(String path) async {
    final resp = await http.get(Uri.parse('$apiBase$path'), headers: _headers).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    return (body['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  Future<Map<String, dynamic>> customer(String id) =>
      _getObject('/api/crm/customers/$id');

  Future<List<Map<String, dynamic>>> contacts(String id) =>
      _getList('/api/crm/customers/$id/contacts');

  Future<List<Map<String, dynamic>>> opportunities(String id) =>
      _getList('/api/crm/customers/$id/opportunities');

  Future<List<Map<String, dynamic>>> contracts(String id) =>
      _getList('/api/crm/customers/$id/contracts');

  Future<List<Map<String, dynamic>>> opportunityList() async {
    final resp = await http.get(
      Uri.parse('$apiBase/api/crm/opportunities?page=1&size=50'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final page = body['data'] as Map<String, dynamic>;
    return (page['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  Future<Map<String, dynamic>> opportunity(String id) =>
      _getObject('/api/crm/opportunities/$id');

  Future<List<Map<String, dynamic>>> opportunityContracts(String id) =>
      _getList('/api/crm/opportunities/$id/contracts');

  Future<List<Map<String, dynamic>>> opportunityStageHistory(String id) =>
      _getList('/api/crm/opportunities/$id/stage-history');

  Future<Map<String, dynamic>> dashboardSummary() =>
      _getObject('/api/crm/dashboard/summary');

  Future<List<Map<String, dynamic>>> _alertPage(String path) async {
    final resp = await http.get(Uri.parse('$apiBase$path'), headers: _headers).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final page = body['data'] as Map<String, dynamic>;
    return (page['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  Future<List<Map<String, dynamic>>> auditAlerts() =>
      _alertPage('/api/system/audit-alerts?page=1&size=50&unacked=true');

  Future<List<Map<String, dynamic>>> subscribedAlerts() =>
      _alertPage('/api/system/audit-alerts/subscribed?page=1&size=50');

  Future<List<String>> subscriptions() async {
    final resp = await http.get(
      Uri.parse('$apiBase/api/system/audit-alert-subscriptions'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    return (body['data'] as List<dynamic>)
        .map((e) => (e as Map<String, dynamic>)['actionPattern'].toString())
        .toList();
  }

  Future<void> saveSubscriptions(List<String> patterns) async {
    final resp = await http.put(
      Uri.parse('$apiBase/api/system/audit-alert-subscriptions'),
      headers: {..._headers, 'content-type': 'application/json'},
      body: jsonEncode({'patterns': patterns}),
    );
    _ensureOk(resp);
  }

  Future<List<Map<String, dynamic>>> alertRules() async {
    final resp = await http.get(
      Uri.parse('$apiBase/api/system/audit-alert-rules'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    return (body['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  Future<void> saveAlertRules(List<Map<String, dynamic>> rules) async {
    final resp = await http.put(
      Uri.parse('$apiBase/api/system/audit-alert-rules'),
      headers: {..._headers, 'content-type': 'application/json'},
      body: jsonEncode({'rules': rules}),
    );
    _ensureOk(resp);
  }

  Future<void> ackAuditAlert(String id) async {
    final resp = await http.post(
      Uri.parse('$apiBase/api/system/audit-alerts/$id/ack'),
      headers: _headers,
    );
    _ensureOk(resp);
  }

  Future<List<Map<String, dynamic>>> contractList() async {
    final resp = await http.get(
      Uri.parse('$apiBase/api/crm/contracts?page=1&size=50'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final page = body['data'] as Map<String, dynamic>;
    return (page['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  Future<Map<String, dynamic>> contract(String id) =>
      _getObject('/api/crm/contracts/$id');

  Future<Map<String, dynamic>> contractPayments(String id) =>
      _getObject('/api/crm/contracts/$id/payments?page=1&size=50');

  Future<List<Map<String, dynamic>>> paymentList({
    String? keyword,
    DateTime? from,
    DateTime? to,
  }) async {
    String date(DateTime v) =>
        '${v.year.toString().padLeft(4, '0')}-${v.month.toString().padLeft(2, '0')}-${v.day.toString().padLeft(2, '0')}';
    final params = <String>['page=1', 'size=50'];
    if (keyword != null && keyword.isNotEmpty) {
      params.add('keyword=${Uri.encodeQueryComponent(keyword)}');
    }
    if (from != null) params.add('paidFrom=${date(from)}');
    if (to != null) params.add('paidTo=${date(to)}');
    final resp = await http.get(
      Uri.parse('$apiBase/api/crm/payments?${params.join('&')}'),
      headers: _headers,
    );
    _ensureOk(resp);
    final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
    final page = body['data'] as Map<String, dynamic>;
    return (page['data'] as List<dynamic>).cast<Map<String, dynamic>>();
  }

  /// 解析 RFC 9457 problem+json 的 detail。
  String _problemDetail(http.Response resp) {
    try {
      final body = jsonDecode(utf8.decode(resp.bodyBytes)) as Map<String, dynamic>;
      return (body['detail'] ?? body['title'] ?? '请求失败').toString();
    } catch (_) {
      return '请求失败（HTTP ${resp.statusCode}）';
    }
  }

  /// 统一读取对象响应，供 IM/IoT 移动端复用。
  Future<Map<String, dynamic>> operationsObject(String path) => _getObject(path);

  /// 统一读取列表响应，供 IM/IoT 移动端复用。
  Future<List<Map<String, dynamic>>> operationsList(String path) => _getList(path);

  /// 统一提交 JSON 请求，沿用 Cookie 和错误处理。
  Future<void> operationsPost(String path, Map<String, dynamic> body) async {
    final resp = await http.post(Uri.parse('$apiBase$path'), headers: _headers, body: jsonEncode(body)).timeout(const Duration(seconds: 30));
    _ensureOk(resp);
  }

  /// 生成客户端幂等请求号。
  String operationsId() {
    final random = math.Random.secure();
    final bytes = List<int>.generate(16, (_) => random.nextInt(256));
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    final hex = bytes.map((v) => v.toRadixString(16).padLeft(2, '0')).join();
    return hex.substring(0, 8) + '-' + hex.substring(8, 12) + '-' + hex.substring(12, 16) + '-' + hex.substring(16, 20) + '-' + hex.substring(20);
  }

}
