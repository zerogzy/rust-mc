//! `loot`，照抄原版 26.3 `LootCommand`；方块的 `LootTable`（`RandomizableContainer.unpackLootTable`）也在这里装。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/command_host/loot.rs`、
//! `crates/horizon-client/src/game/administration/commands/execute.rs` 和 `crates/horizon-gameplay/src/commands/loot.rs`。
//! 改动：到目标世界读取死亡掉落表，按原版在执行世界用执行坐标掷表；发放物品时到收件人的世界。

use super::item::container;
use super::{Res, loaded_pos};
use crate::commands::args::Ty;
use crate::commands::entities::ItemView;
use crate::commands::entity::{self, EType, EntityId, kind_id};
use crate::commands::exec::{Ctx, Tally, Who};
use crate::commands::ids::{Registry, vanilla};
use crate::commands::loot::{Kind, Params};
use crate::commands::slots::{MAIN_HAND, OFF_HAND, Place, entity_item};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{Done, Trigger, display_name, err, err_with};
use crate::text::{Text, item_key};
use crate::item::{Slot, Stack};
use crate::level;
use glam::{DVec3, IVec3};
use world::blocks::reg;

/// `ItemEntity.setDefaultPickUpDelay`
const PICKUP_DELAY: u32 = 10;

pub fn node() -> Node {
    let entity = arg("entities", Ty::ENTITIES).then(sources(arg("slot", Ty::Slot)).then(sources(arg("count", Ty::Int(0, i32::MAX)))));
    let block = arg("targetPos", Ty::BlockPos).then(sources(arg("slot", Ty::Slot)).then(sources(arg("count", Ty::Int(0, i32::MAX)))));
    lit("loot")
        .then(lit("replace").then(lit("entity").then(entity)).then(lit("block").then(block)))
        .then(lit("insert").then(sources(arg("targetPos", Ty::BlockPos))))
        .then(lit("give").then(sources(arg("players", Ty::PLAYERS))))
        .then(lit("spawn").then(sources(arg("targetPos", Ty::Vec3))))
}

/// 放哪以后跟着的“从哪来”。
fn sources(n: Node) -> Node {
    let tool = |n: Node| n.run(run).then(arg("tool", Ty::Item).run(run)).then(lit("mainhand").run(run)).then(lit("offhand").run(run));
    n.then(lit("fish").then(arg("loot_table", Ty::Loot(Kind::Table)).then(tool(arg("pos", Ty::BlockPos)))))
        .then(lit("loot").then(arg("loot_table", Ty::Loot(Kind::Table)).run(run)))
        .then(lit("kill").then(arg("target", Ty::ENTITY).run(run)))
        .then(lit("mine").then(tool(arg("pos", Ty::BlockPos))))
}

/// 放成的那些；只有一件时反馈里写是什么。
#[derive(Default)]
struct Used {
    tally: Tally,
    last: Slot,
}

impl Used {
    fn track(&mut self, s: Slot) {
        self.tally.add(Who::Shown(Text::default()), 1);
        self.last = s;
    }
}

fn run(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (drops, table) = roll(c, s, a)?;
    let mut used = Used::default();
    place(c, s, a, &drops, &mut used)?;
    let item = used.last.as_ref().map_or_else(|| Text::key("block.minecraft.air").bracketed(), |i| display_name(c.host, i));
    let count = i32::from(used.last.map_or(0, |i| i.count));
    let keys = match table {
        None => ["commands.drop.success.single", "commands.drop.success.multiple"],
        Some(_) => ["commands.drop.success.single_with_table", "commands.drop.success.multiple_with_table"],
    };
    let one = used.tally.only();
    Ok(used.tally.send_any(c, s, keys, |_, n| {
        let mut v = if one { texts![count, &item] } else { texts![n] };
        v.extend(table.as_ref().map(Text::from));
        v
    }))
}

// ---------------- 从哪来 ----------------

/// 掉落，和要在反馈里写的表（`kill`、`mine`）。
fn roll(c: &mut Ctx, s: &Source, a: &Args) -> Res<(Vec<Stack>, Option<String>)> {
    if let Some(t) = a.opt_target("target") {
        let target = c.entity(s, t)?;
        return kill(c, s, target).map(|(d, t)| (d, Some(t)));
    }
    let mut p = Params { origin: s.pos, this: s.entity, ..Params::default() };
    // `replace loot`、`insert loot` 的目标坐标叫 targetPos，这里的 pos 只会是 fish、mine 的
    let pos = match a.opt_coords("pos") {
        Some(at) => Some(loaded_pos(c, s, at)?),
        None => None,
    };
    if let Some(at) = pos {
        p.origin = at.as_dvec3() + DVec3::splat(0.5);
        p.tool = Some(tool(c, s, a)?);
    }
    if let Some(t) = a.opt_loot("loot_table") {
        let t = t.table()?;
        return Ok((c.roll(&t, p, 0), None));
    }
    let at = pos.ok_or_else(|| err("command.failed", &[]))?;
    mine(c, at, p).map(|(d, t)| (d, Some(t)))
}

