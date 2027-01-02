//! 一局里的几个世界（openspec 变更 level-set D1）。
//! 按 Horizon 833aa39ae 的 crates/horizon-client/src/game/world/levels/residency.rs 查实体归属，
//! 这里直接用已停放的世界名单和本局唯一编号，不另建区域索引。
//!
//! `Game` 的 `lv`、`mobs`、`drops` 这些每个世界一份的字段，装的是正轮到的那个世界；别的在 [`Game::elsewhere`]。
//! [`Game::in_level`] 把一个世界换上来，跑完换回去。平时换在上面的是主世界。

use crate::access::EditWorld;
use crate::{Drops, Game, Someone};
use sim::commands::EntityId;
use sim::level::Level;
use sim::mob::Mobs;
use std::mem::swap;
use world::Identifier;

/// 没轮到的一个世界。字段和 [`Game`] 里同名的一一对应。几个世界共用的状态（时间、规则……）在它手里是旧的，
/// 所以字段不公开：要读要改都走 [`Game::in_level`]。
pub struct Parked {
    lv: Level,
    mobs: Mobs,
    drops: Drops,
    beds: Vec<(glam::IVec3, bool)>,
    past: crate::past::Past,
    absent_mobs: std::collections::BTreeMap<String, u32>,
    empty: u32,
    /// 坐在 [`Game::player`] 那个位子上的人，和在这个世界里的别人。没有人时位子上是个替身（[`stand_in`]）：
    /// 这个世界里要交给"正在处理的玩家"的东西落在它身上，碰不到别的世界的人。
    seat: Someone,
    others: Vec<Someone>,
}

/// 替身的编号：留给玩家的倒数第二个，从 0 往上发的发不到它。空位子平常用的 [`sim::mob::PLAYER`] 是房主的，
/// 最后一个是存档里「牵绳的人不在」用的。
const STAND_IN: u32 = sim::mob::player_id(u16::MAX - 1);

fn stand_in() -> Someone {
    Someone { id: STAND_IN, ..Someone::nobody() }
}

/// 换回去的那一下放在析构里：中途恐慌也换得回来。
struct Turned<'a, W: EditWorld> {
    g: &'a mut Game,
    w: &'a mut W,
    k: usize,
    back: Identifier,
}

impl<W: EditWorld> Drop for Turned<'_, W> {
    fn drop(&mut self) {
        self.g.turn(self.k);
        let restored = self.w.turn_to(self.back);
        // 正在展开时保留原来的错误，避免析构里再次恐慌导致进程中止。
        assert!(restored || std::thread::panicking(), "换不回 {} 的方块仓库", self.back);
    }
}

impl Game {
    /// 多开一个世界，`lv.dimension` 是它的名字。编号和正轮到的世界共用，总线、线程、种子、存档目录也照它的；放东西进来之前调。
    pub fn add_level(&mut self, mut lv: Level) -> (&mut Mobs, &mut Drops) {
        assert!(lv.dimension != self.lv.dimension && self.elsewhere.iter().all(|p| p.lv.dimension != lv.dimension), "{} 已经开着了", lv.dimension);
        let mut mobs = Mobs::new(self.lv.seed);
        let mut drops = Drops::new();
        lv.share_ids(&self.lv);
        lv.prepare_weather(self.lv.weather.raining, self.lv.weather.thundering);
        mobs.share_ids(&self.mobs);
        drops.share_ids(&self.drops);
        lv.set_hooks(self.lv.hooks.clone());
        mobs.set_hooks(self.lv.hooks.clone());
        lv.threads = self.lv.threads.clone();
        lv.plants = self.lv.plants.clone();
        lv.save_dir = self.lv.save_dir.clone();
        (lv.seed, lv.flat) = (self.lv.seed, self.lv.flat);
        self.lv.pass_shared(&mut lv);
        lv.brief_mobs(&mut mobs);
        self.lv.pass_shared(&mut lv);
        if self.level_order.is_empty() {
            self.level_order.push(self.lv.dimension);
        }
        self.level_order.push(lv.dimension);
        self.elsewhere.push(Parked {
            lv,
            mobs,
            drops,
            beds: Vec::new(),
            past: Default::default(),
            absent_mobs: Default::default(),
            empty: 0,
            seat: stand_in(),
            others: Vec::new(),
        });
        let p = self.elsewhere.last_mut().unwrap();
        (&mut p.mobs, &mut p.drops)
    }

    /// 没轮到的世界，按开的先后。
    pub fn other_levels(&self) -> Vec<Identifier> {
        self.elsewhere.iter().map(|p| p.lv.dimension).collect()
    }

    /// 维度类型不随玩家或服务器共用状态一起换，读它不需要换世界。
    pub(crate) fn dimension_kind(&self, name: &str) -> Option<&world::dimension::DimensionType> {
        std::iter::once(&self.lv).chain(self.elsewhere.iter().map(|p| &p.lv))
            .find(|lv| lv.dimension.as_str() == name).map(|lv| lv.kind.as_ref())
    }

    pub(crate) fn other_level(&self, k: usize) -> Identifier {
        self.elsewhere[k].lv.dimension
    }

