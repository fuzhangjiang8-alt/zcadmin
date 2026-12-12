//! 上传文件类型校验（纯函数，不做 IO，便于单测）。
//!
//! # 为什么需要
//!
//! 此前 MIME 完全取客户端声明，扩展名与内容都不校验：可以上传 `.exe`、`.html`、
//! `.svg`（可内嵌脚本）等高危文件并被其他用户下载。下载虽强制 `attachment` + `nosniff`，
//! 浏览器不会内联执行，但文件仍可被用作恶意软件分发载体。
//!
//! # 策略
//!
//! 1. **扩展名白名单**：只放行常见办公/图片/压缩/文本类型；
//! 2. **魔数校验**：二进制类型的文件头必须与扩展名一致（改后缀伪装会被拒绝）；
//! 3. **MIME 由服务端决定**：以扩展名映射为准，忽略客户端 `Content-Type`；
//! 4. **文本类型**：不允许含 NUL 字节（二进制冒充文本）。
//!
//! # 边界
//!
//! 只做类型/一致性校验，不替代病毒扫描；OOXML（xlsx/docx/pptx）是 zip 容器，
//! 这里只校验 zip 头，不解压检查内部结构。

/// 单个允许类型：扩展名、服务端 MIME、魔数规则。
struct AllowedType {
    ext: &'static str,
    mime: &'static str,
    magic: Magic,
}

/// 魔数规则。
enum Magic {
    /// 文件头必须以其中任一前缀开头。
    Prefix(&'static [&'static [u8]]),
    /// 纯文本：不含 NUL 字节即可。
    Text,
}

const ZIP: &[&[u8]] = &[b"PK\x03\x04", b"PK\x05\x06"];

