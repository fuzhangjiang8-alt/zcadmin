// 小智主工程适配层。组件只负责传输，板级驱动由匹配 SKU 的固件显式注册。
#pragma once
#include "esp_err.h"
#include <string>

struct ZcBoardHooks {
    // 仅声明板上已接线、已验证的灯、继电器与资源键处理能力。
    bool (*supports)(const std::string& kind) = nullptr;
    // 在应用主循环中执行，不可阻塞；仅允许固件预先定义的键或通道。
    bool (*apply)(const std::string& kind, const std::string& value, std::string& result) = nullptr;
    // 可信升级器在采集任务中调用。成功时须保留任务编号并重启，正常返回表示失败。
    void (*signed_update)(const std::string& task, const std::string& version,
                          const std::string& digest) = nullptr;
    // 上电完成健康检查后提供待回执的任务与结果，收到平台确认才清除。
    bool (*boot_result)(std::string& task, bool& succeeded) = nullptr;
    void (*boot_confirmed)() = nullptr;
};

/// 在 app.Initialize() 之后调用一次，替代单独的 zc_telemetry_start()，不修改语音服务器。
esp_err_t zc_control_start(ZcBoardHooks hooks = {});
