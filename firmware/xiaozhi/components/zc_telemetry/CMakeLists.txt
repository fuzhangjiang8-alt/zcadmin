# 小智旁路上报，仅使用 ESP-IDF 组件，不修改语音协议及板级外设。
idf_component_register(SRCS "zc_telemetry.c" "report.c"
                       INCLUDE_DIRS "include"
                       PRIV_REQUIRES esp_http_client esp_wifi nvs_flash mbedtls esp_hw_support heap freertos log)
