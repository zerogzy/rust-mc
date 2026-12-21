//! 灯：提灯（LanternBlock）、笼灯（CagelampBlock）、电灯（ElectricLanternBlockEntity）、探照灯（FloodlightBlockEntity）。
//!
//! 提灯 / 笼灯的亮度在方块属性 int_16，笼灯 active / inverted 也是属性；发光等级由导出数据按状态给。
//! 电灯：v0 = 存的电（最多 10，每刻用 1），有电就 active（亮 15）。
//! 探照灯：tech.energy = 存的电（80，每刻 5；从灭到亮要 50）；v0 红石反过来、v1 灯头朝向（原版 facing：水平方向或上下）、
//! v2 rotX / 11.25、v3 rotY / 11.25、v4 开关冷却、v5 转头冷却；ext = 放下的假光源坐标（三个一组）。
//! 假光源（fake_light）：空气一样的发光方块；探照灯亮时沿 13 条光线每隔 3 格放一个。

use super::{Tk, tk};
use crate::place::{DOWN, E, Edits, N, S, UP, W, vec};
use glam::{DMat4, DVec3, IVec3};
use std::collections::HashMap;
use world::AIR;
use world::blocks::{opposite, reg};

pub const LANTERN_DRAW: i32 = 1;
pub const LANTERN_MAX: i32 = 10;
pub const FLOOD_DRAW: i64 = 5;
pub const FLOOD_MAX: i64 = 80;
const STEP: f64 = 11.25;
const RANGE: i32 = 32;

/// 探照灯还没放 / 拆完的假光源（lightsToBePlaced / lightsToBeRemoved）、要不要重算（shouldUpdate，开档后第一刻算一次）。不存档。
#[derive(Default)]
pub struct Pending {
    pub place: Vec<IVec3>,
    pub remove: Vec<IVec3>,
    pub checked: bool,
}

pub type FloodPending = HashMap<IVec3, Pending>;

fn axis(d: usize) -> usize {
    d / 2
}

/// Direction.getAxisDirection().getStep()
fn sign(d: usize) -> f64 {
    if matches!(d, E | UP | S) { 1.0 } else { -1.0 }
}

pub fn is_fake(id: world::BlockId) -> bool {
    tk(id) == Tk::FakeLight
}

/// Math.round
fn jround(x: f64) -> i32 {
    (x + 0.5).floor() as i32
}

