//! 全量验收流水线（cargo xtask verify）与权限/错误码一致性检查（check-perms）。
//!
//! verify 的步骤与 CI backend job 对齐，包含契约与文档漂移比对（只读比对，
//! 不改工作区文件），避免本地绿灯但契约已漂移。

use std::process::Command;

use crate::workspace_root;

/// 全量验收。CI 与本地使用同一条命令，避免"我本地是好的"。
pub fn verify() -> Result<(), String> {
    println!("== 1/8 代码格式 ==");
    run("node", &["scripts/check-toolchain.mjs"])?;
    run("cargo", &["fmt", "--all", "--check"])?;

    println!("\n== 2/8 Clippy（警告即错误） ==");
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;

    println!("\n== 3/8 单元测试 ==");
    run("cargo", &["test", "--workspace"])?;

    println!("\n== 4/8 架构规则 ==");
    crate::arch_check::arch_check()?;

    // 租户隔离是安全底线：一旦某张表「建了策略却没 FORCE」，
    // 只有表 owner 能绕过，测试和类型系统都发现不了，必须静态守护。
    println!("\n== 5/8 租户隔离（RLS 策略与 FORCE 一致性） ==");
    run("node", &["scripts/check-rls-coverage.mjs"])?;

    // 本地验收与 CI 使用同一权限/错误码门禁，避免 verify 绿但契约检查遗漏。
    println!("\n== 6/8 权限与错误码契约 ==");
    check_perms()?;

    println!("\n== 7/8 OpenAPI、数据库表文档、接口文档及目录漂移 ==");
    crate::openapi_cmd::docs(&["--check".to_owned()])?;

    // 依赖许可证/来源门禁（deny.toml）。advisories 需联网拉取 RustSec 公告库，
    // 本地 verify 只跑离线三项；CI 用完整 `cargo deny check`（含 advisories）。
    println!("\n== 8/8 依赖门禁（cargo-deny：licenses/bans/sources） ==");
    run_deny()?;

    println!("\n✅ 全部通过");
    Ok(())
}

/// 执行 cargo-deny 离线三项检查；工具缺失时给出明确安装提示而不是静默跳过。
fn run_deny() -> Result<(), String> {
    println!("  $ cargo deny check licenses bans sources");
    let status = Command::new("cargo")
        .args(["deny", "check", "licenses", "bans", "sources"])
        .current_dir(workspace_root())
        .status()
        .map_err(|e| {
            format!(
                "无法执行 cargo-deny（{e}）：请先安装（`cargo install cargo-deny --locked`），\
                 CI 由 taiki-e/install-action 安装同一版本线"
            )
        })?;
    if !status.success() {
        return Err(format!(
            "命令失败（退出码 {:?}）: cargo deny check licenses bans sources",
            status.code()
        ));
    }
    Ok(())
}

/// 执行外部命令，失败时带上命令行上下文。
pub(crate) fn run(program: &str, args: &[&str]) -> Result<(), String> {
    println!("  $ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .current_dir(workspace_root())
        .status()
        .map_err(|e| format!("无法执行 {program}: {e}"))?;
    if !status.success() {
        return Err(format!(
            "命令失败（退出码 {:?}）: {program} {}",
            status.code(),
            args.join(" ")
        ));
    }
    Ok(())
}

/// 权限一致性检查：后端声明、前端按钮权限、权限码常量与错误码契约。
///
/// 为什么放在 xtask 而不是只留 node 脚本：
/// AGENTS.md 承诺的入口是 `cargo xtask check-perms`，人和 CI 应使用同一入口，
/// 否则文档与实际命令会长期漂移（历史上正是如此）。
pub fn check_perms() -> Result<(), String> {
    println!("== 权限一致性检查 ==");
    let checks: [&[&str]; 5] = [
        &["scripts/check-perms.mjs"],
        &["scripts/check-frontend-perms.mjs"],
        &["scripts/check-perm-codes.mjs"],
        &["scripts/gen-perm-codes.mjs", "--check"],
        // 错误码契约与 AppError::code() 必须同步（scripts/check-error-codes.mjs）。
        &["scripts/check-error-codes.mjs"],
    ];
    for args in checks {
        println!("  $ node {}", args.join(" "));
        let status = Command::new("node")
            .args(args)
            .current_dir(workspace_root())
            .status()
            .map_err(|e| format!("无法执行 node（权限检查需要 Node.js）: {e}"))?;
        if !status.success() {
            return Err(format!("权限检查失败：node {}", args.join(" ")));
        }
    }
    println!("\n✅ 权限检查通过");
    Ok(())
}
