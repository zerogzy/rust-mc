//! `item`，照抄原版 26.3 `server/commands/item/*`；`execute if items`、`execute if slots` 也用这里选格子。

use super::{Res, loaded_pos};
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::loot::{Kind, Params, SlotsArg};
use crate::commands::slots::{Place, SlotRef};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{err, stack_name};
use crate::item::{Slot, Stack};
use glam::IVec3;

const TARGET_KEYS: [&str; 3] = ["commands.item.target.not_a_container", "commands.item.target.no_such_slot", "commands.item.target.no_such_slot.unnamed"];
const SOURCE_KEYS: [&str; 3] = ["commands.item.source.not_a_container", "commands.item.source.no_such_slot", "commands.item.source.no_such_slot.unnamed"];

/// `entity <名字>`、`block <名字>` 两种（`ItemCommands.ALL_PROVIDERS`），后面接 `next`。
pub(super) fn providers(name: &'static str, next: &dyn Fn() -> Vec<Node>) -> Vec<Node> {
    vec![lit("entity").then(arg(name, Ty::ENTITIES).then_all(next())), lit("block").then(arg(name, Ty::BlockPos).then_all(next()))]
}

pub fn node() -> Node {
    let from = || {
        let last = || vec![arg("sourceSlots", Ty::SlotSource).run(set).then(arg("modifier", Ty::Loot(Kind::Modifier)).run(set))];
        lit("from").then_all(providers("source", &last))
    };
    let with = || lit("with").then(arg("item", Ty::Item).run(set).then(arg("count", Ty::Int(1, 99)).run(set)));
    let put = |name| lit(name).then_all(providers("target", &|| vec![arg("slots", Ty::SlotSource).then(from()).then(with())]));
    lit("item")
        .then(put("replace"))
        .then(put("fill"))
        .then(put("override"))
        .then(lit("modify").then_all(providers("target", &|| vec![arg("slots", Ty::SlotSource).then(arg("modifier", Ty::Loot(Kind::Modifier)).run(modify))])))
}

/// 选到的谁，每个的格子。方块不是容器时报 `keys[0]`。
fn select(c: &mut Ctx, s: &Source, a: &Args, name: &'static str, slots: &SlotsArg, keys: &[&'static str; 3]) -> Res<Vec<(Place, Vec<SlotRef>)>> {
    let places = match a.opt_target(name) {
        Some(t) => c.entities(s, t)?.into_iter().map(Place::Entity).collect(),
        None => {
            let p = loaded_pos(c, s, a.coords(name)?)?;
            vec![container(c, p, keys[0])?]
        }
    };
    let mut out = Vec::new();
    for p in places {
        if let Place::Block(p) = p {
            super::loot::unpack(c, p, s.entity);
        }
        let params = Params { origin: s.pos, this: s.entity, container: Some(p), ..Params::default() };
        out.push((p, c.env(params, 0, None, |e| (slots.from)(e))));
    }
    Ok(out)
}

/// `BlockItemAccessor.getContainer`
pub(super) fn container(c: &Ctx, p: IVec3, key: &'static str) -> Res<Place> {
    let place = Place::Block(p);
    if place.size(c).is_none() {
        let [x, y, z] = p.to_array().map(|v| v.to_string());
        return Err(err(key, &[&x, &y, &z]));
    }
    Ok(place)
}

