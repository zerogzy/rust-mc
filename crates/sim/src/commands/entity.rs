//! 命令看到的实体：玩家、生物、掉落物、命令实体（openspec 变更 commands-entity-data design.md D1）。

use super::entities::{ItemView, Thing, ThingKind};
use super::{Commands, Host};
use crate::Aabb;
use crate::mob::{Kind, kind_of, types};
use crate::player::{GameMode, Player};
use crate::text::Text;
use glam::DVec3;
use std::collections::BTreeSet;
use world::Identifier;

/// 哪个实体。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityId {
    /// 玩家的实体编号（[`crate::mob::player_id`]）。
    Player(u32),
    /// 生物的编号（`Mob::id`）。
    Mob(u32),
    /// 掉落物的编号（[`ItemView::id`]）。
    Item(u32),
    /// 命令实体的编号（[`Thing::id`]）。
    Thing(u32),
}

impl EntityId {
    /// 做这件事的玩家。记的地方不知道是哪个人时先写它，`Commands::settle` 换成正在结算的那个（commands-online design.md「风险」）。
    pub const DOER: EntityId = EntityId::Player(0);

    pub fn is_player(self) -> bool {
        matches!(self, EntityId::Player(_))
    }
}

/// 实体的种类（`EntityType`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum EType {
    Player,
    Mob(Kind),
    Item,
    Thing(ThingKind),
    /// 箭。命令看不到它，[`EType::parse`] 不给；只有附魔的条件认（`#arrows`）。
    Arrow,
}

impl EType {
    /// 引擎的种类；原版有、引擎没有是 None；都没有是 Err。
    pub fn parse(id: &str) -> Result<Option<EType>, ()> {
        match id {
            "minecraft:player" => return Ok(Some(EType::Player)),
            "minecraft:item" => return Ok(Some(EType::Item)),
            _ => {}
        }
        if let Some(k) = ThingKind::ALL.iter().find(|k| k.id() == id) {
            return Ok(Some(EType::Thing(*k)));
        }
        match Identifier::try_parse(id).and_then(kind_of) {
            Some(k) => Ok(Some(EType::Mob(k))),
            None if super::ids::vanilla(super::ids::Registry::Entity, id) => Ok(None),
            None => Err(()),
        }
    }

    /// 完整 id（`EntityType.getKey`）。
    pub fn id(self) -> String {
        match self {
            EType::Player => "minecraft:player".into(),
            EType::Item => "minecraft:item".into(),
            EType::Arrow => "minecraft:arrow".into(),
            EType::Thing(k) => k.id().into(),
            EType::Mob(k) => kind_id(k),
        }
    }

    /// 名字的语言键（`Util.makeDescriptionId`）。
    pub fn key(self) -> String {
        format!("entity.{}", self.id().replace([':', '/'], "."))
    }
}

/// 一个实体这会儿的样子。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entity {
    pub id: EntityId,
    pub pos: DVec3,
    /// 偏航、俯仰。
    pub yaw: f32,
    pub pitch: f32,
    pub eye: f64,
    pub bbox: Aabb,
    pub ty: EType,
    pub mode: Option<GameMode>,
}

/// 生物种类的完整 id。
pub(crate) fn kind_id(k: Kind) -> String {
    if let Some(t) = types::all().iter().find(|t| t.kind == k) {
        return t.id.as_str().to_string();
    }
    let name = k.spec().name;
    format!("minecraft:{name}")
}

pub(crate) fn player(id: u32, p: &Player) -> Entity {
    Entity { id: EntityId::Player(id), pos: p.pos, yaw: p.y_rot, pitch: p.x_rot, eye: p.eye_height_target() as f64, bbox: p.bbox(), ty: EType::Player, mode: Some(p.mode) }
}

pub(crate) fn mob(m: &crate::mob::Mob) -> Entity {
    Entity {
        id: EntityId::Mob(m.id),
        pos: m.pos,
        yaw: m.yaw,
        pitch: m.pitch,
        eye: m.eye_height(),
        bbox: m.bbox(),
        ty: EType::Mob(m.kind),
        mode: None,
    }
}

