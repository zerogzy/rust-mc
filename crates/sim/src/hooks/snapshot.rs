//! 把方块、生物带走再放回来（openspec 变更 carryon-logic，design.md D1～D5）：处理器里看附近的生物、给一格拍快照、
//! 快照存进附件，还有"玩家的手被占着"。

use super::{Attachments, Ctx, Hooks, MobSnap, Registrar};
use crate::collide::Aabb;
use crate::level::BlockEntity;
use crate::mob::Mob;
use glam::IVec3;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _, ser::Error as _};
use serde_json::Value;
use std::sync::{Arc, OnceLock};
use world::BlockId;

impl<'w> Ctx<'w> {
    /// 和 `area` 碰着的活着的生物（`Level.getEntities(null, AABB)`）。只有右键方块、右键实体、玩家每刻这三个事件里有。
    pub fn entities(&self, area: Aabb) -> impl Iterator<Item = &'w Mob> + use<'w> {
        self.data.mobs.into_iter().flat_map(|m| &m.list).filter(move |m| m.alive() && m.bbox().intersects(&area))
    }

    /// 按编号找生物（`Level.getEntity(int)`）。有的事件同上。
    pub fn entity(&self, id: u32) -> Option<&'w Mob> {
        let m = self.data.mobs?;
        m.find(id).map(|i| &m.list[i])
    }

    /// 骑在 `id` 身上的那只（`Entity.getFirstPassenger`）。
    pub fn first_passenger(&self, id: u32) -> Option<&'w Mob> {
        self.data.mobs?.list.iter().find(|m| m.on == id && m.alive())
    }

    /// 这一格的方块和里面的东西（NeoForge `BlockSnapshot.create`）。蜂箱连里面的蜜蜂。
    pub fn snapshot(&self, pos: IVec3) -> BlockSnapshot {
        let bees = self.data.mobs.and_then(|m| m.hives.get(&pos));
        let mut entity = self.block_entity(pos).cloned();
        if let Some(h) = bees {
            entity.get_or_insert_default().hive = Some(Box::new(h.clone()));
        }
        if let Some(b) = &mut entity {
            (b.viewers, b.serial) = (0, 0);
        }
        BlockSnapshot { state: self.block(pos), entity: entity.map(Arc::new) }
    }
}

/// 一格方块和里面的东西的拷贝（照 NeoForge `BlockSnapshot`，不记位置）。能存进附件。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockSnapshot {
    pub state: BlockId,
    pub entity: Option<Arc<BlockEntity>>,
}

/// 方块快照、生物和存档里的写法互换。
#[derive(Clone, Copy)]
pub struct SnapshotCodec {
    pub save_block: fn(&BlockSnapshot) -> Value,
    pub load_block: fn(&Value) -> Option<BlockSnapshot>,
    pub save_mob: fn(&Mob) -> Value,
    pub load_mob: fn(&Value) -> Option<Mob>,
}

static CODEC: OnceLock<SnapshotCodec> = OnceLock::new();

/// 装上换法，进程里第一次有效（存档的写法在客户端，做法同 [`super::server::set_stack_codec`]）。没装时快照存不了。
pub fn set_snapshot_codec(c: SnapshotCodec) {
    let _ = CODEC.set(c);
}

const NO_CODEC: &str = "没有装快照的存档换法（set_snapshot_codec）";

impl Serialize for BlockSnapshot {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (CODEC.get().ok_or_else(|| S::Error::custom(NO_CODEC))?.save_block)(self).serialize(s)
    }
}

impl<'de> Deserialize<'de> for BlockSnapshot {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        (CODEC.get().ok_or_else(|| D::Error::custom(NO_CODEC))?.load_block)(&v).ok_or_else(|| D::Error::custom("认不得的方块"))
    }
}

impl Serialize for MobSnap {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (CODEC.get().ok_or_else(|| S::Error::custom(NO_CODEC))?.save_mob)(&self.0).serialize(s)
    }
}

impl<'de> Deserialize<'de> for MobSnap {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let m = (CODEC.get().ok_or_else(|| D::Error::custom(NO_CODEC))?.load_mob)(&v);
        m.map(|m| MobSnap(Arc::new(m))).ok_or_else(|| D::Error::custom("认不得的生物"))
    }
}

/// 玩家的手被模组占着（[`Registrar::hands_busy`]）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hands {
    /// 占着：不能换快捷栏、丢东西、换手、开背包，捡来的不放进空着的主手格，右键不对方块和东西起作用。
    pub busy: bool,
    /// 也不能挖、不能打。
    pub no_attack: bool,
}

/// 看玩家的附件说手占没占着。
type HandsFn = Box<dyn Fn(&Attachments) -> Hands + Send + Sync>;

#[derive(Default)]
struct HandsBusy(Vec<HandsFn>);

impl Registrar<'_> {
    /// 登记"玩家的手被占着"的条件，看玩家身上的附件，每刻问一次。NeoForge 没有对应的事件，模组靠一串 mixin 拦快捷栏、
    /// 丢弃键这些；这里给一个口子。
    pub fn hands_busy(&mut self, f: impl Fn(&Attachments) -> Hands + Send + Sync + 'static) {
        self.ext::<HandsBusy>().0.push(Box::new(f));
    }
}

impl Hooks {
    /// 玩家的手现在被占着没有。
    pub fn hands(&self, player: &Attachments) -> Hands {
        let all = self.ext::<HandsBusy>().map_or(&[][..], |h| &h.0);
        all.iter().map(|f| f(player)).fold(Hands::default(), |a, b| Hands { busy: a.busy || b.busy, no_attack: a.no_attack || b.no_attack })
    }
}