fn no_slot(slots: &SlotsArg, keys: &[&'static str; 3]) -> crate::hooks::command::CommandError {
    slots.name.as_ref().map_or_else(|| err(keys[2], &[]), |n| err(keys[1], &[n]))
}

/// 一次要写的几格。写的时候从后往前，收纳袋里少一样时前面的编号不会挪。
fn write(c: &mut Ctx, list: Vec<(SlotRef, Slot)>) -> i32 {
    list.into_iter().rev().filter(|(at, s)| at.set(c, *s)).count() as i32
}

/// `replace`、`fill`、`override`
fn set(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let slots = a.slots("slots")?.clone();
    let mut known: Option<Stack> = None;
    let items: Vec<Slot> = match a.opt_item("item") {
        Some(i) => {
            let one = i.create(a.opt_int("count").unwrap_or(1))?;
            known = Some(one);
            vec![Some(one)]
        }
        None => {
            let from = a.slots("sourceSlots")?.clone();
            let mut all = Vec::new();
            for (_, l) in select(c, s, a, "source", &from, &SOURCE_KEYS)? {
                all.extend(l.iter().map(|x| x.get(c)));
            }
            if all.is_empty() {
                return Err(no_slot(&from, &SOURCE_KEYS));
            }
            match a.opt_loot("modifier") {
                Some(m) => {
                    let f = m.func()?;
                    let p = Params { origin: s.pos, this: s.entity, ..Params::default() };
                    all.into_iter().map(|x| x.and_then(|x| c.modify(&f, &x, p.clone()))).collect()
                }
                None => all,
            }
        }
    };
    let (fill, over) = (a.has("fill"), a.has("override"));
    let mut selected = 0;
    let mut tally = Tally::default();
    for (who, l) in select(c, s, a, "target", &slots, &TARGET_KEYS)? {
        // replace 用完就停，fill 从头再来，override 余下的清空
        let n = if fill || over { l.len() } else { l.len().min(items.len()) };
        selected += n;
        let put = l.into_iter().take(n).enumerate().map(|(i, at)| (at, if fill { items[i % items.len()] } else { items.get(i).copied().flatten() })).collect();
        let done = write(c, put);
        tally.add(shown(c, who), done);
    }
    if selected == 0 {
        return Err(no_slot(&slots, &TARGET_KEYS));
    }
    report(c, s, a, tally, "replace", known.as_ref())
}

fn modify(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let slots = a.slots("slots")?.clone();
    let f = a.loot("modifier")?.func()?;
    let mut selected = 0;
    let mut tally = Tally::default();
    for (who, l) in select(c, s, a, "target", &slots, &TARGET_KEYS)? {
        let p = Params { origin: s.pos, this: s.entity, ..Params::default() };
        let mut put = Vec::new();
        // 空的格子不算选到
        for at in l {
            if let Some(x) = at.get(c) {
                let new = c.modify(&f, &x, p.clone());
                put.push((at, new));
            }
        }
        selected += put.len();
        let done = write(c, put);
        tally.add(shown(c, who), done);
    }
    if selected == 0 {
        return Err(no_slot(&slots, &TARGET_KEYS));
    }
    report(c, s, a, tally, "modify", None)
}

/// 掉落物清空以后就没了，名字先取好。
fn shown(c: &Ctx, p: Place) -> Who {
    match p {
        Place::Entity(e @ EntityId::Item(_)) => Who::Shown(c.name(e)),
        Place::Entity(e) => Who::Entity(e),
        Place::Block(_) => Who::Shown(String::new()),
    }
}

/// `getReplaceSuccess`、`getModifySuccess`
fn report(c: &mut Ctx, s: &Source, a: &Args, tally: Tally, what: &str, known: Option<&Stack>) -> Res<i32> {
    let item = known.map(|k| format!("[{}]", stack_name(c.host, k)));
    if tally.none() {
        return Err(match &item {
            Some(i) => err("commands.item.target.failed.known_item", &[i]),
            None => err("commands.item.target.failed", &[]),
        });
    }
    if a.opt_target("target").is_none() {
        let p = a.coords("target")?.block(s, c.host).to_array().map(|v| v.to_string());
        let key = match (what, &item) {
            ("modify", _) => "commands.item.block.modify.success",
            (_, None) => "commands.item.block.replace.success",
            _ => "commands.item.block.replace.success.known_item",
        };
        return tally.send(c, s, None, [key, key], |_, n| [vec![n.to_string()], p.to_vec(), item.clone().into_iter().collect()].concat());
    }
    let one = tally.only();
    let keys = match (what, &item) {
        ("modify", _) => ["commands.item.entity.modify.success.single", "commands.item.entity.modify.success.multiple"],
        (_, None) => ["commands.item.entity.replace.success.single", "commands.item.entity.replace.success.multiple"],
        _ => ["commands.item.entity.replace.success.single.known_item", "commands.item.entity.replace.success.multiple.known_item"],
    };
    // 一个时是（格数, 名字），几个时只有（几个）
    tally.send(c, s, None, keys, |who, n| {
        let mut v = if one { vec![n.to_string(), who.to_string()] } else { vec![who.to_string()] };
        v.extend(item.clone());
        v
    })
}

/// `ExecuteCommand.countItems`
pub(super) fn count_items(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let slots = a.slots("slots")?.clone();
    let test = a.item_test("item_predicate")?.clone();
    let mut n = 0;
    for (_, l) in select(c, s, a, "source", &slots, &SOURCE_KEYS)? {
        n += l.iter().filter_map(|x| x.get(c)).filter(|x| test.has(x)).map(|x| x.count as i32).sum::<i32>();
    }
    Ok(n)
}

/// `ExecuteCommand.countSlots`
pub(super) fn count_slots(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let slots = a.slots("slots")?.clone();
    Ok(select(c, s, a, "source", &slots, &SOURCE_KEYS)?.iter().map(|(_, l)| l.len() as i32).sum())
}
