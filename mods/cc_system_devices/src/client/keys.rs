//! 键码和字符换成电脑认得的。

/// 26.3 的键码（USB HID 用法码）→ GLFW 的键码：`KeyEventServerMessage` 送的是它，Lua 的 `keys` 表按它。
pub fn glfw(hid: i32) -> Option<i32> {
    /// 从 40（回车）起。
    const MORE: [i32; 17] = [257, 256, 259, 258, 32, 45, 61, 91, 93, 92, 92, 59, 39, 96, 44, 46, 47];
    /// 从 70（截屏）起。
    const NAV: [i32; 14] = [283, 281, 284, 260, 268, 266, 261, 269, 267, 262, 263, 264, 265, 282];
    /// 从 224（左 Ctrl）起。
    const MODS: [i32; 8] = [341, 340, 342, 343, 345, 344, 346, 347];
    Some(match hid {
        4..=29 => hid - 4 + 65,
        30..=38 => hid - 30 + 49,
        39 => 48,
        40..=56 => MORE[(hid - 40) as usize],
        57 => 280,
        58..=69 => hid - 58 + 290,
        70..=83 => NAV[(hid - 70) as usize],
        84..=88 => hid - 84 + 331,
        89..=97 => hid - 89 + 321,
        98 => 320,
        99 => 330,
        101 => 348,
        103 => 336,
        104..=115 => hid - 104 + 302,
        224..=231 => MODS[(hid - 224) as usize],
        _ => return None,
    })
}

/// StringUtil.unicodeToTerminal（-1 = 换不了）。
pub fn to_terminal(c: u32) -> i32 {
    let c = c as i32;
    if c == 0 || c == 9 || c == 10 || c == 13 || (32..=126).contains(&c) || (160..=255).contains(&c) {
        return c;
    }
    if (0x1FB00..=0x1FB13).contains(&c) {
        return c + (129 - 0x1fb00);
    }
    if (0x1FB14..=0x1FB1D).contains(&c) {
        return c + (150 - 0x1fb14);
    }
    match c {
        0x263A => 1,
        0x263B => 2,
        0x2665 => 3,
        0x2666 => 4,
        0x2663 => 5,
        0x2660 => 6,
        0x2022 => 7,
        0x25D8 => 8,
        0x2642 => 11,
        0x2640 => 12,
        0x266A => 14,
        0x266B => 15,
        0x25BA => 16,
        0x25C4 => 17,
        0x2195 => 18,
        0x203C => 19,
        0x25AC => 22,
        0x21A8 => 23,
        0x2191 => 24,
        0x2193 => 25,
        0x2192 => 26,
        0x2190 => 27,
        0x221F => 28,
        0x2194 => 29,
        0x25B2 => 30,
        0x25BC => 31,
        0x1FB99 => 127,
        0x258C => 149,
        _ => -1,
    }
}

pub fn typable(c: i32) -> bool {
    (1..=255).contains(&c) && c != 13 && c != 10
}

/// StringUtil.getClipboardString：最多 512 个，换不了的丢掉，碰到打不出的停。
pub fn clipboard(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for ch in s.chars().take(512) {
        let c = to_terminal(ch as u32);
        if c < 0 {
            continue;
        }
        if !typable(c) {
            break;
        }
        out.push(c as u8);
    }
    out
}


#[cfg(test)]
mod tests {
    use super::glfw;

    // cc-system-devices / 终端 / 键码：HID 换成 GLFW
    #[test]
    fn 键码() {
        // A Z 1 0 回车 Esc 退格 Tab 空格 / F1 F12 Delete 上 小键盘除 加 回车 1 0 左 Ctrl 左 Shift 右 Alt
        let hid = [4, 29, 30, 39, 40, 41, 42, 43, 44, 56, 58, 69, 76, 82, 84, 87, 88, 89, 98, 224, 225, 230];
        let want = [65, 90, 49, 48, 257, 256, 259, 258, 32, 47, 290, 301, 261, 265, 331, 334, 335, 321, 320, 341, 340, 346];
        assert_eq!(hid.map(|k| glfw(k).unwrap()), want);
        assert_eq!(glfw(-1), None);
    }
}
