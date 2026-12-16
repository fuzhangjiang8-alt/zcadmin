// =============================================================================
// MFA 第二段登录页：TOTP 动态码或恢复码校验，成功后以 LoggedIn 结果 pop 回登录页。
// =============================================================================

import 'package:flutter/material.dart';

import '../api_client.dart';

class MfaVerifyPage extends StatefulWidget {
  const MfaVerifyPage({super.key, required this.api, required this.challengeToken});
  final ApiClient api;
  final String challengeToken;

  @override
  State<MfaVerifyPage> createState() => _MfaVerifyPageState();
}

class _MfaVerifyPageState extends State<MfaVerifyPage> {
  final _code = TextEditingController();
  bool _loading = false;
  String? _error;

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final outcome = await widget.api.verifyMfa(widget.challengeToken, _code.text);
      if (!mounted) return;
      Navigator.of(context).pop(outcome);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString());
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('两步验证')),
      body: ListView(
        padding: const EdgeInsets.all(24),
        children: [
          const Text('请输入验证器中的 6 位动态码，或使用恢复码登录。'),
          const SizedBox(height: 16),
          TextField(
            controller: _code,
            keyboardType: TextInputType.text,
            decoration: const InputDecoration(labelText: '验证码 / 恢复码'),
          ),
          const SizedBox(height: 12),
          if (_error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: 12),
              child: Text(_error!, style: const TextStyle(color: Colors.red)),
            ),
          FilledButton(
            onPressed: _loading ? null : _submit,
            child: _loading
                ? const SizedBox(
                    height: 18,
                    width: 18,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                : const Text('验证并登录'),
          ),
        ],
      ),
    );
  }
}
