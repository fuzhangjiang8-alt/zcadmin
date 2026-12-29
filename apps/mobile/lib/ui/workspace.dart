// 工作台视觉规范及公共状态组件，不持有身份或业务数据。
import 'package:flutter/material.dart';

const blue = Color(0xff365dea);
const ink = Color(0xff192745);
const muted = Color(0xff637391);
const line = Color(0xffe4e9f2);
const canvas = Color(0xfff4f7fc);
const tint = Color(0xffeaf0ff);
const teal = Color(0xff068371);
const amber = Color(0xffb5650c);
const red = Color(0xffc33e49);
const strong = TextStyle(fontWeight: FontWeight.w600, color: ink);

/// 使用系统中文字体回退，保留跨平台原生文本渲染。
ThemeData workspaceTheme() {
  final scheme = ColorScheme.fromSeed(seedColor: blue).copyWith(
      primary: blue,
      onSurface: ink,
      surface: Colors.white,
      onSurfaceVariant: muted,
      outlineVariant: line,
      secondaryContainer: tint,
      onSecondaryContainer: blue,
      primaryContainer: tint);
  final base = ThemeData(
      colorScheme: scheme,
      useMaterial3: true,
      fontFamilyFallback: const [
        'Microsoft YaHei UI',
        'PingFang SC',
        'Noto Sans CJK SC'
      ]);
  final border = OutlineInputBorder(
      borderRadius: BorderRadius.circular(11),
      borderSide: const BorderSide(color: Color(0xffd9e1ef)));
  return base.copyWith(
    scaffoldBackgroundColor: canvas,
    dividerColor: line,
    textTheme: base.textTheme.apply(bodyColor: ink, displayColor: ink),
    appBarTheme: AppBarTheme(
        backgroundColor: Colors.white,
        foregroundColor: ink,
        elevation: 0,
        scrolledUnderElevation: 0,
        centerTitle: false,
        toolbarHeight: 68,
        titleSpacing: 22,
        titleTextStyle: base.textTheme.titleLarge
            ?.copyWith(fontSize: 20, fontWeight: FontWeight.w700, color: ink),
        shape: const Border(bottom: BorderSide(color: line))),
    cardTheme: CardThemeData(
        color: Colors.white,
        elevation: 0,
        margin: EdgeInsets.zero,
        shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(16),
            side: const BorderSide(color: line))),
    inputDecorationTheme: InputDecorationTheme(
        filled: true,
        fillColor: Colors.white,
        contentPadding:
            const EdgeInsets.symmetric(horizontal: 16, vertical: 16),
        prefixIconColor: muted,
        suffixIconColor: muted,
        hintStyle: const TextStyle(color: Color(0xff8795ac), fontSize: 14),
        border: border,
        enabledBorder: border,
        focusedBorder: border.copyWith(
            borderSide: const BorderSide(color: blue, width: 1.6))),
    filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
            minimumSize: const Size(64, 44),
            shape:
                RoundedRectangleBorder(borderRadius: BorderRadius.circular(11)),
            textStyle: base.textTheme.labelLarge
                ?.copyWith(fontSize: 15, fontWeight: FontWeight.w600))),
    listTileTheme: ListTileThemeData(
        iconColor: muted,
        textColor: ink,
        subtitleTextStyle: base.textTheme.bodySmall
            ?.copyWith(fontSize: 13, color: muted, height: 1.65)),
    snackBarTheme: const SnackBarThemeData(
        behavior: SnackBarBehavior.floating, backgroundColor: ink),
  );
}

/// 品牌标识，深色插图上使用反白样式。
class Brand extends StatelessWidget {
  const Brand({super.key, this.inverse = false});
  final bool inverse;
  @override
  Widget build(BuildContext context) =>
      Row(mainAxisSize: MainAxisSize.min, children: [
        if (inverse)
          Container(
              width: 36,
              height: 36,
              decoration: BoxDecoration(
                  color: Colors.white, borderRadius: BorderRadius.circular(10)),
              child: const Icon(Icons.near_me_rounded, color: blue, size: 25))
        else
          Image.asset('assets/mark.png', width: 36, height: 36),
        const SizedBox(width: 11),
        Text('卓才智能',
            style: TextStyle(
                fontSize: 19,
                letterSpacing: 1,
                fontWeight: FontWeight.w700,
                color: inverse ? Colors.white : ink)),
      ]);
}

/// 统一空状态和可重试的请求错误，窄高窗口可滚动。
class PlaceholderView extends StatelessWidget {
  const PlaceholderView(this.icon, this.title,
      {super.key, this.detail, this.retry});
  final IconData icon;
  final String title;
  final String? detail;
  final VoidCallback? retry;
  @override
  Widget build(BuildContext context) => Center(
      child: SingleChildScrollView(
          padding: const EdgeInsets.all(20),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            CircleAvatar(
                radius: 30,
                backgroundColor: tint,
                child: Icon(icon, color: blue, size: 28)),
            const SizedBox(height: 14),
            Text(title,
                style: strong.copyWith(fontSize: 16),
                textAlign: TextAlign.center),
            if (detail != null)
              Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Text(detail!,
                      style: const TextStyle(color: muted),
                      textAlign: TextAlign.center)),
            if (retry != null)
              TextButton.icon(
                  onPressed: retry,
                  icon: const Icon(Icons.refresh),
                  label: const Text('重试')),
          ])));
}

/// 本地时间精确到分钟；空时间不伪造为当前时间。
String shortTime(dynamic value) {
  final time = DateTime.tryParse('$value')?.toLocal();
  if (time == null) return '—';
  String two(int v) => v.toString().padLeft(2, '0');
  return '${two(time.month)}/${two(time.day)} ${two(time.hour)}:${two(time.minute)}';
}

/// 统一内容边距，依据工作区实际宽度适配侧栏和手机。
EdgeInsets gutters(BuildContext context) =>
    EdgeInsets.all(MediaQuery.sizeOf(context).width < 700 ? 12 : 24);

/// 插件分页栏，仅在有相邻页时显示。
class PageControls extends StatelessWidget {
  const PageControls(this.page, this.next, this.go, {super.key});
  final int page;
  final bool next;
  final ValueChanged<int> go;
  @override
  Widget build(BuildContext context) => page == 1 && !next
      ? const SizedBox.shrink()
      : Row(mainAxisAlignment: MainAxisAlignment.center, children: [
          IconButton(
              tooltip: '上一页',
              onPressed: page > 1 ? () => go(page - 1) : null,
              icon: const Icon(Icons.chevron_left)),
          Text('第 $page 页'),
          IconButton(
              tooltip: '下一页',
              onPressed: next ? () => go(page + 1) : null,
              icon: const Icon(Icons.chevron_right))
        ]);
}

/// 子页面使用工作台抽屉，而非返回到仍持有会话的登录页。
AppBar workspaceBar(BuildContext context, String title, VoidCallback refresh,
    {List<Widget> actions = const []}) {
  final shell = Scaffold.maybeOf(context);
  return AppBar(
      automaticallyImplyLeading: false,
      leading: shell?.hasDrawer == true
          ? IconButton(
              tooltip: '打开导航',
              onPressed: shell!.openDrawer,
              icon: const Icon(Icons.menu_rounded))
          : null,
      title: Text(title),
      actions: [
        ...actions,
        IconButton(
            tooltip: '刷新',
            onPressed: refresh,
            icon: const Icon(Icons.refresh_rounded, size: 21)),
        const SizedBox(width: 12)
      ]);
}
