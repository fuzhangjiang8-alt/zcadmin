# 小智 ESP32 上报组件

这是附加到已有小智 Wi-Fi 固件的 ESP-IDF 源码组件。未知板卡先按[免刷机接入指南](../../docs/小智ESP32接入与定制开发.md)识别。当前目录没有板级引脚、分区、密钥或可直接烧写的固件。

## 绑定到固件

1. 以设备实际使用的 [xiaozhi-esp32](https://github.com/78/xiaozhi-esp32) 版本为基线，先确认原版能编译。复制本目录下的 `components/zc_telemetry` 到小智工程的同名相对位置，不覆盖已有同名组件。
2. 在小智工程 `main/CMakeLists.txt` 的 `idf_component_register` 中给 `PRIV_REQUIRES` 添加 `zc_telemetry`。核对该分支实际依赖及工具链版本，启用 `CONFIG_MBEDTLS_CERTIFICATE_BUNDLE`。本组件只使用 ESP-IDF 自带组件。
3. 按[上游入口](https://github.com/78/xiaozhi-esp32/blob/main/main/main.cc)检查实际代码。包含 `#include "zc_telemetry.h"`，在 NVS 和应用完成初始化后、进入不会返回的主循环前调用一次。若旧版入口结构不同，先适配对应的启动回调。

```cpp
// 示例插入点。保留原有 app.Initialize() 与 app.Run()，不要重复初始化。
const esp_err_t reporting = zc_telemetry_start();
if (reporting != ESP_OK) {
    ESP_LOGW("ZcTelemetry", "Reporting disabled (%s)", esp_err_to_name(reporting));
}
```

## 首次配置

组件只读默认 NVS 中独立的 `zc_iot` 命名空间。由目标硬件已有的可信配置流程写入下面三个字符串并提交。当前没有为未知板型生成烧录分区，也没有通过串口明文下发凭据的入口。

| 键 | 值 |
|---|---|
| host | 纯域名，HTTPS 默认端口 443，不含协议、端口、路径或查询串 |
| device | 已授权的 zcadmin 设备 UUID，指标 free_sram，单位 B |
| token | 安全中心签发的专用应用凭据完整值，不含 Bearer 前缀 |

单独上报时应用凭据只授予 `iot:device:list` 和 `iot:reading:add`，每个设备独立账号、独立凭据。先在测试环境确认账号仅能访问该设备。使用设备已有的受保护配置注入和加密 NVS，未落实凭据保护前仅做无密钥主机测试。禁止把凭据放入源码、构建参数、日志或共享固件。不要覆盖现有 NVS 分区或替换小智 OTA 地址。轮换时更新设备配置后重启。详见[乐鑫 NVS 文档](https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/storage/nvs_flash.html)。

## 控制版接入

控制版额外授予 `iot:device:sync`。设备专用普通账号必须是登记人，应用 ID 匹配设备编码。按[平台接入指南](../../docs/小智ESP32接入与定制开发.md)配置。同步只用 HTTPS Bearer，启用强制额外签名的网关需另行适配。

1. 复制 `main/zc_control.cc`、`main/zc_control.h`、`main/zc_presets.h` 到匹配分支的 main，在组件注册之前将 zc_control.cc 列入源码。核对分支已提供 cJSON、Wi-Fi、ESP 应用描述符、BOARD_NAME、[应用主循环](https://github.com/78/xiaozhi-esp32/blob/main/main/application.cc)及 MCP。检查音频、背光、电池和显示接口，示例按返回 bool 的 SetEmotion 编写，旧分支须适配。
2. 包含 `zc_control.h` 和 `zc_presets.h`。把前面示例的上报启动调用替换为以下代码，两个启动函数只调用一个。无外设时可直接调用 `zc_control_start()`。
3. 板级初始化时按已验证的硬件资源配置 profile。light、relay 为接收绝对开关状态并返回成功标志的函数。sensors 按名称注册短时读取函数，presets 按动作和资源名注册激活函数。参考 [C++ 主机测试](tests/presets_test.cc)。禁止将模拟回调当作实际驱动。按目标板处理引脚、电平、供电保护、素材、持久化和生效时间，未注册的能力或键会被拒绝。

```cpp
// 放在初始化完成、进入 app.Run() 前。profile 需保持整个程序生命周期。
static zc::Profile profile;
ZcBoardHooks hooks;
hooks.supports = [](const std::string& k) { return profile.supports(k); };
hooks.apply = [](const std::string& k, const std::string& v, std::string& result) {
    return profile.apply(k, v, result);
};
const esp_err_t reporting = zc_control_start(hooks);
if (reporting != ESP_OK) {
    ESP_LOGW("ZcTelemetry", "Control disabled (%s)", esp_err_to_name(reporting));
}
```

每轮先同步能力、心跳和上次结果，再上报内存。普通动作安排在小智主循环执行，语音申请需平台批准，网络中断不会自动重投已领取的指令。检查任务栈余量、TLS 峰值内存、低电量与休眠行为，特别是连续对话期间。同步失败时分别核对权限、设备归属、板型、版本字符串和回执，普通上报成功不能证明控制同步成功。

### 可选的签名升级驱动

默认不加入构建。仅面向已有安全启动、应用回滚、防降级、证书包、双 OTA 分区和启动自检的 ESP-IDF 6 项目。不要为试用更改熔丝或分区。需验证旧版和新版都能在自检后确认有效分区并回传升级结果。

- 仅在上述条件齐备时将 `optional/zc_signed_ota.cc` 和头文件加入 main，确认 app_update、esp_http_client、mbedTLS PSA 和 nvs_flash 可用。调用控制启动前，用 `zc_enable_signed_ota(hooks, trustedHost, signedBoardProject, readyCallback)` 配置板内受信域名、该板独占的签名项目名和就绪检查。返回 false 时保持禁用。检查必须确认供电可靠、语音空闲、与原升级流程互斥。
- 将已签名制品部署到受信任站点 `https://<host>/signed/<digest>.bin`，提供准确的 Content-Length。禁止跳转，制品站不接收平台凭据。平台登记的是完整制品摘要和镜像描述符版本，版本应区分不同构建。
- 驱动校验摘要、签名、项目名与版本，写入非运行分区，用 NVS 的 `zc_update` 保存待确认任务并重启。板级启动健康检查须先完成，运行版本匹配且分区状态为 `ESP_OTA_IMG_VALID` 才报告成功。未收到确认应核实实际运行分区和任务，不能仅凭下载成功判断升级成功。参考[乐鑫 OTA 说明](https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/ota.html)。

## 选配 MQTT 即时提醒

控制版使用独立的 [ESP-MQTT](https://docs.espressif.com/projects/esp-mqtt/en/latest/esp32/index.html) 客户端。不要改小智原来的客户端 ID、代理地址和激活流程。只读上报版不用启用。

1. 核对目标工程使用的 ESP-IDF 和现有 MQTT 组件。此适配使用 5.x 及以上的嵌套配置结构。若使用 ESP-IDF 6 且尚未纳入组件，在匹配的小智工程执行 `idf.py add-dependency espressif/mqtt`，核对生成的依赖清单及锁定版本，确保组件在实际构建集合中。
2. 启用证书包，在 `idf.py menuconfig` 的 ZC IoT 中开启 `CONFIG_ZC_IOT_MQTT`。该选项默认关闭。启用后请核对固件体积、空闲堆和同时进行语音、MQTT、HTTPS 时的内存峰值。
3. 在受保护的 `zc_iot` NVS 中继续使用原有 host、device、token。另加 `mq_host`（纯域名字符串）、`mq_pass`（设备独立 MQTT 口令字符串，最多 128 字节），可选 `mq_port`（u16，默认 8883）。用户名和客户端 ID 均为小写设备 UUID。平台应用凭据只用于 HTTPS。
4. 板端仅接受本机主题的完整、非保留 `sync` 消息。订阅成功时补查一次，连续提醒合并到一格队列。即时同步不增加定时读数。执行完成和产生语音申请也会唤醒同步任务。若 MQTT 被禁用、配置缺失或断网，仍按约一分钟周期同步。
5. 先用模拟负载核对领取和回执，测试代理离线、重连、拒绝异机主题、重复通知、语音不中断，再接实际外设。回退时关闭编译选项或撤销对应 MQTT 账号，保持平台 HTTPS 凭据独立。

## 工作方式和测试

- 定时采集间隔为 60 秒，Wi-Fi 已连接且系统时间可用时读取内部剩余内存，发送一条读数。单次 HTTP 超时配置为 7 秒，禁止自动重定向，依赖系统根证书包。成功以 HTTP 200 判定，联调另核验后台历史。当前仅支持直接域名和标准接口路径。
- 网络错误、408、5xx 最多尝试三次，复用同一请求体。429 延后一个采集周期，其他非成功响应停止任务，修正配置后重启。未持久化离线队列，不上传语音或原始日志。
- 主机测试从本目录运行下列命令，生成物放临时目录。固件编译须在已匹配板型的小智工程执行 `idf.py build`，随后检查固件体积和目标分区，再做实机回归。切勿在板型不明时刷写。

```sh
cc -std=c11 -Wall -Wextra -Werror -Icomponents/zc_telemetry components/zc_telemetry/report.c tests/report_test.c -o /tmp/zc-report-test
/tmp/zc-report-test
c++ -std=c++17 -Wall -Wextra -Werror -Imain tests/presets_test.cc -o /tmp/zc-presets-test
/tmp/zc-presets-test
```

参考 [ESP HTTP Client](https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/protocols/esp_http_client.html) 及 [小智工程的组件依赖](https://github.com/78/xiaozhi-esp32/blob/main/main/CMakeLists.txt)。
