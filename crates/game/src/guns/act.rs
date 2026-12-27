//! 枪的动作怎么结算（openspec 变更 game-mods D2）：本地走状态机，到了该打、该装的时候交一个动作过来，
//! 这里查合不合理，改弹药、背包、动物和方块。

use glam::DVec3;
use sim::item::{Slot, Stack};
use sim::player::GameMode;
use world::BlockId;

use super::data::{When, gun_of, named};
use super::shoot::{self, Field, Missile};
use super::stack::{self, Build};
use crate::access::EditWorld;
use crate::inventory::Inventory;
use crate::rivals::Rivals;
use crate::{Game, Show, Source, Ticked};

#[derive(Clone, Debug)]
pub enum GunAct {
    /// 打一次。`eye` = 本地这一帧的眼睛；`muzzle` = 枪口（弹道从这画，火箭从这出去）；`dirs` = 散布以后每一发往哪；
    /// `target` = 锁定的动物或玩家（实体编号）；`seen` = 本地画面上的生物这时在服务器的第几刻
    /// （`Mobs::tick_count`，插值以后的，带小数），0 = 没说。
    Fire { off: bool, aiming: bool, eye: DVec3, muzzle: DVec3, dirs: Vec<DVec3>, target: Option<u32>, seen: f64 },
    /// 装进去几发。
    Load { off: bool, count: u32 },
    NextMode,
    NextScope,
    /// 扔手雷。
    Throw { eye: DVec3, dir: DVec3 },
    /// 手里的和饰品栏第几格的枪对调。
    Holster { slot: usize },
    /// 主手的枪瞄着、忙着（变了才发）：这时不能疾跑。
    Hold { aiming: bool, busy: bool },
}

/// 枪在权威一侧记的东西。
#[derive(Default)]
pub struct Arms {
    /// 飞着的榴弹、火箭、手雷。
    pub missiles: Vec<Missile>,
    /// 每只动物上次响中弹声是第几刻。
    heard: Vec<(u32, u64)>,
    aiming: bool,
    busy: bool,
    /// 下一个飞行物的编号。
    next: u32,
}

impl Arms {
    /// 换了人以后（`Game::as_player`）：飞行物的编号大家接着同一个数往下编，本地按编号认它们。
    pub(crate) fn keep_numbering(&mut self, other: &mut Arms) {
        std::mem::swap(&mut self.next, &mut other.next);
    }
}

/// 眼睛、枪口离玩家最远多少格。
const REACH: f64 = 4.0;

/// 能放进副手吗（不能双持的枪不行）。
pub fn off_ok(s: Slot) -> bool {
    s.and_then(|s| gun_of(s.id)).is_none_or(|g| g.dual)
}

fn rounds(b: &Build) -> Vec<BlockId> {
    b.rounds().into_iter().filter_map(|n| named(n).map(|d| d.id)).collect()
}

/// 身上还有多少能装的。
pub fn spare(b: &Build, inv: &Inventory, infinite: bool) -> u32 {
    if infinite {
        return u32::MAX;
    }
    let ids = rounds(b);
    inv.items.iter().chain([&inv.offhand]).flatten().filter(|s| ids.contains(&s.id)).map(|s| s.count as u32).sum()
}

fn spend(b: &Build, inv: &mut Inventory, mut n: u32) {
    let ids = rounds(b);
    for s in inv.items.iter_mut().chain([&mut inv.offhand]) {
        while n > 0 && s.is_some_and(|s| ids.contains(&s.id)) {
            n -= sim::item::take(s, n.min(255) as u8).map_or(n, |s| s.count as u32);
        }
    }
}

fn unit(d: DVec3) -> bool {
    (d.length() - 1.0).abs() < 1e-3
}

