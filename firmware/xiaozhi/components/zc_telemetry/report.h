// 请求组装独立于硬件，便于主机回归。数组尺寸包含结尾空字符。
#pragma once
#include <stdbool.h>
#include <stdint.h>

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
