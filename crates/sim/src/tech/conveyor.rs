//! 沉浸工程的传送带（ConveyorBeltBlockEntity + ConveyorBase / Basic / Redstone / Drop / Extract / Split / Vertical，IConveyorBelt）。
//!
//! tech.v：0 方向（0 平、1 上坡、2 下坡），1 染色（0 没染，否则 DyeColor + 1），3 红石有没有信号（缓存，邻居变了再算），
//! 4 红石带：面板在左（原版 panelRight 取反）/ 分流带：下一个往右（原版 nextOutputLeft 取反）/ 抽取带：transferCooldown，
//! 5 抽取带 extractionSizeIndex，6 抽取带 relativeExtractDir（Rotation 序号，0 = 默认的 CLOCKWISE_180）。
//! items[0] = 盖板（方块物品）。最近 10 刻碰过的实体（EntityCollisionTracker）放 hist（不存档）：tick × 2^20 + 实体编号。
//!
//! 掉落物和玩家在客户端走，碰到传送带时调 `conveyor_collide`（Entity.checkInsideBlocks → onEntityCollision）。

use super::{Tk, tk};
use crate::item::Stack;
use crate::level::Event;
use crate::level::{Kind, kind};
use crate::place::{DOWN, E, Edits, N, S, UP, W, ccw, cw, facing_of, on, vec, withb};
use glam::{DVec3, IVec3};
use std::sync::Mutex;
use world::BlockId;
use world::blocks::{opposite, reg};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Conv {
    Basic,
    Redstone,
    Dropper,
    Extract,
    Splitter,
    Vertical,
}

pub fn conv_named(name: &str) -> Option<Conv> {
    Some(match name {
        "conveyor_basic" => Conv::Basic,
        "conveyor_redstone" => Conv::Redstone,
        "conveyor_dropper" => Conv::Dropper,
        "conveyor_extract" => Conv::Extract,
        "conveyor_splitter" => Conv::Splitter,
        "conveyor_vertical" => Conv::Vertical,
        _ => return None,
    })
}

/// 掉落物 / 玩家碰了要管的（传送带、溜槽）。
pub fn touches(id: BlockId) -> bool {
    matches!(tk(id), Tk::Conveyor(_) | Tk::Chute)
}

pub fn conv(id: BlockId) -> Option<Conv> {
    match tk(id) {
        Tk::Conveyor(c) => Some(c),
        _ => None,
    }
}

/// sigTransportDirections（按方块和它的 v[0]）。
pub fn transport_dirs(id: BlockId, v0: i32) -> Vec<usize> {
    let f = facing_of(id);
    match conv(id) {
        Some(Conv::Splitter) => vec![cw(f), ccw(f)],
        Some(Conv::Vertical) => vec![UP, f],
        Some(Conv::Basic | Conv::Dropper) if v0 == UPHILL => vec![f, UP],
        Some(Conv::Basic | Conv::Dropper) if v0 == DOWNHILL => vec![f, DOWN],
        Some(_) => vec![f],
        None => Vec::new(),
    }
}

pub const FLAT: i32 = 0;
pub const UPHILL: i32 = 1;
pub const DOWNHILL: i32 = 2;

/// ExtractConveyor.EXTRACTION_SIZE。
pub const EXTRACTION_SIZE: [i32; 5] = [1, 2, 4, 8, 16];

fn axis_z(d: usize) -> bool {
    matches!(d, N | S)
}

/// Java Math.signum（0 → 0）。
fn signum(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// 传送带上的一个实体（掉落物、玩家、动物）在这一刻的样子；`conveyor_collide` 直接改它。
pub struct Body<'a> {
    /// 实体编号（掉落物、玩家、动物各自不重）。
    pub id: u32,
    pub pos: DVec3,
    /// 上一刻的 y（yOld）。
    pub old_y: f64,
    pub delta: DVec3,
    pub width: f64,
    pub height: f64,
    pub player: bool,
    pub living: bool,
    pub shift: bool,
    pub flying: bool,
    pub on_ground: bool,
    pub fall: f32,
    pub tick_count: u32,
    /// 掉落物：东西、年龄、拾取冷却；不是掉落物 = None。
    pub stack: Option<Stack>,
    pub age: u32,
    pub pickup_delay: u32,
    /// PreventRemoteMovement（磁铁别吸）。
    pub no_magnet: bool,
    /// 分流带记的“往哪边走”（persistentData 里 conveyorDir + 位置）。
    pub split: &'a mut Vec<(IVec3, u8)>,
    /// 溜槽：上次响的那个溜槽、什么时候响的、什么时候卡墙（chutePos / chuteTime / chuteGlitched）。
    pub chute: (Option<IVec3>, u64, u64),
}

