//! `recipe`，照抄原版 26.3 `RecipeCommand`、`ServerRecipeBook`。学会了哪些记在 `Commands::recipes`（design.md D11）。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use std::sync::Arc;

pub fn node() -> Node {
    let list = |name| lit(name).then(arg("targets", Ty::PLAYERS).then(arg("recipe", Ty::Recipe).run(change)).then(lit("*").run(change)));
    lit("recipe").then(list("give")).then(list("take"))
}

fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    c.players(s, a.target("targets")?)?;
    let book = c.cmds.lib.book.clone();
    let all = book.loot.recipes();
    let list: Vec<(&str, i32)> = match a.opt_str("recipe") {
        Some(id) => vec![all.get_key_value(id).map(|(k, n)| (k.as_str(), *n)).ok_or_else(|| err("recipe.notFound", &[id]))?],
        None => all.iter().map(|(k, n)| (k.as_str(), *n)).collect(),
    };
    let give = a.has("give");
    // 返回的是配方书里多了、少了几条显示，不是几个配方
    let mut n = 0;
    for (id, shows) in list {
        if c.cmds.recipes.contains(id) == give {
            continue;
        }
        let known = Arc::make_mut(&mut c.cmds.recipes);
        if give { known.insert(id.to_string()) } else { known.remove(id) };
        n += shows;
    }
    let mut tally = Tally::default();
    tally.add(Who::Entity(EntityId::Player), n);
    let (zero, keys) = if give {
        ("commands.recipe.give.failed", ["commands.recipe.give.success.single", "commands.recipe.give.success.multiple"])
    } else {
        ("commands.recipe.take.failed", ["commands.recipe.take.success.single", "commands.recipe.take.success.multiple"])
    };
    tally.send(c, s, Some(zero), keys, |who, total| vec![total.to_string(), who.to_string()])
}
