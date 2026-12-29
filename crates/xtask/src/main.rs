//! 工程命令（cargo xtask 模式）。
//!
//! 用法：
//! ```bash
//! cargo xtask doctor              # 环境自检
//! cargo xtask verify              # 全量验收（提交前必须全绿）
//! cargo xtask arch-check          # 架构规则检查（依赖方向、跨插件引用）
//! cargo xtask check-perms         # 权限一致性（后端/前端/权限码常量）
//! cargo xtask new-plugin crm      # 生成插件骨架
//! ```
//!
//! 为什么用 xtask 而不是 shell 脚本：
//! - 跨平台（Windows/macOS/Linux 行为一致）；
//! - 可以被 CI 与人/ AI 以同一种方式调用；
//! - 逻辑是 Rust，出错时能给出可读的上下文。

mod arch_check;
mod arch_check_rules;
mod gen;
mod openapi_cmd;
mod plugin_cmds;
mod verify;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");

    let result = match cmd {
        "doctor" => doctor(),
        "verify" => verify::verify(),
        "arch-check" => arch_check::arch_check(),
        "check-perms" => verify::check_perms(),
        "gen" => match args.get(1) {
            Some(path) => gen::generate(path, &workspace_root()),
            None => Err("用法: cargo xtask gen <schema.toml>".into()),
        },
        "openapi" | "docs" => openapi_cmd::docs(&args[1..]),
        "new-plugin" => match args.get(1) {
            Some(id) => plugin_cmds::new_plugin(id),
            None => {
                Err("用法: cargo xtask new-plugin <id>（id 只能是小写字母/数字/下划线）".into())
            }
        },
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        other => Err(format!(
            "未知命令: {other}（运行 `cargo xtask help` 查看用法）"
        )),
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("\n❌ {msg}");
            ExitCode::FAILURE
        }
    }
}

fn print_help() {
    println!(
        r#"卓才智能 工程命令

  cargo xtask doctor              检查工具链、默认配置及数据库连接串
  cargo xtask verify              验收：fmt + clippy + test + arch-check + RLS + 权限与错误码契约 + 契约及文档漂移 + 依赖门禁
  cargo xtask arch-check          架构规则：内核不得依赖插件，插件之间不得互相引用
  cargo xtask check-perms         权限一致性：后端声明、前端按钮、权限码常量
  cargo xtask new-plugin <id>     生成插件骨架（后端 crate + 迁移 + 注册代码）
  cargo xtask docs                同步 OpenAPI、数据库表文档、接口文档及目录（openapi 为别名）
  cargo xtask docs --watch        监听后端源码和迁移，保存后自动同步
  cargo xtask docs --check        只读检查契约、两份文档与目录
"#
    );
}

/// 工作区根目录 = 本 crate 的 `../../`。
pub(crate) fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("无法定位工作区根目录")
        .to_path_buf()
}

// =============================================================================
// doctor
// =============================================================================

/// 环境自检：把"环境问题"挡在启动之前，而不是让服务跑到一半报错。
fn doctor() -> Result<(), String> {
    println!("== 环境自检 ==");

    // 1. 工具链版本
    for tool in ["rustc", "cargo"] {
        match Command::new(tool).arg("--version").output() {
            Ok(out) => println!(
                "  {tool:<8}: {}",
                String::from_utf8_lossy(&out.stdout).trim()
            ),
            Err(_) => return Err(format!("未找到 {tool}，请先安装 Rust 工具链")),
        }
    }
    match Command::new("cargo").args(["deny", "--version"]).output() {
        Ok(out) if out.status.success() => println!(
            "  cargo-deny: {}",
            String::from_utf8_lossy(&out.stdout).trim()
        ),
        _ => println!("  cargo-deny: 未安装（`cargo xtask verify` 第 8 步需要；可用 `cargo install cargo-deny --locked` 安装）"),
    }

    // 镜像与两个后端 CI 任务必须使用同一工具链。
    verify::run("node", &["scripts/check-toolchain.mjs"])?;

    // 2. 配置文件
    let cfg = workspace_root().join("config/default.toml");
    if cfg.exists() {
        println!("  配置文件: 存在 ({})", cfg.display());
    } else {
        println!("  配置文件: 缺失，将使用默认值 + 环境变量");
    }

    // 3. 数据库连接串
    match std::env::var("DATABASE_URL") {
        Ok(_) => println!("  DATABASE_URL: 已设置"),
        Err(_) => println!("  DATABASE_URL: 未设置（将使用 config/default.toml 中的默认值）"),
    }

    println!("\n✅ 自检完成");
    Ok(())
}
