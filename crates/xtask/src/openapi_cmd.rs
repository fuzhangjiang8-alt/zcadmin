//! OpenAPI、目录与两份 Markdown 参考文档的统一生成、监听和只读检查。
//!
//! 通过 server 的 --dump-openapi 模式生成：它知道全部插件，
//! 而 xtask 不应该依赖任何插件（否则每加一个插件都要改 xtask）。

use std::io::Write;
use std::process::{Command, Stdio};

use crate::workspace_root;

/// 生成 OpenAPI JSON 字符串（不写文件），供导出与漂移比对共用。
fn openapi_json() -> Result<String, String> {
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

/// 根据参数生成或只读检查契约、表字典及接口文档。监听模式持续运行直至中断。
/// 导出失败、迁移失败、校验不通过或未知参数均返回错误，不回退到旧契约。
pub fn docs(args: &[String]) -> Result<(), String> {
    let script = "scripts/reference-docs.mjs";
    let mode = match args {
        [] => "--write",
        [flag] if flag == "--check" => "--check",
        [flag] if flag == "--watch" => return crate::verify::run("node", &[script, "--watch"]),
        _ => return Err("用法: cargo xtask docs [--check|--watch]".into()),
    };
    let json = openapi_json()?;
    let mut child = Command::new("node")
        .args([script, mode])
        .current_dir(workspace_root())
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动文档生成器失败: {e}"))?;
    let written = child
        .stdin
        .take()
        .ok_or_else(|| "无法打开文档生成器输入流".to_owned())?
        .write_all(json.as_bytes());
    let status = child.wait().map_err(|e| format!("等待生成器失败: {e}"))?;
    written.map_err(|e| format!("传输 OpenAPI 失败: {e}"))?;
    if !status.success() {
        return Err(format!("文档生成或检查失败: {status}"));
    }
    Ok(())
}
