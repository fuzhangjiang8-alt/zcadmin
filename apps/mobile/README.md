# 卓才智能 移动端（Flutter）

当前 Flutter 页面覆盖登录、CRM 查询、审计告警确认与订阅，并提供 IM 单聊和 IoT 设备监测演示。CI 构建 Android 调试包。

## 运行

```bash
cd apps/mobile
flutter pub get

# Android 模拟器访问宿主机用 10.0.2.2（默认值）
flutter run

# 真机：改成电脑的局域网 IP
flutter run --dart-define=API_BASE=http://192.168.1.10:8080
```

## 手机端与来源核对

窄屏按登录权限提供底部导航，更多入口在抽屉。聊天可逐条标记已读；设备支持名称或编码查询、超限筛选和按确认状态查看告警。可用功能以接口权限为准。

原生客户端按平台声明 ZcMobile/1 或 ZcDesktop/1，改变窗口宽度不改变该标识。管理端在审计日志中分开展示会话与操作来源。可在测试租户用手机录入超限读数，在浏览器确认，按同一读数 ID 核对录入和确认的来源。来源仅用于排查，旧记录未采集时保持原状。

## 注意

1. Android 9+ 默认禁止明文 HTTP。本地调试需要在
   `android/app/src/main/AndroidManifest.xml` 的 `<application>` 上加
   `android:usesCleartextTraffic="true"`；生产必须走 HTTPS。
2. 会话 Cookie 由系统安全存储保管，启动时清理旧版 `SharedPreferences` 中的 Cookie。退出登录会请求服务端撤销会话。
3. 当前工程已初始化 `windows/` 和 `macos/` 平台目录；Android/iOS 平台目录仍按项目原约定在需要时生成：

```bash
cd apps/mobile
flutter create . --platforms=android,ios
```

（Windows/macOS 平台目录已初始化并纳入工程；Android/iOS 仍按发布需要生成。）

## Windows / macOS 桌面端

宽窗口使用左侧导航，窄窗口从左上角打开菜单。登录时按需展开租户编码。经营看板展示近六个月合同及回款，CRM 列表筛选仅作用于已加载记录。

- 即时通讯：在通讯录中查找联系人，聊天区顶部可逐页查看更早消息。刷新或发送后回到最近一页。
- 设备监测：按当前超限或历史告警查看，从卡片的趋势图标查看该设备最近 50 条采样及事件。曲线按采样先后等距绘制，时间以明细为准。读数按设备单独录入，不代表设备在线。
- 功能及数据范围由服务端授权。

```powershell
# 在 apps/mobile 下，后端使用本机 8080 开发端口
flutter test
flutter build windows --release --dart-define=API_BASE=http://127.0.0.1:8080
.\build\windows\x64\runner\Release\zcadmin_mobile.exe
```

分发时保留整个 Release 目录（含 DLL、data），不要只复制 exe。

### 后续能力规划（非当前实现）

| 功能 | 说明 |
|---|---|
| 客户新增/编辑 | 复用 Web 的表单校验规则 |
| 扫码 | `mobile_scanner`，用于设备/IoT 场景 |
| 离线缓存 | `drift` 或 `isar` |
| 推送 | FCM / 厂商通道 |


## 工具链现状（本机）

| 依赖 | 状态 |
|---|---|
| Flutter SDK | ✅ 临时 Flutter 3.50.4 已用于校验 |
| Dart SDK | ✅ 随 Flutter 提供 |
| Java | ⚠️ 已安装 OpenJDK 8（Flutter 需要 JDK 17+） |
| Android SDK | ❌ 未安装 |

当前环境没有 Android SDK，因此本机暂不能编译 APK；CI 的 `mobile` job 会安装 Flutter stable 并执行：

```
flutter create --platforms=android --project-name zcadmin_mobile .
flutter pub get
flutter analyze
flutter build apk --debug
```

真机运行：

```bash
flutter run --dart-define=API_BASE=http://<局域网IP>:8080
```

## 页面

- 经营看板：合同额/回款/未回款/合同数/客户数/商机数 + 近 6 个月趋势

- 登录
- 客户列表
- 客户详情：基本信息 + 联系人 + 商机 + 合同（含已回款）
- 底部导航：客户 / 商机两个列表
- 商机详情：阶段/金额/预计成交 + 转化合同 + 阶段历史
- 回款列表：关键字 + 日期范围筛选，点击进入合同详情
- 审计告警：看板入口 → 全部/我的订阅切换 → 一键处理 + 订阅设置
- IM：会话列表、消息历史、发送、120 秒内撤回
- IoT 设备列表提供历史告警摘要、测量值录入、活动告警确认和[小智设备控制台](../../docs/小智ESP32接入与定制开发.md)。可查看心跳、电量、信号、版本和任务，按权限与硬件能力控制设备、选择预置资源、审核语音申请或选择已登记版本升级。登记固件在 Web 完成。收到近期认证提示后重新登录并核对任务。
- 合同列表 → 合同详情（回款进度 + 最近回款）

## 代码结构

``
lib/
  main.dart              # 入口
  api_client.dart        # 会话 Cookie + 统一错误
  pages/
    login_page.dart
    home_page.dart       # 底部导航
    customers_page.dart
    customer_detail_page.dart
    opportunities_page.dart
    contracts_page.dart
    contract_detail_page.dart
    opportunity_detail_page.dart
``

## 交互

- 客户/商机/合同列表支持下拉刷新（RefreshIndicator）与右上角刷新按钮。

## 弱网重试

IM 和 IoT 用 PendingWrite 按目标与提交内容复用尚未确认的请求编号。成功后清除匹配项，修改内容视为新操作。仅支持当前页面内的手动重试，退出页面或重启后不保留请求。运行 `flutter test test/retry_test.dart` 检查请求编号复用和迟到响应。移动端 CI 在 APK 构建前执行完整测试。

### 小智实时通知

原生设备控制台使用会话 Cookie 订阅单设备 WebSocket，正式环境需 HTTPS 和 WSS。收到 changed 后重新拉取授权快照，断线自动重试，保留前台 15 秒轮询。客户端不保存 MQTT 口令。详见[部署及验收](../../docs/小智ESP32接入与定制开发.md)。
