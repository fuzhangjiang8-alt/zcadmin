// 不接触真实输出引脚。覆盖板级能力发布、预置键名及禁止任意控制。
#include "zc_presets.h"
#include <cassert>
#include <iostream>

static bool lamp;
static int switched;
int main() {
    zc::Profile profile;
    std::string result;
    assert(!profile.supports("relay"));
    assert(!profile.apply("relay","on",result));
    profile.light=[](bool on){lamp=on;return true;};
    profile.relay=[](bool on){switched=on ? 1:0;return true;};
    profile.sensors.push_back({"temperature",[](std::string& r){r="22.6";return true;}});
    assert(profile.apply("light","on",result) && lamp);
    assert(profile.apply("relay","on",result) && switched==1);
    assert(!profile.apply("relay","toggle",result) && switched==1);
    assert(profile.apply("relay","off",result) && switched==0);
    assert(!profile.apply("sensor","gpio0",result));
    assert(profile.apply("sensor","temperature",result) && result=="22.6");
    for (auto k:{"boot_image","logo","persona","wake_word"}) {
        profile.presets.push_back({k,"default",[](){return true;}});
        assert(profile.supports(k));
        assert(profile.apply(k,"default",result));
        assert(!profile.apply(k,"unknown",result));
    }
    assert(!profile.apply("raw","23",result));
    std::cout << "Board action map passed\n";
}