impl Edits<'_> {
    // ---------------- 提灯、笼灯 ----------------

    /// 螺丝刀：提灯换亮度；笼灯潜行 = 反过来红石，不潜行 = 换亮度。
    pub(crate) fn light_screwdriver(&mut self, p: IVec3, shift: bool) -> bool {
        let id = self.get(p);
        match tk(id) {
            Tk::Lantern => self.cycle_level(p, id),
            Tk::Cagelamp if shift => {
                let inv = !crate::place::on(id, "inverted");
                let s = crate::place::withb(id, "inverted", inv);
                self.set(p, s);
                self.cagelamp_update(p);
            }
            Tk::Cagelamp => self.cycle_level(p, id),
            _ => return false,
        }
        true
    }

    /// 测试用：螺丝刀点灯。
    pub fn light_screwdriver_pub(&mut self, p: IVec3, shift: bool) -> bool {
        self.light_screwdriver(p, shift)
    }

    fn cycle_level(&mut self, p: IVec3, id: world::BlockId) {
        let n = (crate::place::num(id, "int_16") + 1) % 16;
        self.set(p, crate::place::with(id, "int_16", &n.to_string()));
    }

    /// updateActiveState：有红石 ^ 反过来 = 亮；变了响铜灯泡的声音。
    pub(crate) fn cagelamp_update(&mut self, p: IVec3) {
        let id = self.get(p);
        let active = self.powered(p) ^ crate::place::on(id, "inverted");
        if active != crate::place::on(id, "active") {
            self.lv.sound(p, if active { "block.copper_bulb.turn_on" } else { "block.copper_bulb.turn_off" }, 1.0, 1.0);
            self.set(p, crate::place::withb(id, "active", active));
        }
    }

    // ---------------- 电灯 ----------------

    pub(crate) fn elantern_tick(&mut self, p: IVec3) {
        let id = self.get(p);
        let was = crate::place::on(id, "active");
        let t = self.tech(p);
        let now = if t.v[0] >= LANTERN_DRAW {
            t.v[0] -= LANTERN_DRAW;
            true
        } else {
            false
        };
        if now != was {
            self.set(p, crate::place::withb(id, "active", now));
        }
    }

    /// 锤子：上下翻过来，线头跟着挪。
    pub(crate) fn elantern_hammer(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        let f = crate::place::facing_of(id);
        self.set(p, crate::place::with(id, "facing", world::blocks::DIR_NAMES[opposite(f)]));
        self.refresh_offsets(p);
        true
    }

    /// 电网送来的（getRequestedEnergy / insertEnergy）。
    pub(crate) fn light_requested(&mut self, p: IVec3) -> i32 {
        match tk(self.get(p)) {
            Tk::ELantern => LANTERN_MAX - self.tech(p).v[0],
            Tk::Floodlight => (FLOOD_MAX - self.tech(p).energy).max(0) as i32,
            Tk::RazorWire => super::razor::REQUESTED,
            _ => 0,
        }
    }

    pub(crate) fn light_insert(&mut self, p: IVec3, amount: i32) {
        match tk(self.get(p)) {
            Tk::ELantern => self.tech(p).v[0] += amount,
            Tk::Floodlight => self.tech(p).energy += amount as i64,
            Tk::RazorWire => self.razor_insert(p, amount),
            _ => {}
        }
    }

    /// 线头位置（getConnectionOffset，看另一头在哪边）。
    pub(crate) fn light_offset(&self, p: IVec3, other: IVec3) -> DVec3 {
        let id = self.get(p);
        let f = crate::place::facing_of(id);
        let d = other - p;
        match tk(id) {
            Tk::ELantern => {
                let y = if f == UP { 0.9375 } else { 0.0625 };
                if d.x.abs() >= d.z.abs() {
                    DVec3::new(if d.x < 0 { 0.25 } else if d.x > 0 { 0.75 } else { 0.5 }, y, 0.5)
                } else {
                    DVec3::new(0.5, y, if d.z < 0 { 0.25 } else if d.z > 0 { 0.75 } else { 0.5 })
                }
            }
            Tk::Floodlight => {
                let pick = |v: i32| if v >= 0 { 0.9375 } else { 0.0625 };
                match axis(f) {
                    1 => DVec3::new(
                        if d.x.abs() >= d.z.abs() { pick(d.x) } else { 0.5 },
                        if f == DOWN { 0.9375 } else { 0.0625 },
                        if d.z.abs() > d.x.abs() { pick(d.z) } else { 0.5 },
                    ),
                    2 => DVec3::new(
                        if d.x.abs() >= d.y.abs() { pick(d.x) } else { 0.5 },
                        if d.y.abs() > d.x.abs() { pick(d.y) } else { 0.5 },
                        if f == N { 0.9375 } else { 0.0625 },
                    ),
                    _ => DVec3::new(
                        if f == W { 0.9375 } else { 0.0625 },
                        if d.y.abs() >= d.z.abs() { pick(d.y) } else { 0.5 },
                        if d.z.abs() > d.y.abs() { pick(d.z) } else { 0.5 },
                    ),
                }
            }
            _ => DVec3::splat(0.5),
        }
    }

    // ---------------- 探照灯 ----------------

    fn fv(&mut self, p: IVec3) -> &mut [i32; 8] {
        &mut self.tech(p).v
    }

    /// onDirectionalPlacement：灯头朝看的水平方向；正对着贴的那面就看上下（低头 = 下）。
    pub(crate) fn floodlight_placed(&mut self, p: IVec3, side: usize, yaw: f32, pitch: f32) {
        let mut f = crate::place::from_yaw(yaw);
        if f == opposite(side) {
            f = if pitch > 0.0 { DOWN } else { UP };
        }
        self.fv(p)[1] = f as i32 + 1;
    }

    /// 原版 facing（灯头水平朝向）。
    pub fn floodlight_head(&self, p: IVec3) -> (usize, f32, f32) {
        let v = self.tech_ref(p).map_or([0; 8], |t| t.v);
        // v1 = 朝向 + 1；0 = 原版默认的北
        let f = if v[1] == 0 { N } else { (v[1] - 1).clamp(0, 5) as usize };
        (f, v[2] as f32 * STEP as f32, v[3] as f32 * STEP as f32)
    }

    /// hammerUseSide：点和朝向同轴的面 = 左右转（rotY），别的面 = 上下转（rotX）；潜行反过来。
    pub(crate) fn floodlight_hammer(&mut self, p: IVec3, side: usize, shift: bool) -> bool {
        let f = crate::place::facing_of(self.get(p));
        let active = crate::place::on(self.get(p), "active");
        let v = self.fv(p);
        if v[5] > 0 && active {
            return true;
        }
        if axis(side) == axis(f) {
            v[3] = (v[3] + if shift { -1 } else { 1 }) % 32;
        } else {
            v[2] = (v[2] + if shift { -1 } else { 1 }).clamp(-1, 17);
        }
        if active {
            v[5] = 20;
            self.lv.flood.entry(p).or_default().checked = false;
        }
        self.lv.mark(p);
        true
    }

    /// 螺丝刀：红石反过来。
    pub(crate) fn floodlight_screwdriver(&mut self, p: IVec3, say: &mut Option<(&'static str, Vec<crate::uses::Arg>)>) -> bool {
        let v = self.fv(p);
        v[0] ^= 1;
        *say = Some((if v[0] != 0 { "chat.immersiveengineering.info.rsControl.invertedOn" } else { "chat.immersiveengineering.info.rsControl.invertedOff" }, Vec::new()));
        self.lv.mark(p);
        true
    }

    fn fake_list(&self, p: IVec3) -> Vec<IVec3> {
        let e = self.tech_ref(p).map_or(&[][..], |t| &t.ext[..]);
        e.chunks_exact(3).map(|c| IVec3::new(c[0], c[1], c[2])).collect()
    }

    fn set_fake_list(&mut self, p: IVec3, l: &[IVec3]) {
        self.tech(p).ext = l.iter().flat_map(|q| [q.x, q.y, q.z]).collect();
    }

    pub(crate) fn floodlight_tick(&mut self, p: IVec3) {
        let id = self.get(p);
        let time = self.lv.time;
        if self.fv(p)[5] > 0 {
            self.fv(p)[5] -= 1;
        }
        let before = crate::place::on(id, "active");
        // shouldUpdate：开档 / 刚放下 / 转了头
        if !self.lv.flood.get(&p).is_some_and(|x| x.checked) {
            let e = self.lv.flood.entry(p).or_default();
            e.place.clear();
            e.checked = true;
            self.update_fake_lights(p, true, before);
        }
        let enabled = self.powered(p) ^ (self.fv(p)[0] != 0);
        let t = self.tech(p);
        let need = if before { FLOOD_DRAW } else { FLOOD_DRAW * 10 };
        let mut now = before;
        if t.energy >= need && enabled && t.v[4] <= 0 {
            t.energy -= FLOOD_DRAW;
            now = true;
        } else if before {
            now = false;
            t.v[4] = 20;
        }
        t.v[4] -= 1;
        if now != before {
            self.set(p, crate::place::withb(id, "active", now));
        }
        let h = ((p.x ^ p.z) & 511) as u64;
        if now != before || time % 512 == h {
            self.update_fake_lights(p, true, now);
        }
        let pend = self.lv.flood.entry(p).or_default();
        if !now {
            pend.place.clear();
        }
        if (pend.place.is_empty() && pend.remove.is_empty()) || time % 8 != ((p.x ^ p.z) & 7) as u64 {
            return;
        }
        let mut pend = std::mem::take(self.lv.flood.get_mut(&p).unwrap());
        let mut list = self.fake_list(p);
        let mut timeout = 0;
        let cap = 16.max(32 - pend.remove.len() as i32);
        let fake = reg().default_of("fake_light").unwrap_or(AIR);
        let mut placed = 0;
        for &cc in &pend.place {
            timeout += 1;
            if timeout > cap {
                break;
            }
            placed += 1;
            let here = self.get(cc);
            if here == AIR || is_fake(here) {
                if here == AIR {
                    self.set(cc, fake);
                }
                if !list.contains(&cc) {
                    list.push(cc);
                }
            }
        }
        pend.place.drain(..placed);
        let mut removed = 0;
        for &cc in &pend.remove {
            timeout += 1;
            if timeout > 32 {
                break;
            }
            removed += 1;
            if is_fake(self.get(cc)) {
                self.set(cc, AIR);
            }
        }
        pend.remove.drain(..removed);
        list.retain(|q| is_fake(self.get(*q)));
        self.set_fake_list(p, &list);
        *self.lv.flood.get_mut(&p).unwrap() = pend;
    }

    /// updateFakeLights
    fn update_fake_lights(&mut self, p: IVec3, delete_old: bool, gen_new: bool) {
        let mut list = self.fake_list(p);
        let mut temp_remove: Vec<IVec3> = Vec::new();
        list.retain(|&cc| {
            if is_fake(self.get(cc)) {
                if delete_old {
                    temp_remove.push(cc);
                }
                true
            } else {
                false
            }
        });
        self.set_fake_list(p, &list);
        if gen_new {
            let side = crate::place::facing_of(self.get(p));
            let (facing, rot_x, rot_y) = self.floodlight_head(p);
            let mut angle: f64 = match facing {
                N => 180.0,
                E => 90.0,
                W => -90.0,
                _ => 0.0,
            };
            let mut m = DMat4::IDENTITY;
            let rot = |m: &mut DMat4, a: f64, x: f64, y: f64, z: f64| *m *= DMat4::from_axis_angle(DVec3::new(x, y, z), a);
            if side == DOWN {
                m *= DMat4::from_scale(DVec3::new(1.0, -1.0, 1.0));
            } else if side != UP {
                angle = match facing {
                    DOWN => 180.0,
                    N => -90.0,
                    S => 90.0,
                    _ => angle,
                };
                if axis(side) == 0 {
                    rot(&mut m, std::f64::consts::FRAC_PI_2, -1.0, 0.0, 0.0);
                    rot(&mut m, std::f64::consts::FRAC_PI_2, 0.0, 0.0, -sign(side));
                } else {
                    rot(&mut m, std::f64::consts::FRAC_PI_2, -1.0, 0.0, 0.0);
                    if side == S {
                        rot(&mut m, std::f64::consts::PI, 0.0, 0.0, 1.0);
                        if axis(facing) == 0 {
                            angle = -angle;
                        }
                    }
                }
            }
            use std::f64::consts::PI;
            let ay = (angle + rot_y as f64).to_radians();
            let ax = (rot_x as f64).to_radians();
            rot(&mut m, ay, 0.0, 1.0, 0.0);
            rot(&mut m, -ax, 1.0, 0.0, 0.0);
            let z = DVec3::Z;
            let mut rays = [z; 13];
            let ap = |m: &DMat4| m.transform_vector3(z);
            rays[0] = ap(&m);
            rot(&mut m, PI / 8.0, 0.0, 1.0, 0.0);
            rays[1] = ap(&m);
            rot(&mut m, -PI / 16.0, 0.0, 1.0, 0.0);
            rays[5] = ap(&m);
            rot(&mut m, -PI / 8.0, 0.0, 1.0, 0.0);
            rays[6] = ap(&m);
            rot(&mut m, -PI / 16.0, 0.0, 1.0, 0.0);
            rays[2] = ap(&m);
            rot(&mut m, PI / 8.0, 0.0, 1.0, 0.0);
            rot(&mut m, PI / 8.0, 1.0, 0.0, 0.0);
            rays[3] = ap(&m);
            rot(&mut m, -PI / 16.0, 1.0, 0.0, 0.0);
            rays[7] = ap(&m);
            rot(&mut m, -PI / 8.0, 1.0, 0.0, 0.0);
            rays[8] = ap(&m);
            rot(&mut m, -PI / 16.0, 1.0, 0.0, 0.0);
            rays[4] = ap(&m);
            rot(&mut m, PI / 8.0, 1.0, 0.0, 0.0);
            rot(&mut m, PI / 16.0, 1.0, 0.0, 0.0);
            rot(&mut m, PI / 16.0, 0.0, 1.0, 0.0);
            rays[9] = ap(&m);
            rot(&mut m, -PI / 8.0, 0.0, 1.0, 0.0);
            rays[10] = ap(&m);
            rot(&mut m, -PI / 8.0, 1.0, 0.0, 0.0);
            rays[11] = ap(&m);
            rot(&mut m, PI / 8.0, 0.0, 1.0, 0.0);
            rays[12] = ap(&m);
            for (k, r) in rays.iter().enumerate() {
                let offset = if k == 0 { 0 } else if k < 4 { 3 } else { 1 };
                self.light_along(p, *r, offset, &mut temp_remove);
            }
        }
        let pend = self.lv.flood.entry(p).or_default();
        for q in temp_remove {
            if !pend.remove.contains(&q) {
                pend.remove.push(q);
            }
        }
    }

    /// placeLightAlongVector：照到挡住的方块为止，每隔 3 格一个空位放假光源。
    fn light_along(&mut self, p: IVec3, v: DVec3, offset: i32, check: &mut Vec<IVec3>) {
        let light = p.as_dvec3() + DVec3::new(0.5, 0.75, 0.5);
        let max = match self.first_hit(p, light + v, light + v * RANGE as f64) {
            Some(h) => (h.as_dvec3() + DVec3::new(0.5, 0.75, 0.5)).distance_squared(light),
            None => (RANGE * RANGE) as f64,
        };
        let mut i = 1 + offset;
        while i <= RANGE {
            let t = p + IVec3::new(jround(v.x * i as f64), jround(v.y * i as f64), jround(v.z * i as f64));
            let dist = (v * i as f64).length_squared();
            if dist > max {
                break;
            }
            let here = self.get(t);
            if t != p && (0..world::WORLD_HEIGHT).contains(&t.y) && (here == AIR || is_fake(here)) {
                if let Some(k) = check.iter().position(|&q| q == t) {
                    check.swap_remove(k);
                } else {
                    let pend = self.lv.flood.entry(p).or_default();
                    if !pend.place.contains(&t) {
                        pend.place.push(t);
                    }
                }
                i += 2;
            }
            i += 1;
        }
    }

    /// Utils.rayTraceForFirst：线段穿过的第一个有碰撞箱的方块（不算自己）。
    fn first_hit(&self, me: IVec3, a: DVec3, b: DVec3) -> Option<IVec3> {
        let d = b - a;
        let n = (d.length() * 4.0).ceil() as i32;
        let mut seen = std::collections::HashSet::new();
        for k in 0..=n {
            let c = (a + d * (k as f64 / n.max(1) as f64)).floor().as_ivec3();
            for q in [c] {
                if q == me || !seen.insert(q) {
                    continue;
                }
                let id = self.get(q);
                if id == AIR || is_fake(id) {
                    continue;
                }
                let (la, lb) = (a - q.as_dvec3(), b - q.as_dvec3());
                let hit = reg().collision(id).iter().any(|bx| {
                    let lo = DVec3::new(bx[0] as f64, bx[1] as f64, bx[2] as f64);
                    let hi = DVec3::new(bx[3] as f64, bx[4] as f64, bx[5] as f64);
                    let inside = |v: DVec3| v.cmpge(lo).all() && v.cmplt(hi).all();
                    inside(la) || inside(lb) || crate::collide::Aabb::new(lo, hi).intersects_segment(la, lb)
                });
                if hit {
                    return Some(q);
                }
            }
        }
        None
    }

    /// setRemovedIE：拆了把假光源都收掉。
    pub(crate) fn floodlight_removed(&mut self, p: IVec3, ext: &[i32]) {
        self.lv.flood.remove(&p);
        for c in ext.chunks_exact(3) {
            let q = IVec3::new(c[0], c[1], c[2]);
            if is_fake(self.get(q)) {
                self.set(q, AIR);
            }
        }
    }
}

