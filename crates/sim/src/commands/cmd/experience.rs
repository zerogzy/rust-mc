//! `experience`、`xp`，照抄原版 26.3 `ExperienceCommand`。经验的算法在 `sim::experience`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Tally};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};

pub fn nodes() -> [Node; 2] {
    let one = |name| {
        let change = |verb, min, run: fn(&mut Ctx, &Source, &Args) -> Res<i32>| {
            let amount = arg("amount", Ty::Int(min, i32::MAX)).run(run).then(lit("points").run(run)).then(lit("levels").run(run));
            lit(verb).then(arg("target", Ty::PLAYERS).then(amount))
        };
        let query = lit("query").then(arg("target", Ty::PLAYER).then(lit("points").run(query)).then(lit("levels").run(query)));
        lit(name).then(change("add", i32::MIN, add)).then(change("set", 0, set)).then(query)
    };
    [one("experience"), one("xp")]
}

/// 反馈，返回改了几个玩家。keys = 一个人、几个人的语言键。
fn done(c: &mut Ctx, s: &Source, a: &Args, tally: Tally, zero: Option<&'static str>, keys: [&'static str; 2]) -> Res<i32> {
    let amount = a.int("amount")?.to_string();
    tally.send(c, s, zero, keys, |who, _| vec![amount.clone(), who.to_string()])
}

fn add(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("target")?)?;
    let (n, levels) = (a.int("amount")?, a.has("levels"));
    let tally = c.each(&who, |c| {
        let p = c.host.player_mut();
        if levels {
            p.give_xp_levels(n);
        } else {
            p.give_xp(n);
        }
        Ok(1)
    })?;
    let keys = if levels {
        ["commands.experience.add.levels.success.single", "commands.experience.add.levels.success.multiple"]
    } else {
        ["commands.experience.add.points.success.single", "commands.experience.add.points.success.multiple"]
    };
    done(c, s, a, tally, None, keys)
}

fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.players(s, a.target("target")?)?;
    let (n, levels) = (a.int("amount")?, a.has("levels"));
    let tally = c.each(&who, |c| {
        let p = c.host.player_mut();
        if levels {
            p.xp.level = n;
            return Ok(1);
        }
        Ok(p.set_xp(n) as i32)
    })?;
    let keys = if levels {
        ["commands.experience.set.levels.success.single", "commands.experience.set.levels.success.multiple"]
    } else {
        ["commands.experience.set.points.success.single", "commands.experience.set.points.success.multiple"]
    };
    done(c, s, a, tally, Some("commands.experience.set.points.invalid"), keys)
}

fn query(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let who = c.player(s, a.target("target")?)?;
    let levels = a.has("levels");
    let n = c.on(who, |c| {
        let x = &c.host.player().xp;
        if levels { x.level } else { x.points() }
    });
    let who = c.name(who);
    c.success(s, if a.has("levels") { "commands.experience.query.levels" } else { "commands.experience.query.points" }, &[&who, &n.to_string()]);
    Ok(n)
}
