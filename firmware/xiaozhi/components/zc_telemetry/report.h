// 请求组装独立于硬件，便于主机回归。数组尺寸包含结尾空字符。
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>

/// 构造按设备隔离的固定主题，拒绝无效域名、通配符及非法编码。
bool zc_wake_topic(const char *device, const char *host, char topic[64]);

/// 仅接受本机主题的非保留完整 sync 信号，不解析动作值。
bool zc_is_wake(const char *expected, const char *topic, size_t length, const char *data,
                size_t size, bool retained);

typedef struct {
    char host[128];
    char device[37];
    char token[192];
} zc_settings_t;

/// 仅允许主机名、设备 UUID 和单行应用凭据，组装固定 HTTPS 路径和认证头。
bool zc_endpoint(const zc_settings_t *cfg, char url[224], char auth[208]);

/// 将本次采样的随机字节编码为 UUID v4。
void zc_uuid(const uint8_t entropy[16], char id[37]);

/// 生成可重试的不可变请求体，每次新采样需提供独立的 16 字节随机数。
bool zc_payload(uint32_t bytes, const uint8_t entropy[16], char body[96]);

/// 判断是否允许延迟重试，0 表示传输失败。
bool zc_retryable(int status);
