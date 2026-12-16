// =============================================================================
// 登录页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import 'change_password_page.dart';
import 'home_page.dart';
import 'mfa_verify_page.dart';

class LoginPage extends StatefulWidget {
  const LoginPage({super.key});

  @override
  State<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends State<LoginPage> {
  final _username = TextEditingController(text: 'admin');
  final _password = TextEditingController();
  final _tenant = TextEditingController();
  final _api = ApiClient();
  bool _loading = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _api.onUnauthorized = _backToLogin;
    _restoreSession();
    _clearLegacySession();
  }

  /// 401 全局退登：清栈回登录页（会话已在 ApiClient 侧清除）。
  void _backToLogin() {
    if (!mounted) return;
    Navigator.of(context).pushAndRemoveUntil(
      MaterialPageRoute(builder: (_) => const LoginPage()),
      (route) => false,
    );
  }

  Future<void> _restoreSession() async {
    try {
      await _api.restoreSession();
    } catch (_) {
      // 安全存储不可用时保持未登录态，由用户正常登录。
    }
  }

  /// 应用启动即清理旧凭据，失败时保留提示，登录前还会重试。
  Future<void> _clearLegacySession() async {
    try {
      await _api.clearLegacySession();
    } catch (error) {
      if (mounted && !_loading) setState(() => _error = error.toString());
    }
  }

  @override
  void dispose() {
    _username.dispose();
    _password.dispose();
    _tenant.dispose();
    super.dispose();
  }

  Future<void> _login() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      await _api.clearLegacySession();
      final outcome = await _api.login(_username.text.trim(), _password.text, _tenant.text.trim());
      if (!mounted) return;
      _password.clear();
      if (outcome is MfaSetupRequired) {
        setState(() => _error = '该账号需要先在网页端完成两步验证设置');
        return;
      }
      var loggedIn = outcome is LoggedIn ? outcome : null;
      if (outcome is MfaRequired) {
        final verified = await Navigator.of(context).push<LoggedIn>(
          MaterialPageRoute(builder: (_) => MfaVerifyPage(api: _api, challengeToken: outcome.challengeToken)),
        );
        if (!mounted || verified == null) return;
        loggedIn = verified;
      }
      if (loggedIn != null && loggedIn.mustChangePassword) {
        final changed = await Navigator.of(context).push<bool>(
          MaterialPageRoute(builder: (_) => ChangePasswordPage(api: _api)),
        );
        if (!mounted || changed != true) return;
      }
      if (!mounted) return;
      await Navigator.of(context).push(
        MaterialPageRoute(builder: (_) => HomePage(api: _api)),
      );
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('zcadmin')),
      body: ListView(
        padding: const EdgeInsets.all(24),
        children: [
          TextField(
            controller: _username,
            decoration: const InputDecoration(labelText: '用户名'),
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _password,
            obscureText: true,
            decoration: const InputDecoration(labelText: '密码'),
          ),
          const SizedBox(height: 12),
          TextField(
            controller: _tenant,
            decoration: const InputDecoration(
              labelText: '租户编码',
              helperText: '单租户可留空',
            ),
          ),
          const SizedBox(height: 24),
          if (_error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Text(_error!, style: const TextStyle(color: Colors.red)),
            ),
          FilledButton(
            onPressed: _loading ? null : _login,
            child: _loading
                ? const SizedBox(
                    height: 18,
                    width: 18,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                : const Text('登录'),
          ),
        ],
      ),
    );
  }
}
