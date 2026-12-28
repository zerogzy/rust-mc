//! 每个客户端刻：灶上烤着的冒烟，热着的锅冒泡冒汽、咕嘟响，煎着的锅滋滋响。

use modapi::client::actions::{ClientActions, ClientActionsRegistrar};
use modapi::client::client_frame::{ClientFrameEvent, FrameAccess};
use modapi::client::event::ClientEvents;
use modapi::client::particle::ParticleRandom;
use modapi::combat::Blocks;
use modapi::dir::*;
use modapi::{BlockId, DVec3, IVec3, Identifier, Prio, Registrar};
use std::sync::{Mutex, PoisonError};

use crate::blocks::{K, kind};
use crate::hand::on;
use crate::kitchen::heated;

/// 多远以内的才管。
const FAR: f64 = 32.0;
/// 灶上六样东西的位置，从正面看。
pub const SPOTS: [(f32, f32); 6] = [(0.3, 0.2), (0.0, 0.2), (-0.3, 0.2), (0.3, -0.2), (0.0, -0.2), (-0.3, -0.2)];

struct Kinds {
    steam: Identifier,
    smoke: Identifier,
    pop: Identifier,
}

/// 一格一个客户端刻里 `animateTick` 平均轮到几次（每刻抽 667 格，半径 16 和 32 各一遍）。
fn often(d: IVec3) -> f32 {
    let one = |r: i32| {
        let side = |x: i32| (r - x.abs()).max(0) as f32 / (r * r) as f32;
        667.0 * side(d.x) * side(d.y) * side(d.z)
    };
    one(16) + one(32)
}

fn tick(level: &dyn FrameAccess, ear: DVec3, k: &Kinds, r: &mut ParticleRandom, out: &ClientActions) {
    let blocks = level.blocks();
    let get = |p: IVec3| -> BlockId { blocks.block(p.x, p.y, p.z) };
    for (p, id) in level.block_entities(ear, FAR, &|id| matches!(kind(id), K::Stove | K::Pot | K::Skillet)) {
        let Some(be) = level.block_entity(p) else { continue };
        let at = p.as_dvec3();
        let mut near = |k: f64| r.next_double() * k - k / 2.0;
        let hiss = |r: &mut ParticleRandom, name: &str, volume: f32| {
            if r.next_float() < often(p - ear.floor().as_ivec3()) / 10.0 {
                out.play_sound("block", format!("farmersdelight:{name}"), Some(at + DVec3::new(0.5, 0.0, 0.5)), volume, r.next_float() * 0.2 + 0.9);
            }
        };
        match kind(id) {
            K::Stove if on(id, "lit") => {
                let f = facing_of(id);
                let (fv, side) = (vec(f).as_dvec3(), vec(cw(f)).as_dvec3());
                for (i, (x, y)) in SPOTS.iter().enumerate() {
                    if be.items.get(i).is_none_or(|s| s.is_none()) || r.next_float() >= 0.2 {
                        continue;
                    }
                    let (x, y) = if fv.x != 0.0 { (*y as f64, *x as f64) } else { (*x as f64, *y as f64) };
                    let o = DVec3::new(0.5 - fv.x * x + side.x * x, 1.0, 0.5 - fv.z * y + side.z * y);
                    for _ in 0..3 {
                        out.add_particle(k.smoke, at + o, DVec3::Y * 5.0e-4);
                    }
                }
            }
            K::Pot if heated(&get, p) => {
                let (bx, bz, sx, sz) = (near(0.6), near(0.6), near(0.4), near(0.4));
                if r.next_float() < 0.2 {
                    out.add_particle(k.pop, at + DVec3::new(0.5 + bx, 0.7, 0.5 + bz), DVec3::ZERO);
                }
                if r.next_float() < 0.05 {
                    let up = if r.next_float() < 0.5 { 0.015 } else { 0.005 };
                    out.add_particle(k.steam, at + DVec3::new(0.5 + sx, 0.5, 0.5 + sz), DVec3::Y * up);
                }
                let soup = be.items.get(6).is_some_and(|s| s.is_some());
                hiss(r, if soup { "block.cooking_pot.boil_soup" } else { "block.cooking_pot.boil" }, 0.5);
            }
            K::Skillet if be.items.first().is_some_and(|s| s.is_some()) && heated(&get, p) => {
                let (sx, sz) = (near(0.4), near(0.4));
                if r.next_float() < 0.2 {
                    let up = if r.next_float() < 0.5 { 0.015 } else { 0.005 };
                    out.add_particle(k.steam, at + DVec3::new(0.5 + sx, 0.1, 0.5 + sz), DVec3::Y * up);
                }
                hiss(r, "block.skillet.sizzle", 0.4);
            }
            _ => {}
        }
    }
}

pub fn register(r: &mut Registrar, steam: Identifier) {
    let id = |n: &str| Identifier::parse(n).expect("写死的粒子名");
    let kinds = Kinds { steam, smoke: id("minecraft:smoke"), pop: id("minecraft:bubble_pop") };
    let out = r.client_actions();
    let random = Mutex::new(ParticleRandom::new(0xFA12));
    r.on_client::<ClientFrameEvent>(Prio::Normal, move |ev| {
        let mut r = random.lock().unwrap_or_else(PoisonError::into_inner);
        // 卡了一下就少走几刻
        for _ in 0..ev.ticks.len().min(4) {
            tick(&*ev.level, ev.eye, &kinds, &mut r, &out);
        }
    });
}
