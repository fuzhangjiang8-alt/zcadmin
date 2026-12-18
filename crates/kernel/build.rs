//! 构建时仅嵌入仓库 docs 下的 Markdown；排除隐藏文件与符号链接，不接受运行时路径。
use std::env;
use std::fs;
use std::io;
use std::path::Path;

/// 生成只读文档清单到 OUT_DIR；文件增删或正文变化时由 Cargo 重新构建。
fn main() -> io::Result<()> {
    let root = Path::new("../../docs");
    println!("cargo:rerun-if-changed=../../docs");
    if !root.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("docs 必须是实际目录"));
    }
    let mut paths = Vec::new();
    collect(root, "", &mut paths)?;
    paths.sort();
    let mut items = String::from("&[\n");
    for path in paths {
        items.push_str(&format!(
            "SystemDocument {{ path: {path:?}, content: include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../docs/\", {path:?})) }},\n"
        ));
    }
    items.push(']');
    let out = env::var_os("OUT_DIR").ok_or_else(|| io::Error::other("缺少 OUT_DIR"))?;
    fs::write(Path::new(&out).join("documents.rs"), items)
}

/// 使用正斜杠拼相对路径；仅收录普通 Markdown 文件，避免追踪目录外的内容。
fn collect(dir: &Path, prefix: &str, paths: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other("文档名不是 UTF-8"))?;
        if name.starts_with('.') {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(&entry.path(), &format!("{prefix}{name}/"), paths)?;
        } else if kind.is_file() && name.ends_with(".md") {
            paths.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}
