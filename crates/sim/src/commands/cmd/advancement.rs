//! `advancement`，照抄原版 26.3 `AdvancementCommands`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::err;
use crate::commands::exec::{Ctx, Tally};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn node() -> Node {
    let one = |name| lit(name).then(arg("advancement", Ty::Advancement).run(change));
    let action = |name| {
        lit(name).then(
            arg("targets", Ty::PLAYERS)
                .then(lit("only").then(arg("advancement", Ty::Advancement).run(change).then(arg("criterion", Ty::Criterion).run(criterion))))
                .then(one("from"))
                .then(one("until"))
                .then(one("through"))
                .then(lit("everything").run(change)),
        )
    };
    lit("advancement").then(action("grant")).then(action("revoke"))
}

/// 六组语言键：给、收各有一个、几个、一条条件；每组是 成功（一人、几人）、失败（一人、几人）。
macro_rules! keys {
    ($action:literal, $what:literal) => {
        [
            concat!("commands.advancement.", $action, ".", $what, ".to.one.success"),
            concat!("commands.advancement.", $action, ".", $what, ".to.many.success"),
            concat!("commands.advancement.", $action, ".", $what, ".to.one.failure"),
            concat!("commands.advancement.", $action, ".", $what, ".to.many.failure"),
        ]
    };
}

/// `args` 是反馈里玩家前面的那几个。
fn report(c: &mut Ctx, s: &Source, who: &[EntityId], tally: Tally, keys: [&'static str; 4], args: Vec<String>) -> Res<i32> {
    let with = |who: &str| args.iter().cloned().chain([who.to_string()]).collect::<Vec<_>>();
    if tally.none() {
        let (key, args) = match who {
            [one] => (keys[2], with(&c.name(*one))),
            many => (keys[3], with(&many.len().to_string())),
        };
        return Err(err(key, &args.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    tally.send(c, s, None, [keys[0], keys[1]], |who, _| with(who))
}

fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let book = c.cmds.lib.advancements.clone();
    let everything = a.has("everything");
    let list = if everything {
        book.all.values().cloned().collect()
    } else {
        let id = a.str("advancement")?;
        let one = book.all.get(id).ok_or_else(|| err("advancement.advancementNotFound", &[id]))?;
        let through = a.has("through");
        book.line(one, through || a.has("until"), through || a.has("from"))
    };
    let grant = a.has("grant");
    let tally = c.each(&who, |c| {
        let mut n = 0;
        for x in &list {
            n += if grant { c.grant_all(x, !everything) } else { c.revoke_all(x) } as i32;
        }
        Ok(n)
    })?;
    match (list.as_slice(), grant) {
        ([one], true) => {
            let name = c.title(one);
            report(c, s, &who, tally, keys!("grant", "one"), vec![name])
        }
        ([one], false) => {
            let name = c.title(one);
            report(c, s, &who, tally, keys!("revoke", "one"), vec![name])
        }
        (l, true) => report(c, s, &who, tally, keys!("grant", "many"), vec![l.len().to_string()]),
        (l, false) => report(c, s, &who, tally, keys!("revoke", "many"), vec![l.len().to_string()]),
    }
}

fn criterion(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("targets")?)?;
    let (id, name) = (a.str("advancement")?, a.str("criterion")?);
    let book = c.cmds.lib.advancements.clone();
    let one = book.all.get(id).ok_or_else(|| err("advancement.advancementNotFound", &[id]))?;
    let title = c.title(one);
    if !one.criteria.contains_key(name) {
        return Err(err("commands.advancement.criterionNotFound", &[&title, name]));
    }
    let grant = a.has("grant");
    let tally = c.each(&who, |c| Ok(if grant { c.award(one, name) } else { c.revoke(one, name) } as i32))?;
    let keys = if grant { keys!("grant", "criterion") } else { keys!("revoke", "criterion") };
    report(c, s, &who, tally, keys, vec![name.to_string(), title])
}
