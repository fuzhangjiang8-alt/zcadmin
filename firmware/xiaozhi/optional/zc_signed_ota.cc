// 可选 ESP-IDF 6 升级驱动。未显式加入构建时完全不运行。严禁为接入而更改启动安全配置。
#include "zc_signed_ota.h"
#include "sdkconfig.h"
#if CONFIG_SECURE_BOOT && CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE && CONFIG_BOOTLOADER_APP_ANTI_ROLLBACK && CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
#include "esp_app_desc.h"
#include "esp_crt_bundle.h"
#include "esp_http_client.h"
#include "esp_ota_ops.h"
#include "esp_system.h"
#include "nvs.h"
#include "psa/crypto.h"
#include <algorithm>
#include <cstring>
#include <memory>

namespace {
using Str = std::string;
Str host, project;
bool (*ready)() = nullptr;
struct Marker { char job[37]; char target[65]; };

// 用同一条 NVS 记录保存任务和目标。仅在平台确认回执后清除。
bool marker(Marker* row, bool write) {
    nvs_handle_t handle;
    if (nvs_open("zc_update", write ? NVS_READWRITE : NVS_READONLY, &handle) != ESP_OK) return false;
    size_t size = sizeof(Marker);
    esp_err_t err;
    if (!write) err = nvs_get_blob(handle,"pending",row,&size);
    else if (row) err = nvs_set_blob(handle,"pending",row,size);
    else err = nvs_erase_key(handle,"pending");
    if (write && err == ESP_OK) err = nvs_commit(handle);
    nvs_close(handle);
    return err == ESP_OK && size == sizeof(Marker);
}

// 对收到的完整制品求摘要，同时仅写入非运行分区。签名校验交给已启用 Secure Boot 的 IDF。
bool receive(esp_http_client_handle_t client, const esp_partition_t* part, int64_t length,
             const Str& digest) {
    if (length <= 0 || length > part->size || psa_crypto_init() != PSA_SUCCESS) return false;
    psa_hash_operation_t hash = PSA_HASH_OPERATION_INIT;
    if (psa_hash_setup(&hash,PSA_ALG_SHA_256) != PSA_SUCCESS) return false;
    esp_ota_handle_t out;
    if (esp_ota_begin(part,static_cast<size_t>(length),&out) != ESP_OK) {
        psa_hash_abort(&hash);
        return false;
    }
    static uint8_t bytes[2048];
    while (length > 0) {
        const int to_read = static_cast<int>(std::min<int64_t>(length,sizeof(bytes)));
        const int n = esp_http_client_read(client,reinterpret_cast<char*>(bytes),to_read);
        if (n <= 0 || psa_hash_update(&hash,bytes,n) != PSA_SUCCESS || esp_ota_write(out,bytes,n) != ESP_OK)
            break;
        length -= n;
    }
    uint8_t computed[32];
    size_t count = 0;
    bool ok = length == 0 && esp_http_client_is_complete_data_received(client) &&
              psa_hash_finish(&hash,computed,sizeof(computed),&count) == PSA_SUCCESS && count == 32;
    psa_hash_abort(&hash);
    constexpr char hex[] = "0123456789abcdef";
    for (size_t i = 0; ok && i < count; ++i)
        ok = digest[2*i] == hex[computed[i] >> 4] && digest[2*i+1] == hex[computed[i] & 15];
    if (!ok) { esp_ota_abort(out); return false; }
    return esp_ota_end(out) == ESP_OK;
}

// 制品站来自板上可信配置，只按摘要取文件，不跟随跳转，不发送平台凭据。
void install(const Str& task,const Str& version,const Str& digest) {
    if (!ready || !ready() || task.size()!=36 || version.empty() || version.size()>64 ||
        digest.size()!=64 || digest.find_first_not_of("0123456789abcdef")!=Str::npos) return;
    const auto* part = esp_ota_get_next_update_partition(nullptr);
    if (!part || part == esp_ota_get_running_partition()) return;
    const auto url = "https://" + host + "/signed/" + digest + ".bin";
    esp_http_client_config_t config{};
    config.url=url.c_str();
    config.timeout_ms=10000;
    config.disable_auto_redirect=true;
    config.crt_bundle_attach=esp_crt_bundle_attach;
    auto* client=esp_http_client_init(&config);
    if (!client) return;
    bool ok=false;
    if (esp_http_client_open(client,0)==ESP_OK) {
        const auto size=esp_http_client_fetch_headers(client);
        ok = esp_http_client_get_status_code(client)==200 && receive(client,part,size,digest);
        esp_http_client_close(client);
    }
    esp_http_client_cleanup(client);
    esp_app_desc_t desc{};
    if (!ok || esp_ota_get_partition_description(part,&desc)!=ESP_OK ||
        strnlen(desc.project_name,sizeof(desc.project_name))>=sizeof(desc.project_name) ||
        strnlen(desc.version,sizeof(desc.version))>=sizeof(desc.version) ||
        project!=desc.project_name || version!=desc.version || !ready()) return;
    Marker pending{};
    memcpy(pending.job,task.data(),task.size());
    memcpy(pending.target,version.data(),version.size());
    if (!marker(&pending,true)) return;
    if (esp_ota_set_boot_partition(part)!=ESP_OK) {marker(nullptr,true);return;}
    esp_restart();
}

// 板级健康检查已通过且运行分区已被确认有效，才允许上报成功。
bool boot_result(Str& task,bool& success) {
    Marker m{};
    if (!marker(&m,false) || m.job[36] || m.target[64] || strlen(m.job)!=36) return false;
    task=m.job;
    esp_ota_img_states_t state;
    success=Str(m.target)==esp_app_get_description()->version &&
        esp_ota_get_state_partition(esp_ota_get_running_partition(),&state)==ESP_OK &&
        state==ESP_OTA_IMG_VALID;
    return true;
}
} // namespace
#endif

bool zc_enable_signed_ota(ZcBoardHooks& hooks,const std::string& trusted_host,
                          const std::string& signed_project,bool (*ready_to_update)()) {
#if CONFIG_SECURE_BOOT && CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE && CONFIG_BOOTLOADER_APP_ANTI_ROLLBACK && CONFIG_MBEDTLS_CERTIFICATE_BUNDLE
    if (!ready_to_update || trusted_host.empty() || trusted_host.size()>127 ||
        trusted_host.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.-")!=std::string::npos ||
        signed_project.empty() || signed_project!=esp_app_get_description()->project_name) return false;
    host=trusted_host;
    project=signed_project;
    ready=ready_to_update;
    hooks.signed_update=install;
    hooks.boot_result=boot_result;
    hooks.boot_confirmed=[](){ marker(nullptr,true); };
    return true;
#else
    (void)hooks; (void)trusted_host; (void)signed_project; (void)ready_to_update;
    return false;
#endif
}
