//! 架构规则 R4/R5/R6（从 `arch_check` 拆出，控制单文件行数）：
//! unsafe 零容忍、非测试代码禁 unwrap/expect、超长函数告警。

use std::fs;
use std::path::{Path, PathBuf};

use crate::arch_check::collect_rs_files;

/// 生产代码截取：`#[cfg(test)]` 之后的测试区不纳入 R4/R5。
fn main_section(src: &str) -> &str {
    match src.find("#[cfg(test)]") {
        Some(idx) => &src[..idx],
        None => src,
    }
}

fn is_test_file(file: &Path) -> bool {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = file
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name == "tests.rs" || parent == "tests" || name.starts_with("test_")
}

fn business_rs_dirs(root: &Path) -> Vec<PathBuf> {
    vec![
        root.join("crates/kernel/src"),
        root.join("plugins"),
        root.join("apps/server/src"),
    ]
}

/// R4（unsafe 零容忍）/ R5（非测试代码禁 unwrap/expect）。
/// xtask 自身为工程工具（字符串写入等 infallible unwrap）不在受检范围。
pub(crate) fn check_unsafe_and_unwrap(root: &Path, errors: &mut Vec<String>) {
    for dir in business_rs_dirs(root) {
        for file in collect_rs_files(&dir) {
            if is_test_file(&file) {
                continue;
            }
            let Ok(src) = fs::read_to_string(&file) else {
                continue;
            };
            let main = main_section(&src);
            for (i, line) in main.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") {
                    continue;
                }
                if trimmed.contains("unsafe {")
                    || trimmed.contains("unsafe fn")
                    || trimmed.contains("unsafe impl")
                    || trimmed.contains("unsafe trait")
                    || trimmed.contains("unsafe extern")
                {
                    errors.push(format!(
                        "R4 违反：{}:{} 出现 unsafe（项目禁止 unsafe）",
                        file.display(),
                        i + 1
                    ));
                }
            }
            let unwrap_count = main.matches(".unwrap(").count() + main.matches(".expect(").count();
            if unwrap_count > 0 {
                errors.push(format!(
                    "R5 违反：{} 非测试代码出现 {unwrap_count} 处 unwrap/expect（请用 ? / AppError）",
                    file.display()
                ));
            }
        }
    }
}

/// R6：超长函数仅告警（AGENTS.md 函数目标 ≤50 行；存量不阻断，新增应拆分）。
pub(crate) fn check_function_lengths(root: &Path) {
    let mut found: Vec<(usize, String, String)> = Vec::new();
    for dir in business_rs_dirs(root) {
        for file in collect_rs_files(&dir) {
            if is_test_file(&file) {
                continue;
            }
            let Ok(src) = fs::read_to_string(&file) else {
                continue;
            };
            let main = main_section(&src);
            let lines: Vec<&str> = main.lines().collect();
            let mut i = 0;
            while i < lines.len() {
                let trimmed = lines[i].trim();
                let is_fn = (trimmed.starts_with("fn ")
                    || trimmed.contains(" fn ")
                    || trimmed.starts_with("pub fn")
                    || trimmed.starts_with("pub async fn")
                    || trimmed.starts_with("async fn"))
                    && !trimmed.starts_with("//");
                if !is_fn {
                    i += 1;
                    continue;
                }
                // 提取函数名（fn 后的第一个标识符）。
                let name = trimmed
                    .split("fn ")
                    .nth(1)
                    .and_then(|rest| {
                        rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                            .next()
                    })
                    .unwrap_or("?")
                    .to_string();
                let mut depth: i64 = 0;
                let mut started = false;
                let mut j = i;
                while j < lines.len() {
                    for ch in lines[j].chars() {
                        if ch == '{' {
                            depth += 1;
                            started = true;
                        }
                        if ch == '}' {
                            depth -= 1;
                        }
                    }
                    if started && depth <= 0 {
                        break;
                    }
                    j += 1;
                }
                let span = j.saturating_sub(i) + 1;
                if span > 50 {
                    found.push((span, file.display().to_string(), name));
                }
                i = j + 1;
            }
        }
    }
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    if !found.is_empty() {
        println!(
            "  R6 警告：{} 个函数超过 50 行（仅提示，新增代码应拆分）：",
            found.len()
        );
        for (span, file, name) in found.iter().take(15) {
            println!("    {span} 行 {name} ({file})");
        }
    }
}
