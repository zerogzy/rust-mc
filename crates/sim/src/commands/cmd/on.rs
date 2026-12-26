//! `execute on <关系>`，照原版 26.3 `ExecuteCommand.createRelationOperations`（openspec 变更 commands-entity-data design.md D6）。
//! 执行者换成和它有这个关系的实体，位置、朝向不变；没有执行者、没有这个关系时后面的命令不跑。

use super::Res;
use crate::commands::entity::EntityId;
use crate::commands::exec::Ctx;
use crate::commands::nbt::Tag;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, lit};
use crate::mob::{PLAYER, Tie, flag};

const RELATIONS: [&str; 8] = ["owner", "leasher", "target", "attacker", "vehicle", "controller", "origin", "passengers"];

pub fn node() -> Node {
    lit("on").then_all(RELATIONS.map(|r| lit(r).fork(on)))
}

fn mob_or_player(id: u32) -> Option<EntityId> {
    match id {
        0 => None,
        PLAYER => Some(EntityId::Player),
        n => Some(EntityId::Mob(n)),
    }
}

/// `interaction` 实体的 `key`（`attack`、`interaction`）里记的玩家。
fn clicked(c: &Ctx, thing: u32, key: &str) -> Option<EntityId> {
    let Some(Tag::IntArray(u)) = c.cmds.thing(thing)?.data.get(key)?.as_compound()?.get("player") else { return None };
    c.cmds.by_uuid(<[i32; 4]>::try_from(u.as_slice()).ok()?).filter(|e| *e == EntityId::Player)
}

fn related(c: &Ctx,me: EntityId, relation: &str) -> Vec<EntityId> {
    let mobs = c.host.mobs();
    let riding = c.host.riding();
    let one = |e: Option<EntityId>| e.into_iter().collect::<Vec<_>>();
    match (relation, me) {
        // OwnableEntity.getOwner：认了主人的宠物；主人不是这里认得的人就没有
        ("owner", EntityId::Mob(n)) => one(mobs.get(n).filter(|m| m.kind.pet() && m.has(flag::TAME) && m.owner.is_none_or(|u| u == c.cmds.me.uuid)).map(|_| EntityId::Player)),
        // Leashable.getLeashHolder：拴在栅栏上的那个结引擎里不是实体
        ("leasher", EntityId::Mob(n)) => one(mobs.get(n).and_then(|m| match m.leash {
            Some(Tie::Player) => Some(EntityId::Player),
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
        ("vehicle", EntityId::Player) => one(riding.map(EntityId::Mob)),
        ("vehicle", EntityId::Mob(n)) => one(mobs.get(n).and_then(|m| mob_or_player(m.on)).filter(|e| *e != EntityId::Player)),
        // Pig.getControllingPassenger：带着鞍、骑着它的玩家手里拿着胡萝卜钓竿
        ("controller", EntityId::Mob(n)) if riding == Some(n) && mobs.get(n).is_some_and(|m| m.has(flag::SADDLE)) => {
            let held = |i: usize| c.host.slot(i).is_some_and(|s| s.name() == "carrot_on_a_stick");
            one((held(c.host.selected()) || held(crate::commands::OFFHAND_SLOT)).then_some(EntityId::Player))
        }
        // Entity.getPassengers
        ("passengers", EntityId::Mob(n)) => {
            let mut v = one((riding == Some(n)).then_some(EntityId::Player));
            v.extend(mobs.list.iter().filter(|m| m.on == n).map(|m| EntityId::Mob(m.id)));
            v
        }
        // 玩家的 attacker、origin（谁扔的、谁射的）引擎没记
        _ => Vec::new(),
    }
}

fn on(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let Some(me) = s.entity else { return Ok(Vec::new()) };
    let relation = RELATIONS.into_iter().find(|r| a.has(r)).unwrap_or("");
    Ok(related(c, me, relation).into_iter().map(|e| s.with(|s| s.entity = Some(e))).collect())
}
