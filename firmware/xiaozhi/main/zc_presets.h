// 板级能力映射。只允许写固件时显式注册的通道及预置资源，不解析引脚号或任意文件名。
#pragma once
#include <string>
#include <vector>

namespace zc {
using Name = std::string;
struct Preset {
    const char* kind;
    const char* name;
    bool (*activate)();
};
struct Sensor {
    const char* name;
    bool (*read)(std::string& value);
};

/// 在板级初始化期间配置一次。回调只执行已授权的短操作，通道的电气保护由板级实现。
struct Profile {
    bool (*light)(bool) = nullptr;
    bool (*relay)(bool) = nullptr;
    std::vector<Preset> presets;
    std::vector<Sensor> sensors;

    /// 仅在对应执行回调已注册时发布能力。
    bool supports(const Name& kind) const {
        if (kind=="light") return light!=nullptr;
        if (kind=="relay") return relay!=nullptr;
        if (kind=="sensor") return !sensors.empty();
        if (kind!="logo" && kind!="boot_image" && kind!="persona" && kind!="wake_word") return false;
        for (const auto& entry:presets)
            if (entry.activate && entry.kind && entry.name && kind==entry.kind) return true;
        return false;
    }

    /// 执行一条绝对设定或具名读取。未登记值直接拒绝，不回退到默认通道。
    bool apply(const Name& kind,const Name& value,Name& result) const {
        if (!supports(kind)) return false;
        if (kind=="light" || kind=="relay") {
            if (value!="on" && value!="off") return false;
            return (kind=="light" ? light : relay)(value=="on");
        }
        if (kind=="sensor") {
            for (const auto& s:sensors)
                if (s.name && s.read && value==s.name) return s.read(result);
            return false;
        }
        for (const auto& p:presets)
            if (p.kind && p.name && p.activate && kind==p.kind && value==p.name) return p.activate();
        return false;
    }
};
} // namespace zc