fn tool(c: &mut Ctx, s: &Source, a: &Args) -> Res<Slot> {
    if let Some(i) = a.opt_item("tool") {
        return i.create(1);
    }
    let hand = match (a.has("mainhand"), a.has("offhand")) {
        (true, _) => MAIN_HAND,
        (_, true) => OFF_HAND,
        _ => return Ok(None),
    };
    let who = s.entity.ok_or_else(|| err("permissions.requires.entity", &[]))?;
    match who {
        EntityId::Player(_) | EntityId::Mob(_) => Ok(entity_item(c, who, hand).flatten()),
        _ => Err(err_with("commands.drop.no_held_items", vec![c.name(who)])),
    }
}

/// `dropBlockLoot`
fn mine(c: &mut Ctx, at: IVec3, mut p: Params) -> Res<(Vec<Stack>, String)> {
    let id = c.host.view().block(at);
    let tool = p.tool.clone().flatten();
    let ident = reg().block_ident(id).as_str().to_string();
    let (ns, path) = ident.split_once(':').unwrap_or(("minecraft", &ident));
    let book = c.cmds.lib.book.clone();
    // 挂在墙上的用立着的那种的表（`overrideLootTable`）
    let names = [format!("{ns}:blocks/{path}"), format!("{ns}:blocks/{}", path.replacen("wall_", "", 1))];
    let shulker = level::kind(id) == level::Kind::Shulker;
    let found = names.iter().find(|n| book.loot.has(Kind::Table, n)).cloned();
    if let Some(name) = found.clone().filter(|_| !shulker) {
        p.block = Some(id);
        p.block_entity = c.host.level().entities.contains_key(&at).then_some(at);
        // 写坏了的表当空的
        let drops = book.loot.table(&name, &book).map_or(Vec::new(), |t| c.roll(&t, p, 0));
        return Ok((drops, name));
    }
    // 没有表的原版方块（`noLootTable`）；没给官方 jar 时分不出来，看引擎掉不掉东西
    let no_table = found.is_none() && vanilla(Registry::Block, &ident);
    if no_table && (book.loot.official() || reg().item_id(id).is_none()) {
        return Err(err_with("commands.drop.no_loot_table.block", vec![Text::key(item_key("block", &ident))]));
    }
    // 引擎自己的方块照引擎挖的那样掉；潜影盒的表不会把里面的东西写到物品上，也用引擎的
    let mut drops = Vec::new();
    c.host.edit(&mut |e| {
        // 算掉落时会把方块实体里的东西拿走，这里不是真挖
        let had = e.lv.entities.get(&at).cloned();
        drops = e.drops(at, id, tool.clone());
        if let Some(b) = had {
            e.lv.entities.insert(at, b);
        }
    });
    let [first, _] = names;
    Ok((drops, found.unwrap_or(first)))
}

/// `dropKillLoot`
fn kill(c: &mut Ctx, s: &Source, target: EntityId) -> Res<(Vec<Stack>, String)> {
    let table = c.beside(target, |c| {
        let id = match entity::get(c.cmds, c.host, target).map(|e| e.ty) {
            Some(EType::Player) => "minecraft:player".to_string(),
            Some(EType::Mob(k)) => kind_id(k),
            // 掉落物、标记、展示实体、交互实体都没有表
            _ => return Err(err_with("commands.drop.no_loot_table.entity", vec![c.name(target)])),
        };
        // `DeathLootTableSeed` 只在真死的时候用，命令掷的时候不看
        let own = c.cmds.extra.get(&target).and_then(|e| e.get("DeathLootTable"));
        Ok(own.and_then(|t| t.as_str().map(crate::commands::full_id)).unwrap_or_else(|| id.replacen(':', ":entities/", 1)))
    })?;
    let p = Params {
        origin: s.pos,
        this: Some(target),
        attacker: s.entity,
        direct_attacker: s.entity,
        attacking_player: s.entity.filter(|e| e.is_player()),
        damage: Some("minecraft:magic".into()),
        ..Params::default()
    };
    let book = c.cmds.lib.book.clone();
    let drops = book.loot.table(&table, &book).map_or(Vec::new(), |t| c.roll(&t, p, 0));
    Ok((drops, table))
}

// ---------------- 放哪 ----------------