fn boxed(pos: DVec3, w: f64, h: f64) -> Aabb {
    Aabb { min: pos - DVec3::new(w / 2.0, 0.0, w / 2.0), max: pos + DVec3::new(w / 2.0, h, w / 2.0) }
}

/// `ItemEntity`：0.25 见方。
pub(crate) fn item(v: &ItemView) -> Entity {
    Entity { id: EntityId::Item(v.id), pos: v.pos, yaw: 0.0, pitch: 0.0, eye: 0.25 * 0.85, bbox: boxed(v.pos, 0.25, 0.25), ty: EType::Item, mode: None }
}

pub(crate) fn thing(t: &Thing) -> Entity {
    let (w, h) = t.size();
    Entity { id: EntityId::Thing(t.id), pos: t.pos, yaw: t.yaw, pitch: t.pitch, eye: h * 0.85, bbox: boxed(t.pos, w, h), ty: EType::Thing(t.kind), mode: None }
}

fn parked_thing<'a>(c: &'a Commands, host: &dyn Host, id: u32) -> Option<(world::Identifier, &'a Thing)> {
    host.dimensions().iter().find_map(|&dim| {
        let list = c.parked_things.get(dim.as_str())?;
        let i = list.binary_search_by_key(&id, |t| t.id).ok()?;
        Some((dim, &list[i]))
    })
}

/// 按全局编号查归属。没有该实体时仍由当前世界的查找返回空。
pub(crate) fn resident(c: &Commands, host: &dyn Host, id: EntityId) -> world::Identifier {
    let here = host.level().dimension;
    if let EntityId::Thing(n) = id {
        return parked_thing(c, host, n).map_or(here, |(dim, _)| dim);
    }
    host.parked_dimension(id).unwrap_or(here)
}

/// 找一个实体；已经没有了是 None。
pub(crate) fn get(c: &Commands, host: &dyn Host, id: EntityId) -> Option<Entity> {
    match id {
        EntityId::Player(n) => host.body(n).map(|p| player(n, p)),
        EntityId::Mob(n) => host.mobs().get(n).map(mob),
        EntityId::Item(n) => host.item(n).as_ref().map(item),
        EntityId::Thing(n) => c.thing(n).map(thing),
    }
}

/// 实体是否还在，含暂时打不开的维度里保存的命令实体。
pub(super) fn stored(c: &Commands, host: &dyn Host, id: EntityId) -> bool {
    let present = match id {
        EntityId::Thing(n) => c.has_thing(n),
        _ => get(c, host, id).is_some(),
    };
    present || host.elsewhere(id)
}

/// 眼睛的高度（`getEyeHeight`），给 `anchored eyes` 用。命令实体的不算（只有 `interaction` 不是 0）。
pub(crate) fn eye(host: &dyn Host, id: EntityId) -> f64 {
    if let Some(height) = host.parked_eye(id) {
        return height;
    }
    match id {
        EntityId::Player(n) => host.body(n).map_or(0.0, |p| player(n, p).eye),
        EntityId::Mob(n) => host.mobs().get(n).map_or(0.0, |m| mob(m).eye),
        EntityId::Item(n) => host.item(n).map_or(0.0, |v| item(&v).eye),
        EntityId::Thing(_) => 0.0,
    }
}

/// 在场的玩家，按进来的先后（`PlayerList.getPlayers`）。
pub(crate) fn players(host: &dyn Host) -> Vec<Entity> {
    host.ids().into_iter().filter_map(|n| host.body(n).map(|p| player(n, p))).collect()
}

/// 让 `e` 换到上面来（[`Host::turn`]），返回要换回去的那个人；本来就是他、不是玩家、不在场时是 None。
/// 平时用 [`on`]。
pub(super) fn turn(c: &mut Commands, host: &mut dyn Host, e: EntityId) -> Option<EntityId> {
    let now = c.myself();
    match e {
        EntityId::Player(n) if e != now && host.turn(n, c) => Some(now),
        _ => None,
    }
}

