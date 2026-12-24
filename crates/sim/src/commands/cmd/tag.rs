//! `tag`，照抄原版 26.3 `TagCommand`。

use super::Res;
use crate::commands::args::Ty;
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use std::collections::BTreeSet;

pub fn node() -> Node {
    let name = |k: &'static str| lit(k).then(arg("name", Ty::Word).run(change));
    lit("tag").then(arg("targets", Ty::ENTITIES).then(name("add")).then(name("remove")).then(lit("list").run(list)))
}

fn change(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (tag, add) = (a.str("name")?, a.has("add"));
    let mut tally = Tally::default();
    for e in c.entities(s, a.target("targets")?)? {
        let done = if add { c.cmds.add_tag(e, tag) } else { c.cmds.remove_tag(e, tag) };
        tally.add(Who::Entity(e), done as i32);
    }
    let (zero, keys) = if add {
        ("commands.tag.add.failed", ["commands.tag.add.success.single", "commands.tag.add.success.multiple"])
    } else {
        ("commands.tag.remove.failed", ["commands.tag.remove.success.single", "commands.tag.remove.success.multiple"])
    };
    tally.send(c, s, Some(zero), keys, |who, _| vec![tag.to_string(), who.to_string()])
}

fn list(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let mut all = BTreeSet::new();
    let mut tally = Tally::default();
    for e in c.entities(s, a.target("targets")?)? {
        let own = c.cmds.tags(e);
        tally.add(Who::Entity(e), own.map_or(0, |t| t.len() as i32));
        all.extend(own.into_iter().flatten().cloned());
    }
    let n = all.len();
    if n == 0 {
        tally.send(c, s, None, ["commands.tag.list.single.empty", "commands.tag.list.multiple.empty"], |who, _| vec![who.to_string()])?;
    } else {
        let names = all.into_iter().collect::<Vec<_>>().join(", ");
        tally.send(c, s, None, ["commands.tag.list.single.success", "commands.tag.list.multiple.success"], |who, _| {
            vec![who.to_string(), n.to_string(), names.clone()]
        })?;
    }
    Ok(n as i32)
}