/// 探照灯灯头的模型矩阵（FloodlightCallbacks.applyTransformations）：组名 → 矩阵（OBJ 坐标以方块中心为原点）。
pub fn floodlight_mat(side: usize, facing: usize, rot_x: f32, rot_y: f32, group: &str) -> DMat4 {
    let (mut yaw, mut pitch, mut roll) = (0.0f64, 0.0f64, 0.0f64);
    if axis(side) == 1 {
        yaw = match facing {
            S => 180.0,
            W => 90.0,
            E => -90.0,
            _ => 0.0,
        };
        if side == DOWN {
            roll = 180.0;
        }
    } else {
        match side {
            N => (pitch, yaw) = (90.0, 180.0),
            S => pitch = 90.0,
            W => (pitch, yaw) = (90.0, -90.0),
            E => (pitch, yaw) = (90.0, 90.0),
            _ => {}
        }
        if facing == DOWN {
            roll += 180.0;
        } else if axis(side) == 0 && axis(facing) == 2 {
            roll += 90.0 * sign(facing) * sign(side);
        } else if axis(side) == 2 && axis(facing) == 0 {
            roll += -90.0 * sign(facing) * sign(side);
        }
    }
    let t = DVec3::splat(0.5) + vec(side).as_dvec3() * 0.125;
    if matches!(group, "axis" | "light" | "off" | "glass") {
        if axis(side) == 1 {
            yaw += rot_y as f64;
        } else {
            roll += rot_y as f64;
        }
        if group != "axis" {
            pitch += rot_x as f64;
        }
    }
    // ClientUtils.degreeToQuaterion：yaw * roll * pitch
    let q = glam::DQuat::from_rotation_y(yaw.to_radians()) * glam::DQuat::from_rotation_z(roll.to_radians()) * glam::DQuat::from_rotation_x(pitch.to_radians());
    DMat4::from_translation(t) * DMat4::from_quat(q)
}