/// `e` 是玩家时让他换到上面来跑 `f`，跑完换回去。[`Host::player`]、[`Host::slot`]、引擎里一人一份的东西（[`super::Own`]）
/// 都是换在上面的那个人的，碰之前要先换（commands-online design.md D2）。
pub(crate) fn on<R>(c: &mut Commands, host: &mut dyn Host, e: EntityId, f: impl FnOnce(&mut Commands, &mut dyn Host) -> R) -> R {
    let Some(back) = turn(c, host, e) else { return f(c, host) };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(c, host)));
    turn(c, host, back);
    match result {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// 现在有的全部实体：玩家、生物、掉落物、命令实体（`ServerLevel.getEntities` 的次序引擎里没有对应，照这个次序）。
pub(crate) fn all(c: &Commands, host: &dyn Host) -> Vec<Entity> {
    let mut v = players(host);
    v.extend(host.mobs().list.iter().map(mob));
    v.extend(host.items().iter().map(item));
    v.extend(c.things().iter().map(thing));
    v
}

/// 实体还活着没有（`Entity.isAlive`）；没有这个实体是 false。
pub(crate) fn alive(c: &Commands, host: &dyn Host, id: EntityId) -> bool {
    match id {
        EntityId::Player(n) => host.body(n).is_some_and(|p| p.alive()),
        EntityId::Mob(n) => host.mobs().get(n).is_some_and(|m| m.alive()),
        EntityId::Item(n) => host.item(n).is_some(),
        EntityId::Thing(n) => c.thing(n).is_some(),
    }
}

/// 显示的名字（`getDisplayName`）：在队里的加上队伍的前缀和后缀。
pub(crate) fn display_name(c: &Commands, host: &dyn Host, id: EntityId) -> Text {
    let name = own_name(c, host, id);
    match c.team_of(id) {
        Some((_, t)) => t.format(name),
        None => name,
    }
}

/// 名字本身（`getName`）：起过名字的是那个名字。
fn own_name(c: &Commands, host: &dyn Host, id: EntityId) -> Text {
    if let Some(n) = c.named_as(id) {
        return n;
    }
    let ty = match id {
        EntityId::Player(n) => return c.person(n).map(|m| Text::from(&m.name)).unwrap_or_default(),
        // ItemEntity.getName：里面那种物品的名字
        EntityId::Item(n) => {
            let item = host.item(n);
            if let Some(stack) = item.as_ref().map(|v| &v.stack).or_else(|| host.parked_stack(n)) {
                return super::stack_name(host, stack);
            }
            None
        }
        EntityId::Mob(n) => host.mobs().get(n).map(|m| m.kind).or_else(|| host.parked_mob_kind(n)).map(EType::Mob),
        EntityId::Thing(n) => c.thing(n).or_else(|| parked_thing(c, host, n).map(|(_, t)| t)).map(|t| EType::Thing(t.kind)),
    };
    match ty {
        Some(ty) => Text::key(ty.key()),
        None => c.uuid_of(id).map(|u| super::entities::uuid_text(u).into()).unwrap_or_default(),
    }
}

/// 同 [`own_name`]，写成服务端语言的字（`getPlainTextName`）。
pub(crate) fn plain_name(c: &Commands, host: &dyn Host, id: EntityId) -> String {
    let tr = |k: &str, a: &[String]| host.translate(k, a);
    own_name(c, host, id).named(&tr).render(&tr)
}

/// `Entity.MAX_ENTITY_TAG_COUNT`
const MAX_TAGS: usize = 1024;

impl Commands {
    /// 实体的标签。
    pub fn tags(&self, id: EntityId) -> Option<&BTreeSet<String>> {
        self.tags.get(&id)
    }

    /// `Entity.addTag`：已经有、满了是 false。
    pub fn add_tag(&mut self, id: EntityId, tag: &str) -> bool {
        let t = self.tags.entry(id).or_default();
        t.len() < MAX_TAGS && t.insert(tag.to_string())
    }

    pub fn remove_tag(&mut self, id: EntityId, tag: &str) -> bool {
        self.tags.get_mut(&id).is_some_and(|t| t.remove(tag))
    }
}
