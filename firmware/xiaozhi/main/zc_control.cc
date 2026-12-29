// 放入小智 main 目录。复用小智内置 cJSON、板级接口和 MCP，不占用硬件引脚。
#include "zc_control.h"
#include "zc_telemetry.h"
#include "application.h"
#include "audio_codec.h"
#include "backlight.h"
#include "board.h"
#include "display.h"
#include "mcp_server.h"
#include "cJSON.h"
#include "esp_app_desc.h"
#include "esp_heap_caps.h"
#include "esp_wifi.h"
#include <algorithm>
#include <chrono>
#include <cstring>
#include <cstdlib>
#include <memory>
#include <mutex>
#include <string>
#include <vector>

namespace {
using Str = std::string;
using Json = std::unique_ptr<cJSON, decltype(&cJSON_Delete)>;
struct Item { Str id, kind, value; };
struct Ack { Str id, value; bool ok = false; bool boot = false; };
ZcBoardHooks hooks;
std::mutex guard;
Item voice;
std::chrono::steady_clock::time_point voice_until;

// 持锁调用。断网期间的语音请求只在本机保留两分钟，避免重连后才发起过期操作。
void expire_voice() {
    if (!voice.id.empty() && std::chrono::steady_clock::now() >= voice_until) voice = {};
}
Ack receipt;
bool executing = false;
std::vector<Str> supported;

// 只能下发绝对目标值和板上已知资源，拒绝自由文本、路径及控制字符。
bool key(const Str& s) {
    return !s.empty() && s.size() <= 64 && s.find("..") == Str::npos &&
        s.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-") == Str::npos;
}
bool percentage(const Str& s) {
    return !s.empty() && s.size() <= 3 && s.find_first_not_of("0123456789") == Str::npos &&
        (s.size() == 1 || s.front() != '0') && std::atoi(s.c_str()) <= 100;
}
bool has(const Str& k) {
    return std::find(supported.begin(), supported.end(), k) != supported.end();
}
Str field(const cJSON* obj, const char* name) {
    const auto* v = cJSON_GetObjectItemCaseSensitive(obj, name);
    return cJSON_IsString(v) && v->valuestring ? v->valuestring : "";
}

// 在小智事件循环工作，传感器支持内置 Wi-Fi 信号、内部空闲内存及板级扩展。
bool apply(const Item& item, Str& result) {
    auto& board = Board::GetInstance();
    const auto& k = item.kind;
    const auto& v = item.value;
    if (!has(k) || !key(v)) return false;
    if (k == "volume" && percentage(v) && board.GetAudioCodec()) {
        board.GetAudioCodec()->SetOutputVolume(std::atoi(v.c_str()));
        return board.GetAudioCodec()->output_volume() == std::atoi(v.c_str());
    }
    if (k == "screen" && percentage(v) && board.GetBacklight()) {
        board.GetBacklight()->SetBrightness(static_cast<uint8_t>(std::atoi(v.c_str())));
        return true;
    }
    if (k == "expression" && board.GetDisplay()) {
        static const std::vector<Str> emotions = {"neutral","happy","sad","surprised","thinking"};
        if (std::find(emotions.begin(), emotions.end(), v) == emotions.end()) return false;
        return board.GetDisplay()->SetEmotion(v.c_str());
    }
    if (k == "sensor" && v == "free_sram") {
        result = std::to_string(heap_caps_get_free_size(MALLOC_CAP_INTERNAL));
        return true;
    }
    if (k == "sensor" && v == "rssi") {
        wifi_ap_record_t info{};
        if (esp_wifi_sta_get_ap_info(&info) != ESP_OK) return false;
        result = std::to_string(info.rssi);
        return true;
    }
    if ((k == "light" || k == "relay") && v != "on" && v != "off") return false;
    return hooks.apply && hooks.supports && hooks.supports(k) && hooks.apply(k,v,result);
}

// 不把排入主循环当作执行成功。等待实际处理结果后再在下一次心跳回执。
void deliver(const cJSON* data) {
    const Item item{field(data,"id"),field(data,"kind"),field(data,"argument")};
    if (item.id.size() != 36 || !key(item.id) || !has(item.kind)) return;
    if (item.kind == "ota") {
        const Str target = field(data,"target");
        const Str digest = field(data,"digest");
        if (hooks.signed_update && key(target) && digest.size() == 64 &&
            digest.find_first_not_of("0123456789abcdef") == Str::npos &&
            target != esp_app_get_description()->version) {
            hooks.signed_update(item.id,target,digest);
        }
        std::lock_guard<std::mutex> lock(guard);
        receipt = {item.id,"update_rejected",false,false};
        zc_request_sync();
        return;
    }
    {
        std::lock_guard<std::mutex> lock(guard);
        executing = true;
    }
    Application::GetInstance().Schedule([item]() {
        Str result;
        bool ok = apply(item,result);
        if (!result.empty() && !key(result)) { ok = false; result = "invalid_result"; }
        std::lock_guard<std::mutex> lock(guard);
        receipt = {item.id,result.empty() ? (ok ? "ok" : "unsupported") : result,ok,false};
        executing = false;
        zc_request_sync();
    });
}

// 单任务内串行发送回执。语音意图单独一轮提交，避免审批冲突影响执行回执。
void sync_device(int rssi) {
    Item request;
    Ack ack;
    {
        std::lock_guard<std::mutex> lock(guard);
        if (executing) return;
        expire_voice();
        ack = receipt;
        if (ack.id.empty()) request = voice;
    }
    Json root(cJSON_CreateObject(), cJSON_Delete);
    if (!root) return;
    cJSON_AddStringToObject(root.get(),"board",BOARD_NAME);
    cJSON_AddStringToObject(root.get(),"firmware",esp_app_get_description()->version);
    cJSON_AddNumberToObject(root.get(),"rssi",rssi);
    int level = 0;
    bool charging = false, discharging = false;
    if (Board::GetInstance().GetBatteryLevel(level,charging,discharging) && level >= 0 && level <= 100)
        cJSON_AddNumberToObject(root.get(),"battery",level);
    auto* caps = cJSON_AddArrayToObject(root.get(),"capabilities");
    if (!caps) return;
    for (const auto& k : supported) cJSON_AddItemToArray(caps,cJSON_CreateString(k.c_str()));
    if (!ack.id.empty()) {
        auto* obj = cJSON_AddObjectToObject(root.get(),"receipt");
        if (!obj || !cJSON_AddStringToObject(obj,"id",ack.id.c_str()) ||
            !cJSON_AddBoolToObject(obj,"success",ack.ok) ||
            !cJSON_AddStringToObject(obj,"result",ack.value.c_str())) return;
    } else if (!request.id.empty()) {
        auto* obj = cJSON_AddObjectToObject(root.get(),"voice");
        if (!obj || !cJSON_AddStringToObject(obj,"request_id",request.id.c_str()) ||
            !cJSON_AddStringToObject(obj,"kind",request.kind.c_str()) ||
            !cJSON_AddStringToObject(obj,"argument",request.value.c_str())) return;
    }
    static char body[1024], response[1024];
    if (!cJSON_PrintPreallocated(root.get(),body,sizeof(body),false)) return;
    int status = zc_sync_http(body,response,sizeof(response));
    if (status != 200) {
        // 冲突时放弃未获准的语音申请，绝不在日后自动批准。
        if (status == 409 && !request.id.empty()) {
            std::lock_guard<std::mutex> lock(guard);
            if (voice.id == request.id) voice = {};
        }
        return;
    }
    Json envelope(cJSON_Parse(response), cJSON_Delete);
    auto* data = cJSON_GetObjectItemCaseSensitive(envelope.get(),"data");
    if (!cJSON_IsNull(data) && !cJSON_IsObject(data)) return;
    {
        std::lock_guard<std::mutex> lock(guard);
        if (!ack.id.empty()) receipt = {};
        if (!request.id.empty() && voice.id == request.id) voice = {};
    }
    if (ack.boot && hooks.boot_confirmed) hooks.boot_confirmed();
    if (cJSON_IsObject(data)) deliver(data);
}

// 语音可以读取本机状态。写操作只进入人工审批，既不直接操作硬件也不接受任意函数名。
void register_voice() {
    auto& mcp = McpServer::GetInstance();
    mcp.AddTool("self.zc.status","Read local board, version, battery and Wi-Fi strength",
        PropertyList(), [](const PropertyList&) -> ReturnValue {
            Str info = Str(BOARD_NAME) + " firmware " + esp_app_get_description()->version;
            wifi_ap_record_t ap{};
            if (esp_wifi_sta_get_ap_info(&ap) == ESP_OK) info += " WiFi " + std::to_string(ap.rssi) + " dBm";
            int level = 0;
            bool c = false, d = false;
            if (Board::GetInstance().GetBatteryLevel(level,c,d) && level >= 0 && level <= 100)
                info += " battery " + std::to_string(level) + "%";
            return info;
        });
    mcp.AddTool("self.zc.request","Request volume, screen, light, relay or sensor. Requires operator approval.",
        PropertyList({Property("kind",kPropertyTypeString), Property("value",kPropertyTypeString)}),
        [](const PropertyList& args) -> ReturnValue {
            const auto k = args["kind"].value<Str>();
            const auto v = args["value"].value<Str>();
            const bool valid = ((k=="volume" || k=="screen") && percentage(v)) ||
                ((k=="light" || k=="relay") && (v=="on" || v=="off")) || (k=="sensor" && key(v));
            if (!valid || !has(k)) return Str("unsupported");
            std::lock_guard<std::mutex> lock(guard);
            expire_voice();
            if (!voice.id.empty() || !receipt.id.empty() || executing) return Str("busy");
            char id[37];
            zc_voice_id(id);
            voice = {id,k,v};
            voice_until = std::chrono::steady_clock::now() + std::chrono::minutes(2);
            zc_request_sync();
            return Str("等待同步和人工审批，尚未执行");
        });
}
} // namespace

esp_err_t zc_control_start(ZcBoardHooks config) {
    if (!supported.empty()) return ESP_ERR_INVALID_STATE;
    hooks = config;
    auto& board = Board::GetInstance();
    supported = {"sensor"};
    if (board.GetAudioCodec()) supported.emplace_back("volume");
    if (board.GetBacklight()) supported.emplace_back("screen");
    if (board.GetDisplay()) supported.emplace_back("expression");
    for (auto k : {"light","relay","boot_image","logo","wake_word","persona"})
        if (hooks.supports && hooks.apply && hooks.supports(k)) supported.emplace_back(k);
    if (hooks.signed_update && hooks.boot_result && hooks.boot_confirmed) {
        supported.emplace_back("ota");
        if (hooks.boot_result(receipt.id,receipt.ok)) {
            receipt.value = receipt.ok ? "boot_ok" : "rollback";
            receipt.boot = true;
        } else receipt = {};
    }
    const auto err = zc_telemetry_start_with_sync(sync_device);
    if (err == ESP_OK) register_voice();
    return err;
}
