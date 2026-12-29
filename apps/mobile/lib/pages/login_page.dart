// =============================================================================
// 登录页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';
import '../ui/auth_layout.dart';
import '../ui/workspace.dart';
import 'change_password_page.dart';
import 'home_page.dart';
import 'mfa_verify_page.dart';

class LoginPage extends StatefulWidget {
  const LoginPage({super.key});

  @override
  State<LoginPage> createState() => _LoginPageState();
}

class _LoginPageState extends State<LoginPage> {
  final _username = TextEditingController();
  final _password = TextEditingController();
  final _tenant = TextEditingController();
  final _api = ApiClient();
  bool _loading = false;
  bool _visible = false;
  bool _showTenant = false;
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

  /// 键盘提交与按钮共用同一防重入口，保留原有验证及首次改密流程。
  Future<void> _login() async {
    if (_loading) return;
    if (_username.text.trim().isEmpty || _password.text.isEmpty) {
      setState(() => _error = '请填写用户名和密码');
      return;
    }
    _visible = false;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      await _api.clearLegacySession();
      final outcome = await _api.login(_username.text.trim(), _password.text,
          _showTenant ? _tenant.text.trim() : '');
      if (!mounted) return;
      _password.clear();
      if (outcome is MfaSetupRequired) {
        setState(() => _error = '该账号需要先在网页端完成两步验证设置');
        return;
      }
      var loggedIn = outcome is LoggedIn ? outcome : null;
      if (outcome is MfaRequired) {
        final verified = await Navigator.of(context).push<LoggedIn>(
          MaterialPageRoute(
              builder: (_) => MfaVerifyPage(
                  api: _api, challengeToken: outcome.challengeToken)),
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
  Widget build(BuildContext context) =>
      AuthLayout(title: '欢迎回来', subtitle: '登录卓才智能工作台', children: [
        const Text('用户名', style: strong),
        const SizedBox(height: 8),
        TextField(
            controller: _username,
            autofocus: MediaQuery.sizeOf(context).width >= 900,
            enabled: !_loading,
            autofillHints: const [AutofillHints.username],
            textInputAction: TextInputAction.next,
            decoration: const InputDecoration(
                hintText: '请输入用户名',
                prefixIcon: Icon(Icons.person_outline_rounded, size: 21))),
        const SizedBox(height: 20),
        const Text('密码', style: strong),
        const SizedBox(height: 8),
        TextField(
            controller: _password,
            enabled: !_loading,
            obscureText: !_visible,
            enableSuggestions: false,
            autocorrect: false,
            autofillHints: const [AutofillHints.password],
            onSubmitted: (_) => _login(),
            decoration: InputDecoration(
                hintText: '请输入密码',
                prefixIcon: const Icon(Icons.lock_outline_rounded, size: 20),
                suffixIcon: IconButton(
                    tooltip: _visible ? '隐藏密码' : '显示密码',
                    onPressed: _loading
                        ? null
                        : () => setState(() => _visible = !_visible),
                    icon: Icon(
                        _visible
                            ? Icons.visibility_outlined
                            : Icons.visibility_off_outlined,
                        size: 20)))),
        const SizedBox(height: 6),
        Align(
            alignment: Alignment.centerLeft,
            child: TextButton.icon(
                style: TextButton.styleFrom(
                    foregroundColor: muted, padding: EdgeInsets.zero),
                onPressed: _loading
                    ? null
                    : () => setState(() => _showTenant = !_showTenant),
                icon: Icon(
                    _showTenant
                        ? Icons.keyboard_arrow_up
                        : Icons.keyboard_arrow_down,
                    size: 18),
                label: const Text('租户编码（可选）'))),
        if (_showTenant)
          Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: TextField(
                  controller: _tenant,
                  enabled: !_loading,
                  onSubmitted: (_) => _login(),
                  decoration: const InputDecoration(
                      prefixIcon: Icon(Icons.business_outlined, size: 20),
                      hintText: '单租户可留空'))),
        if (_error != null)
          Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(_error!, style: const TextStyle(color: red))),
        const SizedBox(height: 12),
        SizedBox(
            height: 52,
            child: FilledButton(
                onPressed: _loading ? null : _login,
                child: _loading
                    ? const SizedBox.square(
                        dimension: 20,
                        child: CircularProgressIndicator(
                            color: Colors.white, strokeWidth: 2))
                    : const Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                            Text('登录',
                                style:
                                    TextStyle(fontSize: 16, letterSpacing: 2)),
                            SizedBox(width: 10),
                            Icon(Icons.arrow_forward_rounded, size: 19)
                          ]))),
      ]);
}
