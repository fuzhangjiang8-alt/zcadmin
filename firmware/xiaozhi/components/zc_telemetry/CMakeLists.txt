# 小智旁路上报，仅使用 ESP-IDF 组件，不修改语音协议及板级外设。
set(zc_sources "zc_telemetry.c" "report.c")
if(CONFIG_ZC_IOT_MQTT)
    list(APPEND zc_sources "mqtt_wake.c")
endif()
idf_component_register(SRCS ${zc_sources}
                       INCLUDE_DIRS "include"
                       PRIV_REQUIRES esp_http_client esp_wifi nvs_flash mbedtls esp_hw_support heap freertos log)
if(CONFIG_ZC_IOT_MQTT)
    idf_component_optional_requires(PRIVATE mqtt espressif__mqtt)
endif()
