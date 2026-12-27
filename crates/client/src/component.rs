//! 把收到的 `Component` 变成要画的字和颜色（openspec 变更 net-commands，design.md D3、D7）。

use game::command::{Tr, WHITE};
use protocol::Component;

/// 变成字；`tr` 给语言键和参数，返回翻译好的字，没有这个键时返回键。
pub fn text(c: &Component, tr: Tr) -> String {
    match c {
        Component::Literal(s) => s.clone(),
        Component::Translatable { key, args } => {
            let args: Vec<String> = args.iter().map(|a| text(a, tr)).collect();
            let s = tr(key, &args);
            if s != **key {
                return s;
            }
            if let Some(name) = key.strip_prefix("item.") {
                block_name(name, tr)
            } else if let Some(name) = key.strip_prefix("entity.") {
                mob_name(name, tr).unwrap_or(s)
            } else {
                s
            }
        }
        Component::Compound(parts) => parts.iter().map(|p| text(p, tr)).collect(),
        Component::Styled { text: t, .. } => text(t, tr),
    }
}

/// 服务端不知道一种物品是不是方块，都发 `item.<命名空间>.<路径>`：没有这一条时是方块；也没有就写它的名字。
fn block_name(name: &str, tr: Tr) -> String {
    let key = format!("block.{name}");
    let s = tr(&key, &[]);
    if s != key { s } else { name.strip_prefix("minecraft.").unwrap_or(name).to_string() }
}

/// 有的生物没有自己的名字，用刷怪蛋的（同 `Gui::mob_name`）。
fn mob_name(name: &str, tr: Tr) -> Option<String> {
    let key = format!("item.{name}_spawn_egg");
    let egg = tr(&key, &[]);
    (egg != key).then(|| egg.trim_end_matches("刷怪蛋").trim_end_matches(" Spawn Egg").into())
}

/// 聊天栏的一行：字，和最外面那层的颜色（0xAARRGGBB）。
pub fn line(c: &Component, tr: Tr) -> (String, u32) {
    (text(c, tr), c.color().map_or(WHITE, |c| 0xFF00_0000 | c))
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
        assert_eq!(line(&given, &tr), ("给了 石头 x".to_string(), WHITE));
        assert_eq!(line(&given.append("!").with_color(0xFF5555), &tr), ("给了 石头 x!".to_string(), 0xFFFF_5555));
    }
}