/// 允许的类型表。新增类型必须同时给出魔数规则；禁止加入可执行/脚本/可内嵌脚本的类型
/// （exe、dll、bat、cmd、ps1、sh、js、html、htm、svg、xml 等）。
const ALLOWED: &[AllowedType] = &[
    AllowedType {
        ext: "pdf",
        mime: "application/pdf",
        magic: Magic::Prefix(&[b"%PDF-"]),
    },
    AllowedType {
        ext: "png",
        mime: "image/png",
        magic: Magic::Prefix(&[b"\x89PNG\r\n\x1a\n"]),
    },
    AllowedType {
        ext: "jpg",
        mime: "image/jpeg",
        magic: Magic::Prefix(&[b"\xff\xd8\xff"]),
    },
    AllowedType {
        ext: "jpeg",
        mime: "image/jpeg",
        magic: Magic::Prefix(&[b"\xff\xd8\xff"]),
    },
    AllowedType {
        ext: "gif",
        mime: "image/gif",
        magic: Magic::Prefix(&[b"GIF87a", b"GIF89a"]),
    },
    AllowedType {
        ext: "webp",
        mime: "image/webp",
        magic: Magic::Prefix(&[b"RIFF"]),
    },
    AllowedType {
        ext: "zip",
        mime: "application/zip",
        magic: Magic::Prefix(ZIP),
    },
    AllowedType {
        ext: "xlsx",
        mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        magic: Magic::Prefix(ZIP),
    },
    AllowedType {
        ext: "docx",
        mime: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        magic: Magic::Prefix(ZIP),
    },
    AllowedType {
        ext: "pptx",
        mime: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        magic: Magic::Prefix(ZIP),
    },
    // 旧版 Office（OLE2 复合文档）
    AllowedType {
        ext: "xls",
        mime: "application/vnd.ms-excel",
        magic: Magic::Prefix(&[b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"]),
    },
    AllowedType {
        ext: "doc",
        mime: "application/msword",
        magic: Magic::Prefix(&[b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"]),
    },
    AllowedType {
        ext: "ppt",
        mime: "application/vnd.ms-powerpoint",
        magic: Magic::Prefix(&[b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1"]),
    },
    AllowedType {
        ext: "txt",
        mime: "text/plain; charset=utf-8",
        magic: Magic::Text,
    },
    AllowedType {
        ext: "csv",
        mime: "text/csv; charset=utf-8",
        magic: Magic::Text,
    },
    AllowedType {
        ext: "md",
        mime: "text/plain; charset=utf-8",
        magic: Magic::Text,
    },
    AllowedType {
        ext: "json",
        mime: "application/json",
        magic: Magic::Text,
    },
];

/// 取文件名最后一个扩展名（小写）；无扩展名返回 `None`。
fn extension(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (stem, ext) = base.rsplit_once('.')?;
    if stem.is_empty() || ext.is_empty() {
        return None;
    }
    Some(ext.to_ascii_lowercase())
}

/// 双扩展名绕过检查：`report.pdf.exe` 这类名称中，倒数第二段若是高危扩展名则拒绝。
const DANGEROUS_EXTS: &[&str] = &[
    "exe", "dll", "bat", "cmd", "com", "scr", "msi", "ps1", "vbs", "js", "jse", "wsf", "sh", "jar",
    "html", "htm", "svg", "xml", "xhtml", "php", "jsp", "asp", "aspx", "hta", "lnk",
];

/// 校验通过后的结果：服务端决定的 MIME。
#[derive(Debug, PartialEq, Eq)]
pub struct Validated {
    /// 服务端决定的 MIME（不使用客户端声明值）。
    pub mime: &'static str,
}

/// 校验上传文件；失败返回面向用户的中文原因（不含路径/内部细节）。
///
/// - `name`：客户端提供的原始文件名；
/// - `data`：完整文件内容（调用方已做大小上限检查）。
pub fn validate_upload(name: &str, data: &[u8]) -> Result<Validated, String> {
    let ext = extension(name).ok_or_else(|| "文件缺少扩展名，无法确认类型".to_string())?;

    // 双扩展名：`a.exe.txt` 在部分系统/邮件网关下会被按前一段处理
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let parts: Vec<&str> = base.split('.').collect();
    if parts.len() > 2 {
        for inner in &parts[1..parts.len() - 1] {
            if DANGEROUS_EXTS.contains(&inner.to_ascii_lowercase().as_str()) {
                return Err("文件名包含可执行类扩展名，已拒绝".into());
            }
        }
    }

    let allowed = ALLOWED
        .iter()
        .find(|t| t.ext == ext)
        .ok_or_else(|| format!("不支持的文件类型 .{ext}"))?;

    if data.is_empty() {
        return Err("文件内容为空".into());
    }
    let ok = match &allowed.magic {
        Magic::Prefix(prefixes) => prefixes.iter().any(|p| data.starts_with(p)),
        Magic::Text => !data.contains(&0),
    };
    if !ok {
        return Err(format!("文件内容与扩展名 .{ext} 不一致"));
    }
    Ok(Validated { mime: allowed.mime })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_content_and_overrides_client_mime() {
        assert_eq!(
            validate_upload("a.PDF", b"%PDF-1.7 ...").unwrap().mime,
            "application/pdf"
        );
        assert_eq!(
            validate_upload("t.txt", b"hello").unwrap().mime,
            "text/plain; charset=utf-8"
        );
        assert!(validate_upload("book.xlsx", b"PK\x03\x04rest").is_ok());
        assert!(validate_upload("p.jpeg", b"\xff\xd8\xff\xe0data").is_ok());
    }

    #[test]
    fn rejects_dangerous_or_unknown_extensions() {
        for name in [
            "a.exe", "a.html", "a.svg", "a.js", "a.sh", "a.php", "noext", ".bashrc",
        ] {
            assert!(validate_upload(name, b"MZ....").is_err(), "{name}");
        }
    }

    #[test]
    fn rejects_content_extension_mismatch() {
        // exe 改名 png / pdf
        assert!(validate_upload("a.png", b"MZ\x90\x00").is_err());
        assert!(validate_upload("a.pdf", b"<html></html>").is_err());
        // 文本类型不得含 NUL
        assert!(validate_upload("a.txt", b"abc\0def").is_err());
    }

    #[test]
    fn rejects_double_extension_tricks() {
        assert!(validate_upload("invoice.exe.pdf", b"%PDF-1.4").is_err());
        assert!(validate_upload("x.html.txt", b"hello").is_err());
        // 普通多点文件名不受影响
        assert!(validate_upload("v1.2.report.pdf", b"%PDF-1.4").is_ok());
    }

    #[test]
    fn rejects_empty_and_path_in_name_is_ignored() {
        assert!(validate_upload("a.txt", b"").is_err());
        assert_eq!(
            validate_upload("../../etc/a.txt", b"x").unwrap().mime,
            "text/plain; charset=utf-8"
        );
    }
}