impl Body<'_> {
    fn alive(&self) -> bool {
        self.stack.is_none_or(|s| s.count > 0)
    }

    fn split_get(&self, p: IVec3) -> Option<usize> {
        self.split.iter().find(|x| x.0 == p).map(|x| x.1 as usize)
    }

    fn split_set(&mut self, p: IVec3, d: usize) {
        self.split.retain(|x| x.0 != p);
        self.split.push((p, d as u8));
    }

    fn split_remove(&mut self, p: IVec3) {
        self.split.retain(|x| x.0 != p);
    }
}

/// ItemEntity.lifespan。
const LIFESPAN: u32 = 6000;

/// ConveyorHandler.markEntityAsHandled：这一刻第一次 = true。
static HANDLED: Mutex<(u64, Vec<u32>)> = Mutex::new((u64::MAX, Vec::new()));

fn mark_handled(now: u64, id: u32) -> bool {
    let mut h = HANDLED.lock().unwrap();
    if h.0 != now {
        h.0 = now;
        h.1.clear();
    }
    if h.1.contains(&id) {
        return false;
    }
    h.1.push(id);
    true
}

const TRACK: u64 = 10;

impl Edits<'_> {
    fn conv_v(&self, p: IVec3) -> [i32; 8] {
        self.tech_ref(p).map_or([0; 8], |t| t.v)
    }

    /// 是不是传送带（instanceof IConveyorBlockEntity）。
    pub(crate) fn is_conveyor(&self, p: IVec3) -> bool {
        conv(self.get(p)).is_some()
    }

    /// getConveyorDirection。
    pub fn conveyor_dir(&self, p: IVec3) -> i32 {
        match conv(self.get(p)) {
            Some(Conv::Basic | Conv::Dropper) => self.conv_v(p)[0],
            _ => FLAT,
        }
    }

    /// isActive：红石带有信号就停。
    pub fn conveyor_active(&self, p: IVec3) -> bool {
        match conv(self.get(p)) {
            Some(Conv::Redstone) => self.conv_v(p)[3] == 0,
            Some(_) => true,
            None => false,
        }
    }

    pub fn conveyor_cover(&self, p: IVec3) -> Option<Stack> {
        self.lv.entities.get(&p).and_then(|b| b.items.first().copied().flatten())
    }

    fn covered(&self, p: IVec3) -> bool {
        self.conveyor_cover(p).is_some()
    }

    /// sigTransportDirections。
    pub fn conveyor_outputs(&self, p: IVec3) -> Vec<usize> {
        transport_dirs(self.get(p), self.conv_v(p)[0])
    }

    /// ExtractConveyor.getExtractDirection。
    pub fn extract_dir(&self, p: IVec3) -> usize {
        let f = facing_of(self.get(p));
        match self.conv_v(p)[6] {
            1 => cw(f),
            3 => ccw(f),
            _ => opposite(f),
        }
    }

    /// 分流带这一次往哪边（getOutputFace）。
    fn split_face(&self, p: IVec3) -> usize {
        let f = facing_of(self.get(p));
        if self.conv_v(p)[4] == 0 { ccw(f) } else { cw(f) }
    }

    /// EntityCollisionTracker：最近 10 刻里碰过几个不同的实体。
    fn collided(&self, p: IVec3) -> usize {
        let now = self.lv.time;
        let Some(t) = self.tech_ref(p) else { return 0 };
        let mut ids: Vec<u64> = t.hist.iter().map(|&x| x as u64).filter(|x| now.saturating_sub(x >> 20) <= TRACK + 3 && x >> 20 != now).map(|x| x & 0xF_FFFF).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    }

    fn track(&mut self, p: IVec3, id: u32) {
        let now = self.lv.time;
        let t = self.tech(p);
        t.hist.retain(|&x| now.saturating_sub(x as u64 >> 20) <= TRACK + 3);
        let v = (now << 20 | id as u64 & 0xF_FFFF) as f64;
        if !t.hist.contains(&v) {
            t.hist.push(v);
        }
    }

    /// isBlocked：最近碰过的超过 2 个。
    pub fn conveyor_blocked(&self, p: IVec3) -> bool {
        self.is_conveyor(p) && self.collided(p) > 2
    }

    /// getOutputInventory。
    fn conveyor_out(&self, p: IVec3) -> IVec3 {
        let id = self.get(p);
        if conv(id) == Some(Conv::Vertical) {
            return p + IVec3::Y;
        }
        let d = self.conveyor_dir(p);
        p + vec(facing_of(id)) + IVec3::Y * if d == UPHILL { 1 } else if d == DOWNHILL { -1 } else { 0 }
    }

    /// getNextConveyorCandidates。
    fn conveyor_next(&self, p: IVec3) -> [IVec3; 2] {
        let id = self.get(p);
        match conv(id) {
            Some(Conv::Vertical) => [p + IVec3::Y, p + IVec3::Y + vec(facing_of(id))],
            Some(Conv::Splitter) => {
                let b = p + vec(self.split_face(p));
                [b, b - IVec3::Y]
            }
            _ => {
                let b = self.conveyor_out(p);
                [b, if self.conveyor_dir(p) == DOWNHILL { b + IVec3::Y } else { b - IVec3::Y }]
            }
        }
    }

    /// isOutputBlocked。
    fn output_blocked(&self, p: IVec3) -> bool {
        if conv(self.get(p)) == Some(Conv::Splitter) {
            let o = vec(self.split_face(p));
            return [p + o, p - o].iter().any(|&q| self.conveyor_blocked(q));
        }
        for q in self.conveyor_next(p) {
            if !self.loaded_at(q) {
                return true;
            }
            if self.is_conveyor(q) {
                return self.conveyor_blocked(q);
            }
        }
        false
    }

    /// IConveyorBelt.getDirection（+ 分流带、竖直带的改法）。
    fn conveyor_direction(&self, p: IVec3, e: &mut Body, blocked: bool) -> DVec3 {
        let id = self.get(p);
        let f = facing_of(id);
        if conv(id) == Some(Conv::Vertical) {
            let wall = p + vec(f);
            let d = 0.625 + e.width;
            let to_wall = if axis_z(f) { (wall.z as f64 + 0.5 - e.pos.z).abs() } else { (wall.x as f64 + 0.5 - e.pos.x).abs() };
            if to_wall <= d {
                let base = if e.living { 1.5 } else { 1.15 };
                let dist_y = ((p.y + 1) as f64 + 0.5 - e.pos.y).abs();
                let contact = dist_y < 0.9;
                let (mut vx, mut vy, mut vz) = (e.delta.x, 0.1 * base, e.delta.z);
                if e.delta.y < 0.0 {
                    vy += e.delta.y * 0.9;
                }
                if !e.player {
                    let s = vec(f).as_dvec3();
                    vx = 0.05 * s.x;
                    vz = 0.05 * s.z;
                    if !axis_z(f) {
                        if e.pos.z > p.z as f64 + 0.65 {
                            vz = -0.1 * base;
                        } else if e.pos.z < p.z as f64 + 0.35 {
                            vz = 0.1 * base;
                        }
                    } else if e.pos.x > p.x as f64 + 0.65 {
                        vx = -0.1 * base;
                    } else if e.pos.x < p.x as f64 + 0.35 {
                        vx = 0.1 * base;
                    }
                }
                if contact && !self.is_conveyor(p + IVec3::Y) {
                    vy *= 2.25;
                }
                return DVec3::new(vx, vy, vz);
            }
        }
        let dir = self.conveyor_dir(p);
        let base = 1.15;
        let s = vec(f).as_dvec3();
        let (mut vx, mut vy, mut vz) = (0.1 * base * s.x, e.delta.y, 0.1 * base * s.z);
        if !axis_z(f) {
            if e.pos.z > p.z as f64 + 0.55 {
                vz = -0.1 * base;
            } else if e.pos.z < p.z as f64 + 0.45 {
                vz = 0.1 * base;
            }
        } else if e.pos.x > p.x as f64 + 0.55 {
            vx = -0.1 * base;
        } else if e.pos.x < p.x as f64 + 0.45 {
            vx = 0.1 * base;
        }
        if dir != FLAT {
            let rel = e.pos - p.as_dvec3() - DVec3::new(0.5 + vx, 0.5, 0.5 + vz);
            let off = rel.dot(s);
            let max_pos = off + e.width / 2.0;
            let mut max_h = max_pos + 0.125;
            if dir == DOWNHILL {
                max_h = -max_h;
            }
            if dir == UPHILL {
                if max_h > rel.y || !blocked {
                    vy = 0.17 * base;
                }
            } else {
                vy = signum(max_h - rel.y) * 0.07 * base;
            }
            e.on_ground = false;
        }
        let mut v = DVec3::new(vx, vy, vz);
        // SplitConveyor.getDirection：快到头了往记下的那边拐
        if conv(id) == Some(Conv::Splitter)
            && let Some(r) = e.split_get(p)
        {
            let wall = p + vec(f);
            let dist = if axis_z(f) { (wall.z as f64 + 0.5 - e.pos.z).abs() } else { (wall.x as f64 + 0.5 - e.pos.x).abs() };
            if dist < 1.33 {
                let side = (1.0 + dist).powf(0.1) * 0.2;
                if dist < 0.8 {
                    v = DVec3::new(if axis_z(f) { v.x } else { 0.0 }, v.y, if axis_z(f) { 0.0 } else { v.z });
                }
                let r = vec(r).as_dvec3();
                v += DVec3::new(r.x * side, 0.0, r.z * side);
            }
        }
        v
    }

    /// ItemUtils.tryInsertEntity：掉落物塞进 `inv` 的 `side` 面。
    fn insert_entity(&mut self, inv: IVec3, side: usize, e: &mut Body) {
        let Some(s) = e.stack.filter(|s| s.count > 0) else { return };
        if !self.is_container(inv) && !self.is_conveyor(inv) {
            return;
        }
        let left = self.put_into(inv, side, s);
        e.stack = Some(left.unwrap_or(Stack { count: 0, ..s }));
    }

    /// Entity.checkInsideBlocks → ConveyorBeltBlockEntity.onEntityCollision。
    pub fn conveyor_collide(&mut self, p: IVec3, e: &mut Body) {
        let id = self.get(p);
        if tk(id) == Tk::Chute {
            return self.chute_collide(p, e);
        }
        let Some(k) = conv(id) else { return };
        match k {
            Conv::Splitter => self.split_collide(p, e),
            Conv::Vertical => self.vertical_collide(p, e),
            _ => self.base_collide(p, e),
        }
    }

    /// ConveyorBase.onEntityCollision。
    fn base_collide(&mut self, p: IVec3, e: &mut Body) {
        self.track(p, e.id);
        self.belt_collide(p, e);
        if self.covered(p) && e.stack.is_some() {
            e.pickup_delay = 10;
        }
    }

    /// IConveyorBelt.onEntityCollision。
    fn belt_collide(&mut self, p: IVec3, e: &mut Body) {
        if !self.conveyor_active(p) || !e.alive() {
            return;
        }
        if e.player && (e.shift || e.flying) {
            return;
        }
        let id = self.get(p);
        let f = facing_of(id);
        let dir = self.conveyor_dir(p);
        let limit = if dir == FLAT { 0.25 } else { 1.0 };
        let rel = e.pos.y - p.y as f64;
        if !(rel >= 0.0 && rel < limit) {
            return;
        }
        let handled = !mark_handled(self.lv.time, e.id);
        let blocked = self.output_blocked(p);
        let mut v = self.conveyor_direction(p, e, blocked);
        if e.fall < 3.0 {
            e.fall = 0.0;
        }
        if blocked {
            v = DVec3::new(if handled { e.delta.x } else { 0.0 }, v.y, if handled { e.delta.z } else { 0.0 });
        }
        e.delta = v;
        let next = p + vec(f);
        let dist_x = (next.x as f64 + 0.5 - e.pos.x).abs();
        let dist_z = (next.z as f64 + 0.5 - e.pos.z).abs();
        let contact = if axis_z(f) { dist_z < 0.9 } else { dist_x < 0.9 };
        let up = next + IVec3::Y;
        if contact && dir == UPHILL && !self.sturdy(up, DOWN, world::blocks::Support::Full) {
            let m = 0.4;
            let s = vec(f).as_dvec3();
            e.pos += DVec3::new(m * s.x, m, m * s.z);
        }
        if !contact {
            e.no_magnet = true;
        } else if !self.is_conveyor(next) {
            e.no_magnet = false;
        }
        if e.stack.is_some() && e.tick_count > 1 {
            if !contact {
                if e.age > LIFESPAN - 1200 && !blocked {
                    e.age = LIFESPAN - 1200;
                }
            } else {
                self.handle_insertion(p, e, dir, dist_x, dist_z);
            }
        }
    }

    /// handleInsertion（+ 投放带、分流带的改法）。
    fn handle_insertion(&mut self, p: IVec3, e: &mut Body, dir: i32, dist_x: f64, dist_z: f64) {
        let id = self.get(p);
        let f = facing_of(id);
        match conv(id) {
            Some(Conv::Dropper) if self.conv_v(p)[3] == 0 => {
                let down = p - IVec3::Y;
                let contact = (if axis_z(f) { p.z as f64 + 0.5 - e.pos.z } else { p.x as f64 + 0.5 - e.pos.x }).abs() < 0.2;
                let conv_below = self.is_conveyor(down);
                if contact && !conv_below {
                    self.insert_entity(down, UP, e);
                }
                if e.alive() && contact && self.drop_space(down) {
                    e.delta = DVec3::new(0.0, e.delta.y, 0.0);
                    e.pos = DVec3::new(p.x as f64 + 0.5, p.y as f64 - 0.5, p.z as f64 + 0.5);
                    if !conv_below {
                        e.no_magnet = false;
                    }
                    return;
                }
            }
            Some(Conv::Splitter) => {
                if let Some(r) = e.split_get(p) {
                    let next = p + vec(r);
                    let dist = if axis_z(r) { (next.z as f64 + 0.5 - e.pos.z).abs() } else { (next.x as f64 + 0.5 - e.pos.x).abs() };
                    if dist < 0.7 && self.is_container(next) && !self.is_conveyor(next) {
                        self.insert_entity(next, opposite(r), e);
                    }
                }
                return;
            }
            _ => {}
        }
        let _ = dir;
        let inv = self.conveyor_out(p);
        let contact = if axis_z(f) { dist_z < 0.7 } else { dist_x < 0.7 };
        if contact && !self.is_conveyor(inv) {
            self.insert_entity(inv, opposite(f), e);
        }
    }

    /// DropConveyor.isEmptySpace：下面是传送带，或者没有物品口、中间那块（0.25..0.75，高 0.75..1）没被挡。
    fn drop_space(&self, q: IVec3) -> bool {
        if self.is_conveyor(q) {
            return true;
        }
        if self.is_container(q) {
            return false;
        }
        let s = self.get(q);
        !reg().collision(s).iter().any(|b| b[0] < 0.75 && b[3] > 0.25 && b[1] < 1.0 && b[4] > 0.75 && b[2] < 0.75 && b[5] > 0.25)
    }

    /// SplitConveyor.onEntityCollision。
    fn split_collide(&mut self, p: IVec3, e: &mut Body) {
        if !self.conveyor_active(p) {
            return;
        }
        let mut redirect = None;
        if e.alive() {
            if let Some(r) = e.split_get(p) {
                redirect = Some(r);
            } else {
                let r = self.split_face(p);
                redirect = Some(r);
                e.split_set(p, r);
                let next = p + vec(opposite(r));
                if self.loaded_at(next) {
                    let flip = !self.is_conveyor(next) || facing_of(self.get(next)) != r;
                    if flip {
                        let t = self.tech(p);
                        t.v[4] ^= 1;
                    }
                }
            }
        }
        self.base_collide(p, e);
        if let Some(r) = redirect {
            let next = p + vec(r);
            let dist = if axis_z(r) { (next.z as f64 + 0.5 - e.pos.z).abs() } else { (next.x as f64 + 0.5 - e.pos.x).abs() };
            if dist < 0.4 {
                e.split_remove(p);
            }
        }
    }

    /// VerticalConveyor.onEntityCollision。
    fn vertical_collide(&mut self, p: IVec3, e: &mut Body) {
        self.track(p, e.id);
        if !self.conveyor_active(p) || !e.alive() || e.player && e.shift {
            return;
        }
        let f = facing_of(self.get(p));
        let wall = p + vec(f);
        let d = 0.625 + e.width;
        let to_wall = if axis_z(f) { (wall.z as f64 + 0.5 - e.pos.z).abs() } else { (wall.x as f64 + 0.5 - e.pos.x).abs() };
        if to_wall > d {
            return self.belt_collide(p, e);
        }
        let blocked = self.output_blocked(p);
        let dist_y = ((p.y + 1) as f64 + 0.5 - e.pos.y).abs();
        let contact = dist_y < 0.9;
        e.on_ground = false;
        if e.fall < 3.0 {
            e.fall = 0.0;
        } else {
            e.fall *= 0.9;
        }
        let mut v = self.conveyor_direction(p, e, blocked);
        let handled = !mark_handled(self.lv.time, e.id);
        if blocked && e.pos.y >= p.y as f64 + 0.25 {
            let my = if e.pos.y < e.old_y { e.old_y - e.pos.y } else { e.delta.y };
            v = if handled { DVec3::new(v.x, my, v.z) } else { DVec3::new(0.0, my, 0.0) };
        }
        e.delta = v;
        let top = p + IVec3::Y;
        if !contact {
            e.no_magnet = true;
        } else if !self.is_conveyor(top) && (self.get(top) != world::AIR || !self.is_conveyor(top + vec(f))) {
            e.no_magnet = false;
        }
        if e.stack.is_some() {
            if !contact {
                if e.age > LIFESPAN - 1200 {
                    e.age = LIFESPAN - 1200;
                }
            } else if !self.is_conveyor(top) {
                self.insert_entity(top, DOWN, e);
            }
        }
        if self.covered(p) && e.stack.is_some() {
            e.pickup_delay = 10;
        }
    }

    // ---------------- 方块那边 ----------------

    /// ConveyorInventoryHandler.insertItem：没堵就在带子正中间放一个掉落物。
    pub(crate) fn conveyor_insert(&mut self, p: IVec3, s: Stack) -> Option<Stack> {
        if self.conveyor_blocked(p) {
            return Some(s);
        }
        self.lv.events.push(Event::Throw { pos: p.as_dvec3() + DVec3::new(0.5, 0.1875, 0.5), vel: DVec3::ZERO, stack: s });
        None
    }

    /// 红石：有没有信号（isRSPowered：六面任一）。
    pub fn conveyor_neighbor(&mut self, p: IVec3) {
        let on = self.powered(p) as i32;
        if self.conv_v(p)[3] != on {
            self.tech(p).v[3] = on;
            self.lv.mark(p);
        }
    }

    /// ConveyorBlock.onIEBlockPlacedBy：带着盖板；前面那格上面有传送带、上面空着就变上坡。
    pub(crate) fn conveyor_placed(&mut self, p: IVec3, item: Stack) {
        if let Some(super::ItemData::Cover(c)) = super::item_data(item.tag)
            && let Some(s) = Stack::named(c, 1)
        {
            let be = self.entity(p);
            be.items = vec![Some(s)];
        }
        self.conveyor_neighbor(p);
        let f = facing_of(self.get(p));
        let front = p + vec(f);
        let front_ok = !self.is_conveyor(front) || facing_of(self.get(front)) == opposite(f);
        let up = front + IVec3::Y;
        if matches!(conv(self.get(p)), Some(Conv::Basic | Conv::Dropper))
            && front_ok
            && self.is_conveyor(up)
            && facing_of(self.get(up)) != opposite(f)
            && self.get(p + IVec3::Y) == world::AIR
        {
            self.tech(p).v[0] = UPHILL;
        }
        if conv(self.get(p)) == Some(Conv::Extract) {
            self.tech(p).v[4] = -1;
        }
        self.chutes_around(p);
    }

    /// 打掉：带着盖板（ConveyorCoverLootFunction）。
    pub(crate) fn conveyor_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let s = Stack::named(reg().block(id).name, 1)?;
        let cover = self.lv.entities.get_mut(&p).and_then(|b| b.items.first_mut()?.take());
        Some(vec![match cover {
            Some(c) => Stack { tag: super::data_tag(&super::ItemData::Cover(c.name().to_string())), ..s },
            None => s,
        }])
    }

    /// 能当盖板的方块（validCoveyorCovers：铝 / 钢脚手架、防腐木脚手架、玻璃）。
    fn cover_ok(&self, s: &Stack) -> bool {
        let n = s.name();
        n == "treated_scaffold"
            || n.starts_with("alu_scaffolding")
            || n.starts_with("steel_scaffolding")
            || n == "glass"
            || n.ends_with("_stained_glass")
            || n == "tinted_glass"
    }

    /// ConveyorBeltBlockEntity.interact：染料染色；盖板（空手潜行拆下）；红石带锤子潜行换面板边；抽取带锤子潜行换抽的方向、螺丝刀换一次抽几个。
    pub(crate) fn conveyor_use(&mut self, p: IVec3, h: &mut crate::uses::Hand) -> bool {
        let id = self.get(p);
        let Some(k) = conv(id) else { return false };
        let held = *h.held;
        let name = held.map_or("", |s| s.name());
        if let Some(c) = name.strip_suffix("_dye").and_then(|c| crate::uses::DYES.iter().position(|d| *d == c)) {
            let t = self.tech(p);
            if t.v[1] == c as i32 + 1 {
                return false;
            }
            t.v[1] = c as i32 + 1;
            self.lv.mark(p);
            return true;
        }
        // handleCoverInteraction
        if held.is_none() && h.shift && self.covered(p) {
            if let Some(c) = self.entity(p).items.first_mut().and_then(|x| x.take()) {
                h.give.push(c);
            }
            self.lv.mark(p);
            return true;
        }
        if let Some(s) = held
            && !h.shift
            && self.cover_ok(&s)
            && self.conveyor_cover(p).is_none_or(|c| c.id != s.id)
        {
            if let Some(old) = self.conveyor_cover(p) {
                h.give.push(old);
            }
            self.entity(p).items = vec![Some(Stack { count: 1, ..s })];
            if !h.creative {
                h.spend();
            }
            self.lv.mark(p);
            return true;
        }
        match k {
            Conv::Redstone if name == "hammer" && h.shift => {
                self.tech(p).v[4] ^= 1;
                self.lv.mark(p);
                true
            }
            Conv::Extract if name == "hammer" && h.shift => {
                // Rotation 顺序：NONE、CLOCKWISE_90、CLOCKWISE_180、COUNTERCLOCKWISE_90，跳过 NONE
                let t = self.tech(p);
                let cur = if t.v[6] == 0 { 2 } else { t.v[6] };
                t.v[6] = if cur >= 3 { 1 } else { cur + 1 };
                self.lv.mark(p);
                true
            }
            Conv::Extract if name == "screwdriver" => {
                let t = self.tech(p);
                t.v[5] = (t.v[5] + 1) % EXTRACTION_SIZE.len() as i32;
                let n = EXTRACTION_SIZE[t.v[5] as usize];
                h.say = Some(("chat.immersiveengineering.info.conveyor.stacksize", vec![crate::uses::Arg::Num(n)]));
                true
            }
            _ => false,
        }
    }

    /// 锤子（hammerUseSide）：潜行换平 / 上坡 / 下坡；不潜行就转（canHammerRotate = !潜行）。
    pub(crate) fn conveyor_hammer(&mut self, p: IVec3, shift: bool) -> Option<bool> {
        let k = conv(self.get(p))?;
        if !shift {
            return None;
        }
        if !matches!(k, Conv::Basic | Conv::Dropper) {
            return Some(false);
        }
        let t = self.tech(p);
        t.v[0] = (t.v[0] + 1) % 3;
        self.lv.mark(p);
        self.chutes_around(p);
        Some(true)
    }

    /// ExtractConveyor.tickServer：没信号、冷却好了，从背后（可转）的容器里抽一摞出来放在带上。
    pub(crate) fn conveyor_tick(&mut self, p: IVec3) -> bool {
        if conv(self.get(p)) != Some(Conv::Extract) {
            return false;
        }
        let v = self.conv_v(p);
        let mut cool = v[4];
        if cool > 0 {
            cool -= 1;
            self.tech(p).v[4] = cool;
        }
        if v[3] == 0 && cool <= 0 {
            let d = self.extract_dir(p);
            let q = p + vec(d);
            if self.get(q) != world::AIR && self.is_container(q) {
                let n = EXTRACTION_SIZE[v[5].clamp(0, 4) as usize];
                if let Some(s) = self.take_from(q, opposite(d), n as u8) {
                    self.lv.events.push(Event::Throw { pos: p.as_dvec3() + DVec3::new(0.5, 0.1875, 0.5), vel: DVec3::ZERO, stack: s });
                    self.tech(p).v[4] = 20;
                }
            }
        }
        true
    }

    /// IItemHandler.extractItem：从 `q` 的 `side` 面第一个有东西的格子拿最多 `n` 个。
    fn take_from(&mut self, q: IVec3, side: usize, n: u8) -> Option<Stack> {
        for (c, i) in self.ports(q, side) {
            let Some(s) = self.entity(c).items[i] else { continue };
            if kind(self.get(c)) == Kind::Furnace && i == 1 && !matches!(s.name(), "bucket" | "water_bucket") {
                continue;
            }
            let k = n.min(s.count);
            self.entity(c).items[i] = s.with(s.count - k);
            self.inventory_changed(c);
            return Some(Stack { count: k, ..s });
        }
        None
    }

    // ---------------- 溜槽（ChuteBlockEntity）----------------

    /// ChuteBlockEntity.isInwardConveyor：这面有往里送的传送带 / 斜着朝这边的溜槽。
    fn chute_inward(&self, p: IVec3, f: usize) -> bool {
        let q = p + vec(f);
        let id = self.get(q);
        if conv(id).is_some() {
            let mut inp = false;
            for f2 in self.conveyor_outputs(q) {
                if f == opposite(f2) {
                    inp = true;
                } else if f2 == UP {
                    inp = false;
                    break;
                }
            }
            if inp {
                return true;
            }
        } else if tk(id) == Tk::Chute {
            return on(id, "diagonal") && facing_of(id) == opposite(f);
        }
        let d = q - IVec3::Y;
        if conv(self.get(d)).is_some() {
            let mut b = 0;
            for f2 in self.conveyor_outputs(d) {
                if f == opposite(f2) || f2 == UP {
                    b += 1;
                }
                if b == 2 {
                    return true;
                }
            }
        }
        false
    }

    /// 四面墙（ChuteCallbacks 的 solidWalls，做成方块属性）跟着邻居重算。
    pub(crate) fn chute_walls(&mut self, p: IVec3) {
        let mut id = self.get(p);
        if tk(id) != Tk::Chute {
            return;
        }
        for (f, n) in [(N, "north"), (S, "south"), (W, "west"), (E, "east")] {
            id = withb(id, n, !self.chute_inward(p, f));
        }
        if id != self.get(p) {
            self.set(p, id);
        }
    }

    /// 改了传送带（坡）以后旁边的溜槽重算墙。
    pub(crate) fn chutes_around(&mut self, p: IVec3) {
        for d in [N, S, W, E] {
            for q in [p + vec(d), p + vec(d) + IVec3::Y] {
                self.chute_walls(q);
            }
        }
    }

    /// 锤子潜行：直 / 斜。
    pub(crate) fn chute_hammer(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        self.set(p, withb(id, "diagonal", !on(id, "diagonal")));
        for d in [N, S, W, E] {
            self.chute_walls(p + vec(d));
        }
        true
    }

    /// ChuteInventoryHandler.insertItem：照单全收，在中间放一个掉落物。
    pub(crate) fn chute_insert(&mut self, p: IVec3, s: Stack) {
        self.lv.events.push(Event::Throw { pos: p.as_dvec3() + DVec3::new(0.5, 0.5, 0.5), vel: DVec3::ZERO, stack: s });
    }

    /// isValidTargetInventory：不往溜槽、没盖的传送带里塞。
    fn chute_target_ok(&self, q: IVec3) -> bool {
        let id = self.get(q);
        if id == world::AIR || tk(id) == Tk::Chute {
            return false;
        }
        if conv(id).is_some() {
            return self.covered(q);
        }
        self.is_container(q)
    }

    /// ChuteBlockEntity.onEntityCollision。
    fn chute_collide(&mut self, p: IVec3, e: &mut Body) {
        let id = self.get(p);
        let f = facing_of(id);
        let diag = on(id, "diagonal");
        let r = e.pos - p.as_dvec3();
        let contact = if !diag {
            r.y <= 0.125
        } else {
            match f {
                N => r.z <= 0.125,
                S => r.z >= 0.875,
                W => r.x <= 0.125,
                _ => r.x >= 0.875,
            }
        };
        if diag && r.y <= 0.625 {
            let target = p + vec(f);
            let t = self.get(target);
            if tk(t) == Tk::Chute && on(t, "diagonal") {
                return;
            }
            let now = self.lv.time;
            let (prevent, glitched) = (e.chute.0 == Some(p) && now.saturating_sub(e.chute.1) < 20, now.saturating_sub(e.chute.2) < 1200 && e.chute.2 > 0);
            if e.width <= 0.75 && e.height <= 0.75 {
                let my = if e.delta.y == 0.0 { 0.015 } else { e.delta.y };
                let s = vec(f).as_dvec3();
                e.delta = DVec3::new(s.x, my, s.z);
            } else {
                if reg().state(t).flag(world::blocks::flag::SUFFOCATING) {
                    return;
                }
                if !glitched {
                    let py = if e.height > 1.0 { p.y as f64 + 0.125 } else { e.pos.y };
                    let to = DVec3::new(target.x as f64 + 0.5, py, target.z as f64 + 0.5);
                    let half = e.width / 2.0;
                    let bb = crate::collide::Aabb::new(to - DVec3::new(half, 0.0, half), to + DVec3::new(half, e.height, half)).deflate(1e-7);
                    if self.box_in_wall(&bb) {
                        e.chute.2 = now;
                    } else {
                        e.pos = to;
                    }
                }
            }
            if !contact && !prevent && !glitched {
                let pitch_r = self.float();
                let vol_r = self.float();
                self.lv.events.push(Event::Sound { pos: e.pos, name: "ie.chute".into(), volume: 0.6 + 0.4 * vol_r, pitch: 0.5 + 0.5 * pitch_r });
                e.chute.0 = Some(p);
                e.chute.1 = now;
            }
        }
        if e.stack.is_some() {
            e.pickup_delay = 10;
            if !contact {
                if e.age > LIFESPAN - 1200 {
                    e.age = LIFESPAN - 1200;
                }
            } else {
                let inv = if diag { p + vec(f) } else { p - IVec3::Y };
                let from = if diag { opposite(f) } else { UP };
                if self.chute_target_ok(inv) {
                    self.insert_entity(inv, from, e);
                }
            }
        }
    }

    /// Entity.isInWall 的粗略版：碰箱压进会憋气的方块。
    fn box_in_wall(&self, bb: &crate::collide::Aabb) -> bool {
        let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let q = IVec3::new(x, y, z);
                    let id = self.get(q);
                    if !reg().state(id).flag(world::blocks::flag::SUFFOCATING) {
                        continue;
                    }
                    if reg().collision(id).iter().any(|b| crate::collide::Aabb::new(q.as_dvec3() + DVec3::new(b[0] as f64, b[1] as f64, b[2] as f64), q.as_dvec3() + DVec3::new(b[3] as f64, b[4] as f64, b[5] as f64)).intersects(bb)) {
                        return true;
                    }
                }
            }
        }
        false
    }
}
