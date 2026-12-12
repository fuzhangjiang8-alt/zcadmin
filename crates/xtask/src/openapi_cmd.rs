//! OpenAPI 契约导出与漂移检查。
//!
//! 通过 server 的 --dump-openapi 模式生成：它知道全部插件，
//! 而 xtask 不应该依赖任何插件（否则每加一个插件都要改 xtask）。

use std::fs;
use std::process::Command;

use crate::workspace_root;

/// 生成 OpenAPI JSON 字符串（不写文件），供导出与漂移比对共用。
pub fn openapi_json() -> Result<String, String> {
    let output = Command::new("cargo")
        .args(["run", "-q", "-p", "server", "--", "--dump-openapi"])
        .current_dir(workspace_root())
        .output()
        .map_err(|e| format!("执行 server --dump-openapi 失败: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "server --dump-openapi 退出异常: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }

    let json =
        String::from_utf8(output.stdout).map_err(|e| format!("OpenAPI 输出不是合法 UTF-8: {e}"))?;

    // 先校验 JSON 合法性，避免把半截输出写进契约文件
    serde_json::from_str::<serde_json::Value>(&json)
        .map_err(|e| format!("OpenAPI 输出不是合法 JSON: {e}"))?;

    Ok(json)
}

/// 导出 OpenAPI 契约到 `contracts/openapi.json`（入库以便在 PR 中看到契约 diff）。
pub fn openapi() -> Result<(), String> {
    let json = openapi_json()?;
    let out_dir = workspace_root().join("contracts");
    fs::create_dir_all(&out_dir).map_err(|e| format!("创建 contracts 目录失败: {e}"))?;
    let out = out_dir.join("openapi.json");
    fs::write(&out, json).map_err(|e| format!("写入 {} 失败: {e}", out.display()))?;

    println!("✅ 已生成接口契约: {}", out.display());
    Ok(())
}

/// 只读漂移比对：生成结果与已入库契约不一致即失败（不修改工作区文件）。
/// 与 `cargo xtask openapi` 后比对 git diff 等价，但本地 verify 可直接执行。
pub fn check_drift() -> Result<(), String> {
    let generated = openapi_json()?;
    let out = workspace_root().join("contracts").join("openapi.json");
    let existing =
        fs::read_to_string(&out).map_err(|e| format!("读取 {} 失败: {e}", out.display()))?;
    if generated.trim_end() != existing.trim_end() {
        return Err(format!(
            "{} 与当前代码不一致，请本地执行 `cargo xtask openapi` 并提交",
            out.display()
        ));
    }
    println!("  OpenAPI 契约与代码一致");
    Ok(())
}
