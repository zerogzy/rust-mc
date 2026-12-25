//! 世界种子：64 位有符号数，照 26.3 `WorldOptions.parseSeed`（openspec 变更 vanilla-parity-2，design.md D5）。

/// 基本平面里 `Character.digit` 认的十进制数字，每组十个连着，这里是零点。从 Java 25 导出，见 `tools/种子导出/`。
const ZEROS: [u16; 37] = [
    0x0030, 0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0a66, 0x0ae6, 0x0b66, 0x0be6, 0x0c66, 0x0ce6, 0x0d66, 0x0de6, 0x0e50, 0x0ed0, 0x0f20, 0x1040, 0x1090,
    0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
];

/// 种子框里的字变成种子；空的是 None，由调用方用 [`random`]。
pub fn parse(s: &str) -> Option<i64> {
    // String.trim：两头不大于 U+0020 的都去掉（全角空格不去）
    let s = s.trim_matches(|c: char| c <= ' ');
    if s.is_empty() {
        return None;
    }
    let units: Vec<u16> = s.encode_utf16().collect();
    Some(parse_long(&units).unwrap_or_else(|| hash_code(&units) as i64))
}

/// 随机的种子（`WorldOptions.randomSeed`）。
pub fn random() -> i64 {
    use std::hash::{BuildHasher, Hasher};
    // 每个 RandomState 的键都不同，头一个来自系统的随机数
    std::collections::hash_map::RandomState::new().build_hasher().finish() as i64
}

/// `Long.parseLong`：可以带一个正负号，逐个 UTF-16 单元认数字。
fn parse_long(s: &[u16]) -> Option<i64> {
    let (minus, digits) = match s {
        [0x2d, rest @ ..] => (true, rest),
        [0x2b, rest @ ..] => (false, rest),
        _ => (false, s),
    };
    if digits.is_empty() {
        return None;
    }
    // 往负的方向加，最小的数才放得下
    let v = digits.iter().try_fold(0i64, |v, &c| v.checked_mul(10)?.checked_sub(digit(c)?))?;
    if minus { Some(v) } else { v.checked_neg() }
}

fn digit(c: u16) -> Option<i64> {
    ZEROS.iter().find_map(|&z| c.checked_sub(z).filter(|d| *d < 10)).map(i64::from)
}

/// `String.hashCode`。
fn hash_code(s: &[u16]) -> i32 {
    s.iter().fold(0i32, |h, &c| h.wrapping_mul(31).wrapping_add(c as i32))
}

#[cfg(test)]
mod tests {
    #[test]
    fn digit_zeros_are_the_exported_ones() {
        let file = include_str!("../tests/data/seed/digits.txt");
        let want: Vec<u16> = file.lines().map(|l| u16::from_str_radix(l, 16).unwrap()).collect();
        assert_eq!(super::ZEROS.to_vec(), want);
    }
}