impl Game {
    pub(crate) fn gun_act(&mut self, a: GunAct, w: &mut impl EditWorld) {
        if !self.player.alive() || self.player.mode == GameMode::Spectator {
            return;
        }
        match a {
            GunAct::Fire { off, aiming, eye, muzzle, dirs, target, seen } => self.gun_fire(off, aiming, eye, muzzle, &dirs, target, seen, w),
            GunAct::Load { off, count } => {
                let Some(b) = self.gun_in(off).map(|s| stack::build(s)).filter(|b| !b.endless()) else { return };
                let creative = self.player.mode == GameMode::Creative;
                let n = count.min(b.capacity().saturating_sub(b.loaded())).min(spare(&b, &self.inv, creative));
                if n == 0 {
                    return;
                }
                if !creative {
                    spend(&b, &mut self.inv, n);
                }
                if let Some(s) = self.gun_in(off) {
                    stack::change(s, |b| b.load(b.loaded() + n));
                }
            }
            GunAct::NextMode => {
                if let Some(s) = self.gun_in(false) {
                    stack::change(s, |b| _ = b.next_mode());
                }
            }
            GunAct::NextScope => {
                if let Some(s) = self.gun_in(false) {
                    stack::change(s, |b| b.next_scope());
                }
            }
            GunAct::Throw { eye, dir } => {
                let Some((item, shot)) = named("grenade").and_then(|d| Some((d.name.as_str(), d.shot.as_ref()?))) else { return };
                if self.inv.selected_stack().is_none_or(|s| s.name() != item) || !self.eye_ok(eye) || !unit(dir) {
                    return;
                }
                self.launch(|id| Missile::new(id, item, shot, eye - DVec3::Y * 0.1, dir, eye + dir, None));
                if self.player.mode != GameMode::Creative {
                    self.inv.take(false, 1);
                }
            }
            GunAct::Holster { slot } => {
                if self.inv.carry.is_none() && self.inv.can_draw(slot) {
                    self.inv.draw(slot);
                }
            }
            GunAct::Hold { aiming, busy } => self.hold_gun(aiming, busy),
        }
    }

    /// 主手的枪瞄着、忙着没有。影子的 `Game` 也要知道：自己的身体能不能疾跑看它。
    pub fn hold_gun(&mut self, aiming: bool, busy: bool) {
        (self.arms.aiming, self.arms.busy) = (aiming, busy);
        self.player.sprinting &= !aiming;
    }

    /// 这只手里的枪。
    fn gun_in(&mut self, off: bool) -> Option<&mut Stack> {
        self.inv.hand(off).as_mut().filter(|s| gun_of(s.id).is_some())
    }

    /// 报上来的眼睛在不在玩家身边：画面在上一刻和这一刻之间插值，离哪一头近按哪一头算。
    fn eye_ok(&self, eye: DVec3) -> bool {
        let p = &self.player;
        let up = DVec3::Y * p.eye_height_target() as f64;
        eye.distance(p.pos + up).min(eye.distance(p.old_pos + up)) <= REACH
    }

    /// 离 `from` 不到 `reach`、这个人打得到的动物和别的玩家。
    fn in_sight(&self, from: DVec3, reach: f64) -> Vec<shoot::Body> {
        let mut v = shoot::bodies(&self.mobs, self.ride, from, reach);
        v.extend(shoot::people(crate::rivals::all(&self.others), from, reach));
        v
    }

    fn launch(&mut self, make: impl FnOnce(u32) -> Missile) {
        let m = make(self.arms.next);
        self.arms.next = self.arms.next.wrapping_add(1);
        self.shows.push(Show::Launch(m.flying()));
        self.arms.missiles.push(m);
    }

