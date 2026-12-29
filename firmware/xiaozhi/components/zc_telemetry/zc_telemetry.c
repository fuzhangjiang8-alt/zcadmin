// 小智 Wi-Fi 固件选配任务。缺配置或证书包时不发送，禁止打印凭据及响应内容。
#include "zc_telemetry.h"
#include "report.h"
#include "esp_crt_bundle.h"
#include "esp_heap_caps.h"
#include "esp_http_client.h"
#include "esp_log.h"
#include "esp_random.h"
#include "esp_wifi.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "freertos/queue.h"
#if CONFIG_ZC_IOT_MQTT
#include "mqtt_wake.h"
#endif
#include "nvs.h"
#include <string.h>
#include <time.h>

#if CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
static const char *TAG = "ZcTelemetry";
static char url[224], authorization[208];
static bool started;
static void (*sync_device)(int);
static char sync_url[224];
// 队列随固件常驻，通知只占一格，网络任务异常结束也不会悬挂任务句柄。
static QueueHandle_t wake;

typedef struct {
    char *data;
    size_t size;
    size_t used;
    bool overflow;
} response_t;

// 只接收小型 JSON。超限或分片不完整时整条丢弃，禁止执行截断后的指令。
static esp_err_t receive(esp_http_client_event_t *event) {
    response_t *r = (response_t *)event->user_data;
    if (!r || event->event_id != HTTP_EVENT_ON_DATA || event->data_len <= 0) return ESP_OK;
    size_t len = (size_t)event->data_len;
    if (r->overflow || len >= r->size - r->used) {
        r->overflow = true;
        return ESP_FAIL;
    }
    memcpy(r->data + r->used, event->data, len);
    r->used += len;
    r->data[r->used] = 0;
    return ESP_OK;
}

// 仅读取专用命名空间，绝不重置小智已有的网络、激活或语音设置。
static esp_err_t read_config(void) {
    nvs_handle_t handle;
    esp_err_t err = nvs_open("zc_iot", NVS_READONLY, &handle);
    if (err != ESP_OK) return err;
    zc_settings_t cfg = {0};
    size_t host = sizeof(cfg.host), id = sizeof(cfg.device), token = sizeof(cfg.token);
    err = nvs_get_str(handle, "host", cfg.host, &host);
    if (err == ESP_OK) err = nvs_get_str(handle, "device", cfg.device, &id);
    if (err == ESP_OK) err = nvs_get_str(handle, "token", cfg.token, &token);
    nvs_close(handle);
    if (err == ESP_OK && !zc_endpoint(&cfg, url, authorization)) err = ESP_ERR_INVALID_ARG;
    if (err == ESP_OK) {
        memcpy(sync_url, url, strlen(url) - 8);
        memcpy(sync_url + strlen(url) - 8, "sync", 5);
    }
    return err;
}

// 在独立任务中执行一次有超时的 HTTPS 请求。禁用跳转以防认证头离开指定主机。
static int post_once(const char *endpoint, const char *body, response_t *response) {
    const esp_http_client_config_t config = {
        .url = endpoint,
        .event_handler = receive,
        .user_data = response,
        .method = HTTP_METHOD_POST,
        .timeout_ms = 7000,
        .disable_auto_redirect = true,
        .crt_bundle_attach = esp_crt_bundle_attach,
    };
    esp_http_client_handle_t client = esp_http_client_init(&config);
    if (!client) return 0;
    esp_err_t err = esp_http_client_set_header(client, "Authorization", authorization);
    if (err == ESP_OK) err = esp_http_client_set_header(client, "Content-Type", "application/json");
    if (err == ESP_OK) err = esp_http_client_set_post_field(client, body, (int)strlen(body));
    if (err == ESP_OK) err = esp_http_client_perform(client);
    int status = err == ESP_OK ? esp_http_client_get_status_code(client) : 0;
    esp_http_client_cleanup(client);
    return status;
}

// 首次等待原固件完成启动。仅在已关联 Wi-Fi 且时钟基本有效时采样，不影响配网。
static void run(void *unused) {
    (void)unused;
    const TickType_t period = pdMS_TO_TICKS(60000);
    TickType_t last = xTaskGetTickCount();
    for (;;) {
        TickType_t elapsed = xTaskGetTickCount() - last;
        TickType_t wait = elapsed >= period ? 0 : period - elapsed;
        uint8_t signal;
        if (wake) xQueueReceive(wake, &signal, wait);
        else vTaskDelay(wait);
        bool due = xTaskGetTickCount() - last >= period;
        if (due) last = xTaskGetTickCount();
        // 通知突发时合并并限频，避免重复 TLS 握手挤占语音内存。
        if (!due) vTaskDelay(pdMS_TO_TICKS(250));
        wifi_ap_record_t ap;
        if (esp_wifi_sta_get_ap_info(&ap) != ESP_OK || time(NULL) < 1704067200) continue;
        if (sync_device) sync_device(ap.rssi);
        if (!due) continue;
        uint8_t entropy[16];
        char body[96];
        esp_fill_random(entropy, sizeof(entropy));
        if (!zc_payload(heap_caps_get_free_size(MALLOC_CAP_INTERNAL), entropy, body)) continue;
        for (int n = 0; n < 3; ++n) {
            int status = post_once(url, body, NULL);
            if (status == 200) break;
            ESP_LOGW(TAG, "Reading upload status=%d", status);
            if (!zc_retryable(status)) {
                ESP_LOGW(TAG, "Check server and device configuration before restart");
                vTaskDelete(NULL);
                return;
            }
            if (status == 429) { vTaskDelay(pdMS_TO_TICKS(60000)); break; }
            if (n < 2) vTaskDelay(pdMS_TO_TICKS(3000 << n));
        }
    }
}
#endif

void zc_request_sync(void) {
#if CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
    uint8_t signal = 1;
    if (wake) xQueueOverwrite(wake, &signal);
#endif
}

void zc_voice_id(char id[37]) {
    uint8_t entropy[16];
    esp_fill_random(entropy, sizeof(entropy));
    zc_uuid(entropy, id);
}

int zc_sync_http(const char *body, char *response, size_t capacity) {
#if CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
    if (!started || !body || !response || capacity < 2) return 0;
    response[0] = 0;
    response_t r = {.data = response, .size = capacity};
    int status = post_once(sync_url, body, &r);
    return r.overflow ? 0 : status;
#else
    (void)body; (void)response; (void)capacity;
    return 0;
#endif
}

esp_err_t zc_telemetry_start(void) {
    return zc_telemetry_start_with_sync(NULL);
}

esp_err_t zc_telemetry_start_with_sync(void (*sync)(int)) {
    (void)sync;
#if CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
    if (started) return ESP_ERR_INVALID_STATE;
    esp_err_t err = read_config();
    if (err != ESP_OK) return err;
    sync_device = sync;
    if (sync) wake = xQueueCreate(1, sizeof(uint8_t));
    if (xTaskCreate(run, "zc_report", sync ? 12288 : 8192, NULL, 1, NULL) != pdPASS) {
        if (wake) { vQueueDelete(wake); wake = NULL; }
        return ESP_ERR_NO_MEM;
    }
    started = true;
#if CONFIG_ZC_IOT_MQTT
    if (sync && (!wake || zc_mqtt_start() != ESP_OK))
        ESP_LOGW(TAG, "MQTT unavailable, retaining HTTPS sync");
#endif
    return ESP_OK;
#else
    return ESP_ERR_NOT_SUPPORTED;
#endif
}
