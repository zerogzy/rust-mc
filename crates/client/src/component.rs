//! 把收到的 `Component` 变成要画的字和颜色（openspec 变更 net-commands，design.md D3、D7）。

use game::command::{Tr, WHITE};
use protocol::Component;
use sim::text::{Style, Text};
use std::fmt::Write;

/// 变成字，不管样式；`tr` 给语言键和参数，返回翻译好的字，没有这个键时返回键。
pub fn text(c: &Component, tr: Tr) -> String {
    server::chat::text(c).named(tr).render(tr)
}

/// 要画的一行：字，和最外面那层的颜色（0xAARRGGBB）。里面和它不一样的样式写成 § 码，由 `Font::draw_fmt` 画。
pub fn line(c: &Component, tr: Tr) -> (String, u32) {
    shown(server::chat::text(c), tr)
}

/// 同 [`line`]。
pub fn shown(t: Text, tr: Tr) -> (String, u32) {
    let color = t.outer_color();
    let plain = Style { color, ..Style::default() };
    let mut out = String::new();
    // 前面的码还管着后面
    let mut coded = false;
    let mut last = plain;
    for (s, style) in t.named(tr).runs(tr) {
        if style != last || coded {
            codes(&mut out, style, color);
            last = style;
        }
        coded = s.contains('§');
        out.push_str(&s);
    }
    (out, color.map_or(WHITE, |c| 0xFF00_0000 | c))
}

/// 从头写一种样式；颜色和 `base` 一样的不写。
fn codes(out: &mut String, s: Style, base: Option<u32>) {
    // 没写颜色的是白的
    let or_white = |c: Option<u32>| c.unwrap_or(WHITE & 0xFF_FFFF);
    if or_white(s.color) == or_white(base) {
        out.push_str("§r");
    } else {
        let _ = write!(out, "§#{:06X}", or_white(s.color) & 0xFF_FFFF);
    }
    for (on, code) in [(s.bold, 'l'), (s.italic, 'o'), (s.underlined, 'n'), (s.strikethrough, 'm'), (s.obfuscated, 'k')] {
        if on == Some(true) {
            out.extend(['§', code]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str, args: &[String]) -> String {
        match key {
            "give" => format!("给了 {}", args.join(" ")),
            "item.minecraft.stick" => "木棍".into(),
            "block.minecraft.stone" => "石头".into(),
            _ => key.into(),
        }
    }

    #[test]
    fn nested_text_and_item_names() {
        let c = |k: &'static str| Component::translatable(k);
        assert_eq!(text(&c("item.minecraft.stick"), &tr), "木棍");
        assert_eq!(text(&c("item.minecraft.stone"), &tr), "石头");
        assert_eq!(text(&c("item.minecraft.nope"), &tr), "nope");
        assert_eq!(text(&c("item.some_mod.nope"), &tr), "some_mod.nope");
        let given = Component::translatable_with("give", [c("item.minecraft.stone").with_color(1), "x".into()]);
        assert_eq!(text(&given, &tr), "给了 石头 x");
        assert_eq!(line(&given, &tr), ("给了 §#000001石头§r x".to_string(), WHITE));
        // 有自己颜色的那一段写成 § 码，完了换回来
        assert_eq!(line(&given.append("!").with_color(0xFF5555), &tr), ("给了 §#000001石头§r x!".to_string(), 0xFFFF_5555));
    }

    #[test]
    fn styles_become_codes() {
        let lit = |s: &str| Component::literal(s);
        let bold = protocol::Style { bold: Some(true), obfuscated: Some(true), ..Default::default() };
        let c = lit("a").append(lit("b").with_style(bold)).append(lit("c").with_color(0xABCDEF)).append("d");
        assert_eq!(line(&c, &tr).0, "a§r§l§kb§#ABCDEFc§rd");
        // 字里自己写的 § 码只管到那一段完
        assert_eq!(line(&lit("§c红").append("白"), &tr).0, "§c红§r白");
        assert_eq!(line(&lit("x"), &tr).0, "x");
    }
}