    #[allow(clippy::too_many_arguments)]
    fn gun_fire(&mut self, off: bool, aiming: bool, eye: DVec3, muzzle: DVec3, dirs: &[DVec3], target: Option<u32>, seen: f64, w: &mut impl EditWorld) {
        let Some(b) = self.gun_in(off).map(|s| stack::build(s)) else { return };
        let (g, loaded) = (b.gun(), b.loaded());
        let Some(mode) = b.mode() else { return };
        let count = dirs.len() as u32;
        let sane = count >= 1 && count <= mode.pellets.max(1) && dirs.iter().all(|&d| unit(d)) && self.eye_ok(eye) && muzzle.distance(eye) <= REACH;
        if !sane || !b.endless() && loaded == 0 {
            return;
        }
        if !b.endless()
            && let Some(s) = self.gun_in(off)
        {
            stack::change(s, |b| b.load(loaded - 1));
        }
        if let Some((s, volume)) = b.fire_sound() {
            self.shows.push(Show::Sound { sound: format!("guns.{s}"), source: Source::Players, pos: eye, volume, pitch: 1.0, spread: 0.0 });
        }
        if let Some((item, shot)) = b.shot() {
            let locks = g.lock_ms > 0.0;
            let target = target.filter(|_| locks);
            let aim = match target.and_then(|t| shoot::place(&self.mobs, &self.others, t)) {
                Some(at) => at,
                None if locks => return,
                None => shoot::trace(w, &self.in_sight(eye, 150.0), eye, dirs[0], 150.0, false).at,
            };
            let go = if target.is_some() { dirs[0] } else { (aim - muzzle).normalize_or(dirs[0]) };
            self.launch(|id| Missile::new(id, item, shot, muzzle, go, aim, target));
            return;
        }
        let range = mode.range.min(self.client.view_distance as f64 * 16.0).min(if aiming { f64::MAX } else { 100.0 });
        let mut bodies = self.in_sight(eye, range);
        // 只倒回动物，打玩家按现在的算
        if let Some(then) = self.past.seen_by(self.id, seen) {
            for b in &mut bodies {
                b.bbox = then.of(b.id).unwrap_or(b.bbox);
            }
        }
        let effects = b.effects(When::Hit);
        for &dir in dirs {
            let hit = shoot::trace(w, &bodies, eye, dir, range, true);
            if !effects.is_empty() {
                self.shows.push(Show::GunHit { off, muzzle, at: hit.at, effects: effects.clone() });
            }
            let rivals = Rivals { me: self.id, name: &self.cmd.me.name, others: &mut self.others };
            let mut f = Field { w: &mut *w, lv: &mut self.lv, mobs: &mut self.mobs, ride: self.ride, rivals, out: &mut self.shows };
            shoot::strike(&mut f, &bodies, &hit, mode.damage, eye, self.ticks, &mut self.arms.heard);
            if hit.mob.is_some() {
                // 前一发打死的，后一发穿过去
                bodies.retain(|b| f.alive(b.id));
            }
        }
    }

    /// 每刻（玩家走完以后）：飞行物走一步；瞄着、忙着不能疾跑。
    pub(crate) fn gun_tick(&mut self, w: &mut impl EditWorld, t: &mut Ticked) {
        let mut flying = std::mem::take(&mut self.arms.missiles);
        let rivals = Rivals { me: self.id, name: &self.cmd.me.name, others: &mut self.others };
        let mut f = Field { w, lv: &mut self.lv, mobs: &mut self.mobs, ride: self.ride, rivals, out: &mut self.shows };
        flying.retain_mut(|m| m.tick(&mut f));
        self.arms.missiles = flying;
        t.missiles = self.arms.missiles.iter().map(Missile::flying).collect();
        t.guns = std::mem::take(&mut self.shows);
        t.sprinting = self.player.sprinting;
        if self.arms.aiming || self.arms.busy {
            self.player.sprinting = false;
        }
    }

    /// 长枪放不进副手：退回背包，背包满了才留着。
    pub(crate) fn long_gun(&mut self) {
        if off_ok(self.inv.offhand) {
            return;
        }
        if let Some(s) = self.inv.offhand.take()
            && self.inv.add(s, false) > 0
        {
            self.inv.offhand = Some(s);
        }
    }
}
