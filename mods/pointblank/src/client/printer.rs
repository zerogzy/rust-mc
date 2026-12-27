//! 武器打印机：人走近了自己打开，走远了合上，做东西时有动作（PrinterBlockEntity）。军火商工作台只是个摆设，一起画。

use geo::{Controller, Loop, Play, Rigged, Stage};
use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::collide::Blocks;
use sim::level::{Kind, kind};
use sim::player::Player;
use std::sync::Arc;
use world::blocks::reg;
use world::fast::Map;

use super::look::{self, Layer, Look, Paint};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum At {
    Closed,
    Opening,
    Idle,
    Crafting,
    Closing,
}

struct Machine {
    look: Arc<Look>,
    /// 工作台没有动作。
    rig: Option<Rigged>,
    at: At,
    since: f64,
    yaw: f32,
    seen: u64,
}

#[derive(Default)]
pub struct Printers {
    list: Map<IVec3, Machine>,
    ticks: u64,
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

impl Printers {
    /// 每刻。
    pub fn tick(&mut self, now: f64, seen: &crate::replica::block_entity::BlockEntities, w: &impl Blocks, p: &Player) {
        self.ticks += 1;
        if self.ticks % 10 == 1 {
            for at in seen.iter().map(|b| b.0).filter(|at| center(*at).distance_squared(p.pos) < 128.0 * 128.0) {
                let id = w.block(at.x, at.y, at.z);
                if kind(id) != Kind::Printer {
                    continue;
                }
                let name = reg().block(id).name;
                let yaw = ["north", "west", "south", "east"].iter().position(|f| reg().is(id, "facing", f)).unwrap_or(0) as f32 * 90.0;
                if !self.list.contains_key(&at) {
                    let Some(look) = look::look(name) else { continue };
                    let rig = (name == "printer").then(|| Rigged::new(look.model.clone(), look.anims.clone(), vec![Controller::new("body", 0.0)]));
                    self.list.insert(at, Machine { look, rig, at: At::Closed, since: now - 1e6, yaw, seen: 0 });
                }
                let m = self.list.get_mut(&at).unwrap();
                (m.yaw, m.seen) = (yaw, self.ticks);
            }
            let t = self.ticks;
            self.list.retain(|_, m| m.seen == t);
        }
        for (at, m) in self.list.iter_mut().filter(|(_, m)| m.rig.is_some()) {
            let near = p.alive() && center(*at).distance_squared(p.pos) < 36.0;
            let t = now - m.since;
            let next = match m.at {
                At::Closed if near => At::Opening,
                At::Opening if t >= 655.0 => At::Idle,
                At::Idle | At::Crafting if !near => At::Closing,
                At::Closing if t >= 577.0 => At::Closed,
                _ => continue,
            };
            (m.at, m.since) = (next, now);
        }
    }

    pub fn at(&self, p: IVec3) -> Option<At> {
        self.list.get(&p).map(|m| m.at)
    }

    pub fn working(&self) -> bool {
        self.list.values().any(|m| m.at == At::Crafting)
    }

    /// 开始做、做完或者不做了。
    pub fn craft(&mut self, p: IVec3, now: f64, on: bool) {
        if let Some(m) = self.list.get_mut(&p) {
            let next = match (on, m.at) {
                (true, At::Idle) => At::Crafting,
                (false, At::Crafting) => At::Idle,
                _ => return,
            };
            (m.at, m.since) = (next, now);
        }
    }

    /// 每帧：走动作，返回该响的声音。
    pub fn frame(&mut self, now: f64) -> Vec<(Vec3, String)> {
        let mut heard = Vec::new();
        let mut events = Vec::new();
        for (at, m) in &mut self.list {
            let Some(rig) = &mut m.rig else { continue };
            let idle = Stage::new("animation.model.idle", Loop::Loop);
            let stages = match m.at {
                // 一开始就关着的：直接摆在关好的样子
                At::Closed | At::Closing => vec![Stage::new("animation.model.close", Loop::Hold)],
                At::Opening => vec![Stage::new("animation.model.open", Loop::Once), idle],
                At::Idle => vec![Stage::new("animation.model.idle", Loop::Hold)],
                At::Crafting => vec![Stage::new("animation.model.crafting", Loop::Once), idle],
            };
            let handle = |_: usize, c: &mut Controller, set: &geo::AnimSet| {
                c.set(set, &stages);
                Play::Continue
            };
            rig.tick(now / 50.0, handle, &mut events);
            let quiet = m.at == At::Closed;
            heard.extend(events.drain(..).filter(|e| e.what == geo::What::Sound && !quiet).map(|e| (center(*at).as_vec3(), e.text.trim_start_matches("pointblank:").to_string())));
        }
        heard
    }

    pub fn draw(&self, paint: &mut Paint, cam: DVec3, cast: bool, light: impl Fn(IVec3) -> [f32; 2]) {
        for (&p, m) in &self.list {
            let root = Mat4::from_translation((p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) - cam).as_vec3()) * Mat4::from_rotation_y(m.yaw.to_radians());
            let mut mats = Vec::new();
            match &m.rig {
                Some(r) => r.matrices(&mut mats),
                None => mats.clone_from(&m.look.rest),
            }
            let show: Vec<bool> = m.look.blank.iter().map(|b| !b).collect();
            let l = light(p);
            paint.piece(Layer::World, &m.look, m.look.texture, &root, &mats, &show, l, [1.0, 1.0, 1.0, 0.0], false);
            if cast {
                paint.piece(Layer::Shadow, &m.look, m.look.texture, &root, &mats, &show, l, [1.0, 1.0, 1.0, 0.0], false);
            }
        }
    }
}
