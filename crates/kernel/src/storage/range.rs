//! Range 头解析（纯函数）。

/// Range 解析结果。
#[derive(Debug, PartialEq, Eq)]
pub(super) enum RangeOutcome {
    /// 可满足的闭区间 `[start, end]`。
    Satisfiable(u64, u64),
    /// 起点越界。
    Unsatisfiable,
}

/// 解析单区间 `bytes=` 头；多区间/格式异常返回 `None`（按整文件 200 处理）。
pub(super) fn parse_single_range(value: &str, len: u64) -> Option<RangeOutcome> {
    let spec = value.strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    if len == 0 {
        return Some(RangeOutcome::Unsatisfiable);
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 {
            return Some(RangeOutcome::Unsatisfiable);
        }
        (len.saturating_sub(n), len - 1)
    } else {
        let s: u64 = a.parse().ok()?;
        let e = if b.is_empty() {
            len - 1
        } else {
            b.parse::<u64>().ok()?.min(len - 1)
        };
        (s, e)
    };
    if start >= len || start > end {
        return Some(RangeOutcome::Unsatisfiable);
    }
    Some(RangeOutcome::Satisfiable(start, end))
}
