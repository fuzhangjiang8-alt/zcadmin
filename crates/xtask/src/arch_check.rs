//! 架构规则检查（cargo xtask arch-check）。
//!
//! - R1：内核不得依赖插件（防止地基反向依赖业务）；
//! - R2：插件之间不得互相 `use` 或通过 Cargo.toml 路径依赖（跨插件协作只能走事件或公共契约）；
//! - R3：业务源码单文件行数上限（AGENTS.md 规定 ≤ 300 行，数据/生成物文件显式豁免）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::workspace_root;

/// 架构规则检查入口。
pub fn arch_check() -> Result<(), String> {
    let root = workspace_root();
    let mut errors: Vec<String> = Vec::new();

    check_kernel_deps(&root, &mut errors)?;
    check_plugin_isolation(&root, &mut errors)?;
    check_line_limits(&root, &mut errors);
    crate::arch_check_rules::check_unsafe_and_unwrap(&root, &mut errors);
    crate::arch_check_rules::check_function_lengths(&root);

    if errors.is_empty() {
        println!("  架构规则检查通过（依赖方向 / 跨插件隔离 / 单文件 ≤ 300 行 / unsafe 零容忍 / 生产代码无 unwrap-expect）");
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// R1：内核不得直接或以路径别名依赖任何插件。
fn check_kernel_deps(root: &Path, errors: &mut Vec<String>) -> Result<(), String> {
    let kernel_manifest = root.join("crates/kernel/Cargo.toml");
    let content = fs::read_to_string(&kernel_manifest)
        .map_err(|e| format!("读取 {} 失败: {e}", kernel_manifest.display()))?;
    for line in content.lines() {
        let l = line.trim();
        if l.starts_with("plugin-") || l.starts_with("plugin_") {
            errors.push(format!("R1 违反：crates/kernel 依赖了插件 `{l}`"));
        }
        // 改名依赖（别名 + path 指向 plugins/）绕过上行前缀检查，一并拦截。
        if l.contains("path") && (l.contains("plugins/") || l.contains("plugins\\")) {
            errors.push(format!("R1 违反：crates/kernel 以路径依赖插件 `{l}`"));
        }
    }
    Ok(())
}

/// R2 / R2b：插件源码不得互相 `use`，Cargo.toml 不得以路径依赖另一插件。
fn check_plugin_isolation(root: &Path, errors: &mut Vec<String>) -> Result<(), String> {
    let plugins_dir = root.join("plugins");
    if !plugins_dir.exists() {
        return Ok(());
    }
    let entries: Vec<_> = fs::read_dir(&plugins_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| e.path().is_dir())
        .collect();
    let plugin_names: Vec<String> = entries
        .iter()
        .map(|e| e.file_name().to_string_lossy().replace('_', "-"))
        .collect();

    for (entry, me) in entries.iter().zip(plugin_names.iter()) {
        for file in collect_rs_files(&entry.path()) {
            let src = fs::read_to_string(&file).unwrap_or_default();
            for other_name in &plugin_names {
                if other_name == me {
                    continue;
                }
                let needle = format!("plugin_{}::", other_name.replace('-', "_"));
                let needle_alt = format!("use {}::", other_name.replace('-', "_"));
                if src.contains(&needle) || src.contains(&needle_alt) {
                    errors.push(format!(
                        "R2 违反：{} 直接引用了插件 `{}`（应改用领域事件）",
                        file.display(),
                        other_name
                    ));
                }
            }
        }
        let manifest = entry.path().join("Cargo.toml");
        if let Ok(content) = fs::read_to_string(&manifest) {
            for line in content.lines() {
                let l = line.trim();
                for other_name in &plugin_names {
                    if other_name != me
                        && (l.contains(&format!("../{other_name}"))
                            || l.contains(&format!("..\\{other_name}")))
                    {
                        errors.push(format!(
                            "R2 违反：{} 路径依赖了插件 `{other_name}`（应改用领域事件）",
                            manifest.display()
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// R3：业务源码单文件行数上限（AGENTS.md 规定 ≤ 300 行）。
fn check_line_limits(root: &Path, errors: &mut Vec<String>) {
    let watched_dirs = [
        root.join("crates/kernel/src"),
        root.join("crates/xtask/src"),
        root.join("plugins"),
        root.join("apps/server/src"),
        root.join("frontend/src/views"),
        root.join("frontend/src/plugins"),
        root.join("frontend/src/features"),
        root.join("frontend/src/components"),
        root.join("frontend/src/api"),
        root.join("frontend/src/composables"),
        root.join("frontend/src/stores"),
    ];
    for dir in &watched_dirs {
        for file in collect_source_files(dir) {
            // 生成物（API 类型）与 i18n 语言包是数据文件，不按源码行数约束，
            // 但生成物必须由生成器维护（见 AGENTS.md 第 6 节），此处显式豁免并注明。
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parent = file
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if name == "api.d.ts" || parent == "i18n" {
                continue;
            }
            if let Ok(src) = fs::read_to_string(&file) {
                let count = src.lines().count();
                if count > 300 {
                    errors.push(format!(
                        "R3 违反：{} 共 {} 行，超过 300 行上限（请按职责拆分模块）",
                        file.display(),
                        count
                    ));
                }
            }
        }
    }
}

/// 递归收集目录下的 `.rs` 文件。
pub(crate) fn collect_rs_files(dir: &Path) -> Vec<PathBuf> {
    collect_files_by_ext(dir, &["rs"])
}

/// 递归收集业务源码文件（`.rs` / `.vue` / `.ts`）。
fn collect_source_files(dir: &Path) -> Vec<PathBuf> {
    collect_files_by_ext(dir, &["rs", "vue", "ts"])
}

/// 按扩展名递归收集文件。
fn collect_files_by_ext(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(collect_files_by_ext(&p, exts));
            } else if p
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| exts.contains(&ext))
            {
                out.push(p);
            }
        }
    }
    out
}
