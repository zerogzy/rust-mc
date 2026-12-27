//! `enchant`，照抄原版 26.3 `EnchantCommand`。引擎没有附魔（《内容取舍》），能用的只有模组 jar 和数据包 `enchantment/` 里登记的。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::{component, err, err_with};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::slots::{MAIN_HAND, Place, entity_item};
use crate::commands::source::Source;
use crate::commands::stack_name;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::hooks::command::{ChatFormatting, Text};

pub fn node() -> Node {
    lit("enchant").then(arg("targets", Ty::ENTITIES).then(arg("enchantment", Ty::Enchantment).run(enchant).then(arg("level", Ty::Int(0, i32::MAX)).run(enchant))))
}

fn enchant(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let targets = c.entities(s, a.target("targets")?)?;
    let id = a.str("enchantment")?.to_string();
    let level = a.opt_int("level").unwrap_or(1);
    let book = c.cmds.lib.book.clone();
    let Some(e) = book.loot.enchantment(&id, &book) else { return Err(err("argument.resource.not_found", &[&id, "minecraft:enchantment"])) };
    if level > e.max_level {
        return Err(err("commands.enchant.failed.level", &[&level.to_string(), &e.max_level.to_string()]));
    }
    let single = targets.len() == 1;
    let mut tally = Tally::default();
    for who in targets {
        let living = matches!(who, EntityId::Player(_) | EntityId::Mob(_));
        let held = if living { entity_item(c, who, MAIN_HAND).flatten() } else { None };
        let done = held.and_then(|i| book.loot.enchant(&book, &i, &id, level));
        match (held, done) {
            (_, Some(new)) => {
                Place::Entity(who).slot(MAIN_HAND).set(c, Some(new));
                tally.add(Who::Entity(who), 1);
            }
            _ if !single => {}
            (Some(i), None) => return Err(err_with("commands.enchant.failed.incompatible", vec![stack_name(c.host, &i)])),
            _ if living => return Err(err_with("commands.enchant.failed.itemless", vec![c.name(who)])),
            _ => return Err(err_with("commands.enchant.failed.entity", vec![c.name(who)])),
        }
    }
    // `Enchantment.getFullname`：诅咒是红的，别的是灰的
    let mut full = component::resolve(c, s, &e.description)?;
    if level != 1 || e.max_level != 1 {
        full = Text::joined(vec![full, " ".into(), Text::key(format!("enchantment.level.{level}"))]);
    }
    let curse = book.loot.tag("enchantment", "minecraft:curse").is_some_and(|t| t.contains(&id));
    full = full.color(if curse { ChatFormatting::Red } else { ChatFormatting::Gray });
    tally.send(c, s, Some("commands.enchant.failed"), ["commands.enchant.success.single", "commands.enchant.success.multiple"], |who, _| texts![&full, who])
}
