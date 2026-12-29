// 只在板级开发确认支持安全启动、回滚分区和制品站后引入。
#pragma once
#include "zc_control.h"

/// 初始化受信固件站及本板独占的签名项目名。由板级代码完成启动健康检查，未通过不调用。
bool zc_enable_signed_ota(ZcBoardHooks& hooks, const std::string& trusted_host,
                          const std::string& signed_project, bool (*ready_to_update)());