fn place(c: &mut Ctx, s: &Source, a: &Args, drops: &[Stack], used: &mut Used) -> Res<()> {
    if a.has("give") {
        let who = c.players(s, a.target("players")?)?;
        for d in drops {
            for &e in &who {
                // 放进了一些就算
                let left = c.beside(e, |c| Ok(c.on_settled(e, |c| c.host.give(d.clone()))))?;
                if left < d.count {
                    used.track(Some(d.clone()));
                }
            }
        }
    } else if a.has("spawn") {
        let pos = a.coords("targetPos")?.pos(s, c.host);
        for d in drops {
            let lv = c.host.level_mut();
            let mut side = || lv.float() as f64 * 0.2 - 0.1;
            let vel = DVec3::new(side(), 0.2, side());
            c.host.add_item(ItemView { id: 0, pos, vel, stack: d.clone(), age: 0, pickup_delay: PICKUP_DELAY, on_ground: false });
            used.track(Some(d.clone()));
        }
    } else if a.has("insert") {
        let at = loaded_pos(c, s, a.coords("targetPos")?)?;
        container(c, at, "commands.item.target.not_a_container")?;
        unpack(c, at, s.entity);
        for d in drops {
            if insert(c, at, d.clone()) {
                used.track(Some(d.clone()));
            }
        }
    } else if a.opt_target("entities").is_some() {
        let who = c.entities(s, a.target("entities")?)?;
        let (from, n) = (a.int("slot")?, a.opt_int("count").unwrap_or(drops.len() as i32));
        for e in who {
            for i in 0..n {
                let d = drops.get(i as usize).cloned();
                if Place::Entity(e).slot(from.saturating_add(i)).set(c, d.clone()) {
                    used.track(d);
                }
            }
        }
    } else {
        let at = loaded_pos(c, s, a.coords("targetPos")?)?;
        let size = container(c, at, "commands.item.target.not_a_container")?.size(c).unwrap_or(0) as i32;
        unpack(c, at, s.entity);
        let (from, n) = (a.int("slot")?, a.opt_int("count").unwrap_or(drops.len() as i32));
        if !(0..size).contains(&from) {
            return Err(err("commands.item.target.no_such_slot", &[&from.to_string()]));
        }
        for i in 0..n {
            let d = drops.get(i as usize).cloned();
            if from + i >= size {
                // 原版在这里越界，整条命令报意外错误，前面放下的留着
                return Err(err("command.failed", &[]));
            }
            if may_place(c, at, (from + i) as usize, &d) {
                Place::Block(at).slot(from + i).set(c, d.clone());
                used.track(d);
            }
        }
    }
    Ok(())
}

/// `Container.canPlaceItem`
fn may_place(c: &mut Ctx, at: IVec3, i: usize, s: &Slot) -> bool {
    let kind = level::kind(c.host.view().block(at));
    let Some(s) = s else {
        return match kind {
            level::Kind::Furnace => i == 0,
            level::Kind::Books => false,
            _ => true,
        };
    };
    // 潜影盒只是漏斗放不进潜影盒（`canPlaceItemThroughFace`）
    if kind == level::Kind::Shulker {
        return true;
    }
    let mut ok = false;
    c.host.edit(&mut |e| ok = e.may_put(at, i, s));
    ok
}

/// `distributeToContainer`：遇到能叠的先叠上，遇到第一个空格子放下剩下的。
fn insert(c: &mut Ctx, at: IVec3, mut s: Stack) -> bool {
    let place = Place::Block(at);
    let mut changed = false;
    for i in 0..place.size(c).unwrap_or(0) {
        if s.count == 0 {
            break;
        }
        if !may_place(c, at, i, &Some(s.clone())) {
            continue;
        }
        let slot = place.slot(i as i32);
        match slot.get(c) {
            None => {
                slot.set(c, Some(s));
                return true;
            }
            Some(have) if have.count <= have.max() && have.same(&s) => {
                let n = s.count.min(s.max().saturating_sub(have.count));
                s.count -= n;
                slot.set(c, Some(Stack { count: have.count + n, ..have }));
                changed = true;
            }
            _ => {}
        }
    }
    changed
}

/// 没打开过就拆掉的战利品箱里的东西。
pub(in crate::commands) fn spilled(c: &mut Ctx, at: IVec3, table: &str, seed: i64) -> Vec<Stack> {
    let book = c.cmds.lib.book.clone();
    let Some(t) = book.loot.table(table, &book) else { return Vec::new() };
    let p = Params { origin: at.as_dvec3() + DVec3::splat(0.5), ..Params::default() };
    c.roll_into(&t, p, seed, (0..27).collect()).into_iter().map(|(_, s)| s).collect()
}

/// `RandomizableContainer.unpackLootTable`：容器还记着战利品表时掷一次，打散放进空格子。
pub(in crate::commands) fn unpack(c: &mut Ctx, at: IVec3, who: Option<EntityId>) {
    let Some((table, seed)) = c.host.level_mut().entities.get_mut(&at).and_then(|b| b.loot.take()) else { return };
    let place = Place::Block(at);
    let free: Vec<usize> = (0..place.size(c).unwrap_or(0)).filter(|i| place.slot(*i as i32).get(c).is_none()).collect();
    let book = c.cmds.lib.book.clone();
    let Some(t) = book.loot.table(&table, &book) else { return };
    let this = who.filter(|e| e.is_player());
    let luck = this.map_or(0.0, |e| {
        c.on(e, |c| {
            c.fire(Trigger::ContainerLoot, &Done { id: crate::commands::full_id(&table), ..Done::default() });
            c.host.player().attribute_value(crate::attribute::LUCK) as f32
        }).unwrap_or(0.0)
    });
    let p = Params { origin: at.as_dvec3() + DVec3::splat(0.5), this, luck, ..Params::default() };
    for (i, s) in c.roll_into(&t, p, seed, free) {
        place.slot(i as i32).set(c, Some(s));
    }
}
