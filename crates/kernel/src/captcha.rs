//! 登录图文验证码渲染（纯函数，无 IO）。
//!
//! 边界：答案的生成、存储与一次性校验在 `auth_captcha`；本模块只负责生成随机码与 SVG。
//! 关键约束：不引入图像/字体第三方依赖，内置 5×7 点阵字模拼出字形，
//! 叠加随机颜色、位移、旋转与干扰线降低机器识别率。

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// 验证码字符集（去掉易混淆的 0 / 1 / I / O）。
const CHARSET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
/// 验证码位数。
const CODE_LEN: usize = 4;
/// SVG 宽高（像素，与 viewBox 一致）。
const WIDTH: u32 = 120;
const HEIGHT: u32 = 40;
/// 每个点阵像素放大的边长。
const PIXEL: u32 = 3;
/// 字形与干扰元素的候选颜色。
const INK: [&str; 6] = [
    "#334155", "#1d4ed8", "#0f766e", "#9a3412", "#6d28d9", "#be123c",
];

/// 生成随机验证码文本（大写字母数字）。
pub(crate) fn generate_code() -> String {
    (0..CODE_LEN)
        .map(|_| char::from(CHARSET[random_below(CHARSET.len() as u32) as usize]))
        .collect()
}

/// 渲染 SVG 并编码为 data URI，可直接用于 `<img src>`。
pub(crate) fn render_svg_data_uri(code: &str) -> String {
    let svg = render_svg(code);
    format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg))
}

/// 拼装带背景、干扰线与旋转字形的 SVG 文本。
fn render_svg(code: &str) -> String {
    let mut parts = vec![format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" role="img"><rect width="{WIDTH}" height="{HEIGHT}" rx="6" fill="#f2f5fc"/>"##
    )];
    // 干扰曲线画在字形下层，避免完全遮盖笔画。
    for _ in 0..3 {
        parts.push(format!(
            r#"<path d="M{} {} Q{} {} {} {}" fill="none" stroke="{}" stroke-width="1" opacity="0.55"/>"#,
            random_below(WIDTH - 8),
            random_below(HEIGHT - 4),
            random_below(WIDTH),
            random_below(HEIGHT),
            random_below(WIDTH - 8),
            random_below(HEIGHT - 4),
            ink(),
        ));
    }
    let step = (WIDTH - 24) / CODE_LEN as u32;
    for (index, ch) in code.chars().enumerate() {
        let tx = 12 + index as u32 * step + random_below(5);
        let ty = 8 + random_below(5);
        let angle = random_below(31) as i32 - 15;
        parts.push(format!(
            r#"<g transform="translate({tx} {ty}) rotate({angle} 7 10)"><path d="{}" fill="{}"/></g>"#,
            pixel_path(ch),
            ink(),
        ));
    }
    // 稀疏噪点进一步干扰自动分割，不改变字形轮廓。
    for _ in 0..14 {
        parts.push(format!(
            r#"<circle cx="{}" cy="{}" r="1" fill="{}" opacity="0.45"/>"#,
            random_below(WIDTH),
            random_below(HEIGHT),
            ink(),
        ));
    }
    parts.push("</svg>".to_string());
    parts.concat()
}

/// 把字符点阵展开为 SVG path（每个亮点是一个 3×3 小方块）。
fn pixel_path(ch: char) -> String {
    let rows = glyph(ch);
    let mut d = String::new();
    for (row, bits) in rows.iter().enumerate() {
        for col in 0..5u32 {
            if bits & (1u8 << (4 - col)) != 0 {
                let x = col * PIXEL;
                let y = row as u32 * PIXEL;
                d.push_str(&format!("M{x} {y}h{PIXEL}v{PIXEL}h-{PIXEL}z"));
            }
        }
    }
    d
}

/// 取一个小于 `max` 的随机数（拒绝采样，去掉取模偏差）。
fn random_below(max: u32) -> u32 {
    if max <= 1 {
        return 0;
    }
    let limit = 256 / max * max;
    loop {
        let value = u32::from(crate::crypto::random_bytes(1)[0]);
        if value < limit {
            return value % max;
        }
    }
}

/// 随机取一种前景色。
fn ink() -> &'static str {
    INK[random_below(INK.len() as u32) as usize]
}

/// 5×7 点阵字模，每行低 5 位表示从左到右的像素。
fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 随机码必须全部落在可渲染的字符集里，长度固定。
    #[test]
    fn generated_code_uses_supported_charset() {
        for _ in 0..50 {
            let code = generate_code();
            assert_eq!(code.len(), CODE_LEN);
            for ch in code.chars() {
                assert!(CHARSET.contains(&(ch as u8)), "unexpected char {ch}");
                assert!(pixel_path(ch).starts_with('M'), "glyph missing for {ch}");
            }
        }
    }

    /// SVG 必须带 data URI 前缀且包含每个字符的笔画。
    #[test]
    fn render_produces_inline_svg_data_uri() {
        let uri = render_svg_data_uri("A7K9");
        let encoded = uri
            .strip_prefix("data:image/svg+xml;base64,")
            .expect("prefix");
        let svg = String::from_utf8(STANDARD.decode(encoded).expect("base64")).expect("utf8");
        assert!(svg.starts_with("<svg "));
        assert!(svg.ends_with("</svg>"));
        for ch in "A7K9".chars() {
            assert!(svg.contains(&pixel_path(ch)), "glyph {ch} not drawn");
        }
    }
}
