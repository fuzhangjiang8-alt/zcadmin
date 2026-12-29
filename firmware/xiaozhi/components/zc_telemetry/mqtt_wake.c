// MQTT 回调只校验提醒并唤醒 HTTPS 任务，不接收脚本、动作值或平台令牌。
#include "mqtt_wake.h"
#include "report.h"
#include "zc_telemetry.h"
#include "esp_crt_bundle.h"
#include "esp_log.h"
#include "mqtt_client.h"
#include "nvs.h"
#include <string.h>

static char topic[64];
static const char *TAG = "ZcWake";

// 断线由 ESP-MQTT 自动重连，重连后主动补查一次，之后按原心跳保底。
static void on_event(void *arg, esp_event_base_t base, int32_t event_id, void *data) {
    (void)arg;
    (void)base;
    esp_mqtt_event_handle_t e = data;
    if (event_id == MQTT_EVENT_CONNECTED) {
        if (esp_mqtt_client_subscribe(e->client, topic, 1) < 0)
            ESP_LOGW(TAG, "Subscription failed, retaining HTTPS sync");
    } else if (event_id == MQTT_EVENT_SUBSCRIBED) {
        zc_request_sync();
    } else if (event_id == MQTT_EVENT_DATA && e->current_data_offset == 0 &&
               e->total_data_len == e->data_len && e->topic_len > 0 && e->data_len > 0 &&
               zc_is_wake(topic, e->topic, (size_t)e->topic_len, e->data, (size_t)e->data_len, e->retain)) {
        zc_request_sync();
    }
}

esp_err_t zc_mqtt_start(void) {
    nvs_handle_t nvs;
    esp_err_t err = nvs_open("zc_iot", NVS_READONLY, &nvs);
    if (err != ESP_OK) return err;
    char host[128], device[37], pass[129];
    size_t h = sizeof(host), d = sizeof(device), p = sizeof(pass);
    uint16_t port = 8883;
    err = nvs_get_str(nvs, "device", device, &d);
    if (err == ESP_OK) err = nvs_get_str(nvs, "mq_host", host, &h);
    if (err == ESP_OK) err = nvs_get_str(nvs, "mq_pass", pass, &p);
    if (err == ESP_OK) {
        esp_err_t status = nvs_get_u16(nvs, "mq_port", &port);
        if (status != ESP_OK && status != ESP_ERR_NVS_NOT_FOUND) err = status;
    }
    nvs_close(nvs);
    if (err != ESP_OK) return err;
    if (!port || !pass[0] || !zc_wake_topic(device,host,topic)) return ESP_ERR_INVALID_ARG;
    // 主题与独立账号都用小写设备 UUID，不与小智语音 MQTT 共用客户端标识。
    memcpy(device, topic + sizeof("zc/v1/device/") - 1, 36);
    const esp_mqtt_client_config_t config = {
        .broker.address.hostname = host,
        .broker.address.port = port,
        .broker.address.transport = MQTT_TRANSPORT_OVER_SSL,
        .broker.verification.crt_bundle_attach = esp_crt_bundle_attach,
        .credentials.client_id = device,
        .credentials.username = device,
        .credentials.authentication.password = pass,
        .session.keepalive = 30,
        .network.timeout_ms = 7000,
        .network.reconnect_timeout_ms = 10000,
    };
    esp_mqtt_client_handle_t client = esp_mqtt_client_init(&config);
    if (!client) return ESP_FAIL;
    err = esp_mqtt_client_register_event(client, MQTT_EVENT_ANY, on_event, NULL);
    if (err == ESP_OK) err = esp_mqtt_client_start(client);
    if (err != ESP_OK) esp_mqtt_client_destroy(client);
    return err;
}
