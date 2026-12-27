//! `recipe`，照抄原版 26.3 `RecipeCommand`、`ServerRecipeBook`。学会了哪些记在 `Commands::recipes`（design.md D11）。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::err;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use std::sync::Arc;

pub fn node() -> Node {
    let list = |name| lit(name).then(arg("targets", Ty::PLAYERS).then(arg("recipe", Ty::Recipe).run(change)).then(lit("*").run(change)));
    lit("recipe").then(list("give")).then(list("take"))
}

fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let book = c.cmds.lib.book.clone();
    let all = book.loot.recipes();
    let list: Vec<String> = match a.opt_str("recipe") {
        Some(id) if all.contains_key(id) => vec![id.to_string()],
        Some(id) => return Err(err("recipe.notFound", &[id])),
        None => all.keys().cloned().collect(),
    };
    let give = a.has("give");
    let tally = c.each(&who, |c| {
        let changed: Vec<String> = if give {
            c.learn(&list)
        } else {
            let known = Arc::make_mut(&mut c.cmds.recipes);
            list.iter().filter(|id| known.remove(*id)).cloned().collect()
        };
        // 返回的是配方书里多了、少了几条显示，不是几个配方
        Ok(changed.iter().map(|id| all[id]).sum())
    })?;
    let (zero, keys) = if give {
        ("commands.recipe.give.failed", ["commands.recipe.give.success.single", "commands.recipe.give.success.multiple"])
    } else {
        ("commands.recipe.take.failed", ["commands.recipe.take.success.single", "commands.recipe.take.success.multiple"])
    };
    tally.send(c, s, Some(zero), keys, |who, total| vec![total.to_string(), who.to_string()])
}
