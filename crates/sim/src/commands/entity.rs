//! 命令看到的实体：玩家和生物（design.md D2；掉落物等别的实体这一步选不到）。

use super::{Commands, Host};
use crate::Aabb;
use crate::mob::{Kind, kind_of, types};
use crate::player::{GameMode, Player};
use glam::DVec3;
use std::collections::BTreeSet;
use world::Identifier;

/// 哪个实体。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityId {
    Player,
    /// 生物的编号（`Mob::id`）。
    Mob(u32),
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
    /// 种类；玩家是 None。
    pub kind: Option<Kind>,
    pub mode: Option<GameMode>,
}

/// 种类的完整 id（`EntityType.getKey`）。
pub(crate) fn kind_id(k: Kind) -> String {
    if let Some(t) = types::all().iter().find(|t| t.kind == k) {
        return t.id.as_str().to_string();
    }
    let name = k.spec().name;
    let vanilla = Identifier::try_parse(name).is_some_and(|id| kind_of(id) == Some(k));
    format!("{}:{name}", if vanilla { "minecraft" } else { "betteranimals" })
}

/// 种类的名字的语言键（`Util.makeDescriptionId`）。
pub(crate) fn kind_key(k: Kind) -> String {
    format!("entity.{}", kind_id(k).replace([':', '/'], "."))
}

pub(crate) fn player(p: &Player) -> Entity {
    Entity {
        id: EntityId::Player,
        pos: p.pos,
        yaw: p.y_rot,
        pitch: p.x_rot,
        eye: p.eye_height_target() as f64,
        bbox: p.bbox(),
        kind: None,
        mode: Some(p.mode),
    }
}

pub(crate) fn mob(m: &crate::mob::Mob) -> Entity {
    Entity {
        id: EntityId::Mob(m.id),
        pos: m.pos,
        yaw: m.yaw,
        pitch: m.pitch,
        // EntityDimensions：没写眼睛高度的种类是身高的 0.85
        eye: m.height() * 0.85,
        bbox: m.bbox(),
        kind: Some(m.kind),
        mode: None,
    }
}

/// 找一个实体；已经没有了是 None。
pub(crate) fn get(host: &dyn Host, id: EntityId) -> Option<Entity> {
    match id {
        EntityId::Player => Some(player(host.player())),
        EntityId::Mob(n) => host.mobs().get(n).map(mob),
    }
}

/// 生物在记分板里的名字：UUID 的样子（`Entity.getScoreboardName` 是 UUID；引擎的生物没有 UUID，用编号拼）。
pub(crate) fn mob_uuid(id: u32) -> String {
    format!("00000000-0000-0000-0000-{id:012x}")
}

pub(crate) fn parse_mob_uuid(s: &str) -> Option<u32> {
    let v = super::snbt::uuid(s)?;
    (v[..3] == [0, 0, 0]).then_some(v[3] as u32)
}

impl EntityId {
    /// 记分板里的名字（`getScoreboardName`）。
    pub fn scoreboard_name(self) -> String {
        match self {
            EntityId::Player => crate::hooks::command::PLAYER_NAME.to_string(),
            EntityId::Mob(n) => mob_uuid(n),
        }
    }
}

/// 显示的名字（`getDisplayName`）。
pub(crate) fn display_name(host: &dyn Host, id: EntityId) -> String {
    match id {
        EntityId::Player => crate::hooks::command::PLAYER_NAME.to_string(),
        EntityId::Mob(n) => match host.mobs().get(n) {
            Some(m) => host.translate(&kind_key(m.kind), &[]),
            None => mob_uuid(n),
        },
    }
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
