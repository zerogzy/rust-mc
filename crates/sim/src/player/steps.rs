//! 走路、游泳的声音：照 `Entity.applyMovementEmissionAndPlaySound`、`walkingStepSound`、`waterSwimSound`。
//! 自己的由客户端当场放，别人的由服务端发（openspec 变更 net-block-effects D2），两端用同一份判断。

use glam::DVec3;
use world::AIR;
use world::blocks::reg;

use super::{GameMode, Player};
use crate::collide::Blocks;

/// 一个人走了多远、下一声在哪。
#[derive(Clone, Debug)]
pub struct Steps {
    dist: f32,
    next: f32,
}

impl Default for Steps {
    fn default() -> Self {
        Steps { dist: 0.0, next: 1.0 }
    }
}

/// 要放的一声，在玩家脚下，归玩家那一类。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heard {
    pub sound: &'static str,
    pub volume: f32,
    pub pitch: f32,
}

impl Steps {
    /// 玩家这一刻移动后。`rand` 给 0 到 1 的随机数。
    pub fn after_move(&mut self, w: &impl Blocks, p: &Player, moved: DVec3, mut rand: impl FnMut() -> f32) -> Vec<Heard> {
        if p.mode == GameMode::Spectator {
            return Vec::new();
        }
        let climbing = p.on_climbable(w);
        let d = if climbing { moved.length() } else { moved.with_y(0.0).length() };
        self.dist += d as f32 * 0.6;
        if p.wet() && !p.flying && self.dist > self.next {
            // Entity.waterSwimSound
            self.next = self.dist.floor() + 1.0;
            let v = p.delta;
            let volume = ((v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() * 0.35).min(1.0) as f32;
            let (a, b) = (rand(), rand());
            return vec![Heard { sound: "entity.player.swim", volume, pitch: 1.0 + (a - b) * 0.4 }];
        }
        if self.dist <= self.next || !(p.on_ground || climbing) || p.flying || p.crouching {
            return Vec::new();
        }
        let q = p.on_pos(w, 0.2);
        let id = w.block(q.x, q.y, q.z);
        if id == AIR {
            return Vec::new();
        }
        self.next = self.dist.floor() + 1.0;
        let r = reg();
        let step = |id, volume: f32, pitch: f32| {
            let b = r.block(id);
            Heard { sound: b.sounds[1], volume: b.volume * volume, pitch: b.pitch * pitch }
        };
        // 踩在地毯、雪上：听上面那层的
        let above = w.block(q.x, q.y + 1, q.z);
        if r.tag(above, "inside_step_sound_blocks") {
            vec![step(above, 0.15, 1.0)]
        } else if r.tag(above, "combination_step_sound_blocks") {
            vec![step(above, 0.15, 1.0), step(id, 0.05, 0.8)]
        } else {
            vec![step(id, 0.15, 1.0)]
        }
    }
}
