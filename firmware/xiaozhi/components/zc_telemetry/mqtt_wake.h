// 只在启用 ESP-MQTT 的构建引用。每台板一次初始化，失败保留 HTTPS。
#pragma once
#include "esp_err.h"

/// 从加密 NVS 读取独立 broker 身份并订阅本机主题。返回启动状态。
esp_err_t zc_mqtt_start(void);
