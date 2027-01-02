//! `execute on <关系>`，照原版 26.3 `ExecuteCommand.createRelationOperations`（openspec 变更 commands-entity-data design.md D6）。
//! 执行者换成和它有这个关系的实体，位置、朝向不变；没有执行者、没有这个关系时后面的命令不跑。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/execute.rs`。
//! 改动：由 `related` 用 `Ctx::beside` 查执行者的关系，重定向只换实体。

use super::Res;
use crate::commands::entity::EntityId;
use crate::commands::exec::Ctx;
use crate::commands::nbt::Tag;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, lit};
use crate::commands::OFFHAND_SLOT;
use crate::mob::{Tie, flag, is_player};

const RELATIONS: [&str; 8] = ["owner", "leasher", "target", "attacker", "vehicle", "controller", "origin", "passengers"];

pub fn node() -> Node {
    lit("on").then_all(RELATIONS.map(|r| lit(r).fork(on)))
}

fn mob_or_player(id: u32) -> Option<EntityId> {
    match id {
        0 => None,
        n if is_player(n) => Some(EntityId::Player(n)),
        n => Some(EntityId::Mob(n)),
    }
}

/// 带着鞍的 `mount` 归谁驾驶（`Pig.getControllingPassenger`）：骑着它、手里拿着胡萝卜钓竿的玩家。
fn driver(c: &mut Ctx, mount: u32) -> Option<EntityId> {
    if !c.host.mobs().get(mount)?.has(flag::SADDLE) {
        return None;
    }
    let rider = c.host.ids().into_iter().find(|p| c.host.body(*p).is_some() && c.host.ride_of(*p) == Some(mount)).map(EntityId::Player)?;
    let holds = c.on_here(rider, |c| [c.host.selected(), OFFHAND_SLOT].iter().any(|i| c.host.slot(*i).is_some_and(|s| s.name() == "carrot_on_a_stick")));
    holds.then_some(rider)
}

/// `interaction` 实体的 `key`（`attack`、`interaction`）里记的玩家。
fn clicked(c: &Ctx, thing: u32, key: &str) -> Option<EntityId> {
    let Some(Tag::IntArray(u)) = c.cmds.thing(thing)?.data.get(key)?.as_compound()?.get("player") else { return None };
    c.cmds.by_uuid(<[i32; 4]>::try_from(u.as_slice()).ok()?).filter(|e| e.is_player())
}

/// 和 `me` 有这个关系的实体；不在场的玩家不算。
pub(in crate::commands) fn related(c: &mut Ctx, me: EntityId, relation: &str) -> Vec<EntityId> {
    c.beside(me, |c| {
        if let ("controller", EntityId::Mob(n)) = (relation, me) {
            return Ok(driver(c, n).into_iter().collect());
        }
        let mut found = linked(c, me, relation);
        found.retain(|e| !matches!(e, EntityId::Player(n) if c.host.body(*n).is_none() && c.host.parked_dimension(*e).is_none()));
        Ok(found)
    }).unwrap_or_default()
}

fn linked(c: &Ctx, me: EntityId, relation: &str) -> Vec<EntityId> {
    let mobs = c.host.mobs();
    let one = |e: Option<EntityId>| e.into_iter().collect::<Vec<_>>();
    match (relation, me) {
        // OwnableEntity.getOwner：认了主人的宠物；主人不是这里认得的人就没有。没记主人的归 0 号位的那个人
        ("owner", EntityId::Mob(n)) => one(mobs.get(n).filter(|m| m.kind.pet() && m.has(flag::TAME)).and_then(|m| match m.owner {
            Some(u) => c.cmds.by_uuid(u).filter(|e| e.is_player()),
            None => c.host.ids().first().map(|n| EntityId::Player(*n)),
        })),
        // Leashable.getLeashHolder：拴在栅栏上的那个结引擎里不是实体
        ("leasher", EntityId::Mob(n)) => one(mobs.get(n).and_then(|m| match m.leash {
            Some(Tie::Hand(n)) => Some(EntityId::Player(n)),
            Some(Tie::Mob(id)) => Some(EntityId::Mob(id)),
            _ => None,
        })),
        // Targeting.getTarget
        ("target", EntityId::Mob(n)) => one(mobs.get(n).and_then(|m| mob_or_player(m.target))),
        // Interaction.getTarget、getLastAttacker：上一个右键、左键点它的玩家
        ("target", EntityId::Thing(n)) => one(clicked(c, n, "interaction")),
        // LivingEntity.getLastAttacker
        ("attacker", EntityId::Mob(n)) => one(mobs.get(n).and_then(|m| mob_or_player(m.attacker))),
        ("attacker", EntityId::Thing(n)) => one(clicked(c, n, "attack")),
        // Entity.getVehicle
        ("vehicle", me) => one(c.cmds.vehicle(c.host, me)),
        // Entity.getPassengers
        ("passengers", me) => c.cmds.passengers(c.host, me),
        // 玩家的 attacker、origin（谁扔的、谁射的）引擎没记
        _ => Vec::new(),
    }
}

fn on(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let Some(me) = s.entity else { return Ok(Vec::new()) };
    let relation = RELATIONS.into_iter().find(|r| a.has(r)).unwrap_or("");
    Ok(related(c, me, relation).into_iter().map(|e| s.with(|s| s.entity = Some(e))).collect())
}
