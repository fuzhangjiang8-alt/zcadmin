// 受限的上报目标和请求格式，绝不把凭据拼接到 URL。
#include "report.h"
#include <stdio.h>
#include <ctype.h>
#include <string.h>

static bool uuid_text(const char *text) {
    if (strlen(text) != 36) return false;
    for (int i = 0; i < 36; ++i) {
        bool hyphen = i == 8 || i == 13 || i == 18 || i == 23;
        if (hyphen ? text[i] != '-' : !strchr("0123456789abcdefABCDEF", text[i])) return false;
    }
    return true;
}

bool zc_wake_topic(const char *device, const char *host, char topic[64]) {
    const char chars[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-";
    if (!uuid_text(device) || !host[0] || host[0] == '.' || host[strlen(host)-1] == '.' ||
        strspn(host, chars) != strlen(host) || strstr(host, "..")) return false;
    int n = snprintf(topic, 64, "zc/v1/device/%s/wake", device);
    if (n <= 0 || n >= 64) return false;
    for (int i = 0; i < n; ++i) topic[i] = (char)tolower((unsigned char)topic[i]);
    return true;
}

bool zc_is_wake(const char *expected, const char *topic, size_t length, const char *data,
                size_t size, bool retained) {
    return !retained && topic && data && size == 4 && length == strlen(expected) &&
           !memcmp(expected, topic, length) && !memcmp(data, "sync", 4);
}

bool zc_endpoint(const zc_settings_t *cfg, char url[224], char auth[208]) {
    const char chars[] = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-";
    if (!cfg->host[0] || strspn(cfg->host, chars) != strlen(cfg->host) ||
        cfg->host[0] == '.' || strstr(cfg->host, "..") || !uuid_text(cfg->device)) return false;
    if (strncmp(cfg->token, "zcapp.", 6) || strlen(cfg->token) < 52 ||
        strspn(cfg->token, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-")
            != strlen(cfg->token)) return false;
    int a = snprintf(url, 224, "https://%s/api/iot/devices/%s/readings", cfg->host, cfg->device);
    int b = snprintf(auth, 208, "Bearer %s", cfg->token);
    return a > 0 && a < 224 && b > 0 && b < 208;
}

void zc_uuid(const uint8_t entropy[16], char id[37]) {
    const char hex[] = "0123456789abcdef";
    int j = 0;
    for (int i = 0; i < 16; ++i) {
        if (i == 4 || i == 6 || i == 8 || i == 10) id[j++] = '-';
        uint8_t value = entropy[i];
        if (i == 6) value = (value & 0x0f) | 0x40;
        if (i == 8) value = (value & 0x3f) | 0x80;
        id[j++] = hex[value >> 4];
        id[j++] = hex[value & 15];
    }
    id[j] = '\0';
}

bool zc_payload(uint32_t bytes, const uint8_t entropy[16], char body[96]) {
    if (bytes > 1048576) return false;
    char id[37];
    zc_uuid(entropy, id);
    int n = snprintf(body, 96, "{\"request_id\":\"%s\",\"value\":%lu}", id, (unsigned long)bytes);
    return n > 0 && n < 96;
}

bool zc_retryable(int status) {
    return status == 0 || status == 408 || status == 429 || (status >= 500 && status < 600);
}