    /// 把 `dimension` 换上来跑 `f`，跑完换回去。没有这个世界是 None。可以嵌套，换回的是原来那个。
    /// 里面不能开、关世界，不能进人、走人。
    pub fn in_level<W: EditWorld, R>(&mut self, dimension: Identifier, w: &mut W, f: impl FnOnce(&mut Game, &mut W) -> R) -> Option<R> {
        let back = self.lv.dimension;
        if back == dimension {
            return Some(f(self, w));
        }
        let k = self.elsewhere.iter().position(|p| p.lv.dimension == dimension)?;
        if !w.turn_to(dimension) {
            return None;
        }
        self.turn(k);
        let t = Turned { g: self, w, k, back };
        Some(f(&mut *t.g, &mut *t.w))
    }

    /// 和 `elsewhere[k]` 对换每个世界一份的东西。`Parked` 在这里穷举拆开：加了字段不换就编译不过。
    fn turn(&mut self, k: usize) {
        // 正在处理的那个人的事里交出的消息，换人之前写上是给他的；替身没有名字，谁也收不到
        self.lv.hooks.address_replies(&self.cmd.me.name);
        self.show_me();
        let mut seat = std::mem::replace(&mut self.elsewhere[k].seat, Someone::nobody());
        // 在换世界之前：`Level::ender` 里是正坐着的人的，得先还给他
        self.trade(&mut seat);
        let Parked { lv, mobs, drops, beds, past, absent_mobs, empty, seat: place, others } = &mut self.elsewhere[k];
        *place = seat;
        self.lv.pass_shared(lv);
        self.cmd.engine.turn_things(self.lv.dimension, lv.dimension);
        swap(&mut self.lv, lv);
        swap(&mut self.mobs, mobs);
        swap(&mut self.drops, drops);
        swap(&mut self.beds, beds);
        swap(&mut self.past, past);
        swap(&mut self.absent_mobs, absent_mobs);
        swap(&mut self.empty, empty);
        // 人留在自己的世界里，不然这个世界的生物看得见别处的人
        swap(&mut self.others, others);
        if self.present {
            self.turned();
        }
    }

    /// 走完一刻：替身换个新的，它收到的那些不攒着。
    pub(crate) fn renew_stand_in(&mut self) {
        if self.id == STAND_IN && !self.present {
            self.trade(&mut stand_in());
        }
    }

    pub(crate) fn parked_players(&self) -> impl Iterator<Item = &Someone> {
        self.elsewhere.iter().flat_map(|p| std::iter::once(&p.seat).chain(&p.others)).filter(|o| o.present)
    }

    pub(crate) fn parked_player_mut(&mut self, id: u128) -> Option<&mut Someone> {
        self.elsewhere.iter_mut().flat_map(|p| std::iter::once(&mut p.seat).chain(&mut p.others))
            .find(|o| o.present && o.me.id() == id)
    }

    /// 实体在没轮到的世界里。
    pub(crate) fn is_elsewhere(&self, id: EntityId) -> bool {
        self.parked_dimension(id).is_some()
    }

    pub(crate) fn parked_dimension(&self, id: EntityId) -> Option<Identifier> {
        self.elsewhere.iter().find(|p| match id {
            EntityId::Mob(n) => p.mobs.get(n).is_some(),
            EntityId::Item(n) => p.drops.list.iter().any(|i| i.picked.is_none() && i.id == n),
            // 命令实体的名单跟着引擎换，由引擎自己查。
            EntityId::Thing(_) => false,
            EntityId::Player(n) => (p.seat.present && p.seat.id == n) || p.others.iter().any(|o| o.present && o.id == n),
        }).map(|p| p.lv.dimension)
    }

    pub(crate) fn parked_mob(&self, id: u32) -> Option<&sim::mob::Mob> {
        self.elsewhere.iter().find_map(|p| p.mobs.get(id))
    }

    pub(crate) fn parked_stack(&self, id: u32) -> Option<&sim::item::Stack> {
        self.elsewhere.iter().flat_map(|p| &p.drops.list).find(|i| i.picked.is_none() && i.id == id).map(|i| &i.stack)
    }

    /// anchored eyes 取执行者的眼高，哪怕命令的执行地点已经换了。
    pub(crate) fn parked_eye(&self, id: EntityId) -> Option<f64> {
        match id {
            EntityId::Player(n) => self.parked_players().find(|o| o.id == n).map(|o| o.player.eye_height_target() as f64),
            EntityId::Mob(n) => self.parked_mob(n).map(|m| m.eye_height()),
            EntityId::Item(n) => self.parked_stack(n).map(|_| 0.25 * 0.85),
            _ => None,
        }
    }

    /// 没轮到的世界里的生物和还没捡起的掉落物。
    pub(crate) fn visit_parked_entities(&self, visit: &mut dyn FnMut(EntityId)) {
        for p in &self.elsewhere {
            for m in &p.mobs.list {
                visit(EntityId::Mob(m.id));
            }
            for i in &p.drops.list {
                if i.picked.is_none() {
                    visit(EntityId::Item(i.id));
                }
            }
        }
    }

    /// 每个世界的生物，正轮到的在前。
    pub(crate) fn all_mobs(&mut self) -> impl Iterator<Item = &mut Mobs> {
        std::iter::once(&mut self.mobs).chain(self.elsewhere.iter_mut().map(|p| &mut p.mobs))
    }
}
