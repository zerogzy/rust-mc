//! 一局里的几个世界（openspec 变更 level-set D1）。
//!
//! `Game` 的 `lv`、`mobs`、`drops` 这些每个世界一份的字段，装的是正轮到的那个世界；别的在 [`Game::elsewhere`]。
//! [`Game::in_level`] 把一个世界换上来，跑完换回去。平时换在上面的是主世界。

use crate::access::EditWorld;
use crate::{Drops, Game, Someone};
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
    /// 在这个世界里的玩家。
    present: bool,
    others: Vec<Someone>,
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
        self.w.turn_to(self.back);
    }
}

impl Game {
    /// 多开一个世界，`lv.dimension` 是它的名字。编号和正轮到的世界共用，总线、线程、种子、存档目录也照它的；放东西进来之前调。
    pub fn add_level(&mut self, mut lv: Level) {
        assert!(lv.dimension != self.lv.dimension && self.elsewhere.iter().all(|p| p.lv.dimension != lv.dimension), "{} 已经开着了", lv.dimension);
        let mut mobs = Mobs::new(1);
        let mut drops = Drops::new();
        lv.share_ids(&self.lv);
        mobs.share_ids(&self.mobs);
        drops.share_ids(&self.drops);
        lv.set_hooks(self.lv.hooks.clone());
        mobs.set_hooks(self.lv.hooks.clone());
        lv.threads = self.lv.threads.clone();
        lv.plants = self.lv.plants.clone();
        lv.save_dir = self.lv.save_dir.clone();
        (lv.seed, lv.flat) = (self.lv.seed, self.lv.flat);
        self.elsewhere.push(Parked {
            lv,
            mobs,
            drops,
            beds: Vec::new(),
            past: Default::default(),
            absent_mobs: Default::default(),
            empty: 0,
            present: false,
            others: Vec::new(),
        });
    }

    /// 没轮到的世界，按开的先后。
    pub fn other_levels(&self) -> Vec<Identifier> {
        self.elsewhere.iter().map(|p| p.lv.dimension).collect()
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
        let Parked { lv, mobs, drops, beds, past, absent_mobs, empty, present, others } = &mut self.elsewhere[k];
        self.lv.pass_shared(lv);
        swap(&mut self.lv, lv);
        swap(&mut self.mobs, mobs);
        swap(&mut self.drops, drops);
        swap(&mut self.beds, beds);
        swap(&mut self.past, past);
        swap(&mut self.absent_mobs, absent_mobs);
        swap(&mut self.empty, empty);
        // 人留在自己的世界里，不然这个世界的生物看得见别处的人
        swap(&mut self.present, present);
        swap(&mut self.others, others);
    }

    /// 别的世界里有没有编号是 `id` 的生物。
    pub(crate) fn mob_elsewhere(&self, id: u32) -> bool {
        self.elsewhere.iter().any(|p| p.mobs.get(id).is_some())
    }

    /// 别的世界里有没有编号是 `id` 的掉落物。
    pub(crate) fn item_elsewhere(&self, id: u32) -> bool {
        self.elsewhere.iter().any(|p| p.drops.list.iter().any(|i| i.picked.is_none() && i.id == id))
    }
}
