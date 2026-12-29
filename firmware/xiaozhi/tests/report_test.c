// 主机回归。只用合成内存和模拟配置，不需要真实设备或网络。
#include "report.h"
#include <assert.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    char body[96], copy[96], url[224], auth[208];
    uint8_t bytes[16] = {0};
    assert(zc_payload(25123, bytes, body));
    assert(strcmp(body, "{\"request_id\":\"00000000-0000-4000-8000-000000000000\",\"value\":25123}") == 0);
    assert(zc_payload(25123, bytes, copy) && !strcmp(body, copy));
    bytes[15] = 9;
    assert(zc_payload(25123, bytes, copy) && strcmp(body, copy));
    assert(zc_payload(0, bytes, copy) && zc_payload(1048576, bytes, copy));
    assert(!zc_payload(1048577, bytes, copy));
    zc_settings_t cfg = {"device.example.invalid", "00000000-0000-4000-8000-000000000000", ""};
    assert(!zc_endpoint(&cfg, url, auth));
    snprintf(cfg.token, sizeof(cfg.token), "zcapp.%s.sample.%043d", cfg.device, 0);
    assert(zc_endpoint(&cfg, url, auth));
    assert(strcmp(url, "https://device.example.invalid/api/iot/devices/00000000-0000-4000-8000-000000000000/readings") == 0);
    assert(!strncmp(auth, "Bearer ", 7) && !strcmp(auth + 7, cfg.token));
    cfg.host[1] = '/';
    assert(!zc_endpoint(&cfg, url, auth));
    cfg.host[1] = 'e';
    cfg.device[0] = '?';
    assert(!zc_endpoint(&cfg, url, auth));
    cfg.device[0] = '0';
    cfg.token[27] = '\n';
    assert(!zc_endpoint(&cfg, url, auth));
    assert(zc_retryable(0) && zc_retryable(408) && zc_retryable(429) && zc_retryable(503));
    assert(!zc_retryable(200) && !zc_retryable(302) && !zc_retryable(401) && !zc_retryable(409));
    char topic[64];
    cfg.device[0] = 'A';
    assert(zc_wake_topic(cfg.device, cfg.host, topic));
    assert(!strcmp(topic, "zc/v1/device/a0000000-0000-4000-8000-000000000000/wake"));
    assert(zc_is_wake(topic, topic, strlen(topic), "sync", 4, false));
    assert(!zc_is_wake(topic, topic, strlen(topic), "sync", 4, true));
    assert(!zc_is_wake(topic, topic, strlen(topic), "sync", 3, false));
    assert(!zc_is_wake(topic, topic, strlen(topic), "open", 4, false));
    assert(!zc_is_wake(topic, "zc/v1/device/other/wake", 23, "sync", 4, false));
    assert(!zc_wake_topic(cfg.device, "mqtt://host", topic));
    cfg.device[0] = '#';
    assert(!zc_wake_topic(cfg.device, cfg.host, topic));
    puts("Report, retry policy and MQTT wake checks passed");
    return 0;
}
