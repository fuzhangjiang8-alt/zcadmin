// 在小智初始化完成后启动一次，复用现有 Wi-Fi 和 NVS，不干预原固件联网。
#pragma once
#include "esp_err.h"
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/// 读取已预置的 zc_iot 配置并创建低优先级任务。失败只停用采样，调用方不得中止语音启动。
esp_err_t zc_telemetry_start(void);

/// 在同一采样任务中先同步控制台再上报读数，避免并发 TLS 占用。回调接收 Wi-Fi dBm。
esp_err_t zc_telemetry_start_with_sync(void (*sync)(int));

/// 仅向已绑定设备的同步入口提交 JSON。返回 HTTP 状态码，传输失败返回零。
int zc_sync_http(const char *body, char *response, size_t capacity);

/// 非阻塞请求一次即时同步。重复请求自动合并，不改变常规采样频率。
void zc_request_sync(void);

/// 为新的语音意图生成 UUID，设备侧重试应沿用首次结果。
void zc_voice_id(char id[37]);

#ifdef __cplusplus
}
#endif
