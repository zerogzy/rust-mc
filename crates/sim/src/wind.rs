//! 风爆：不伤人、只推人，把打得到的门、按钮、拉杆拨一下。
//!
//! 照抄原版 26.3 net/minecraft/world/level/ServerExplosion.java 和 `AbstractWindCharge.EXPLOSION_DAMAGE_CALCULATOR`、
//! `ExplosionInteraction.TRIGGER`，各方块的 `onExplosionHit`。推人在 `Game` 里做（[`Event::WindBurst`]）。

use crate::level::{Event, Kind, kind};
use crate::place::{Edits, facing_of, on, withb};
use crate::redstone::swing_sound;
use glam::DVec3;
use world::blocks::reg;

/// `feet` 离风爆、爆炸中心多远才够得着（`ServerExplosion.hurtEntities`）。
pub(crate) fn reaches(from: DVec3, power: f32, feet: DVec3) -> bool {
    feet.distance(from) <= power as f64 * 2.0
}

/// 推多少：`from` 是风爆中心，`feet`、`eye` 是被推的人；`seen` 露出几成，`resist` 是抗爆炸击退。太远是 None。
pub fn push(from: DVec3, power: f32, feet: DVec3, eye: f64, seen: f32, resist: f64) -> Option<DVec3> {
    let d = feet.distance(from) / (power as f64 * 2.0);
    (d <= 1.0).then(|| (feet + DVec3::Y * eye - from).normalize_or_zero() * ((1.0 - d) * seen as f64 * (1.0 - resist)))
}

impl Edits<'_> {
    /// 在 `c` 来一次风爆，`by` 自己不被推；`sound` 是响声（音量 4）。
    pub fn wind_burst(&mut self, c: DVec3, power: f32, by: u32, sound: &str) {
        // `blocks_wind_charge_explosions` 里的挡得住，别的一概不挡
        let hit = self.blast_shell(c, power, |id| if reg().tag(id, "blocks_wind_charge_explosions") { 3_600_000.0 } else { 0.0 });
        // 够不着的不量，射线很贵；次序照旧和 `bodies` 一样
        let seen = self.lv.bodies.iter().map(|b| if b.id != by && b.living && reaches(c, power, b.bbox.feet()) { self.seen_percent(c, &b.bbox) } else { 0.0 }).collect();
        self.lv.events.push(Event::WindBurst { pos: c, power, seen, by });
        self.blast_orbs(c, power, false);
        // `ServerExplosion.isSmall`
        let name = if power < 2.0 { "gust_emitter_small" } else { "gust_emitter_large" };
        let id = world::Identifier::of("minecraft", name).expect("原版的名字");
        let one = crate::hooks::Cmd::add_particle(id, c, DVec3::ZERO);
        if let crate::hooks::Cmd::Particles(p) = one {
            self.lv.events.push(Event::Particles(p));
        }
        let pitch = (1.0 + (self.float() - self.float()) * 0.2) * 0.7;
        self.lv.play_sound(c, sound, "block", 4.0, pitch);
        for p in hit {
            self.trigger(p);
        }
    }

    /// 各方块 `onExplosionHit` 里 `canTriggerBlocks` 那一段。
    fn trigger(&mut self, p: glam::IVec3) {
        let id = self.get(p);
        match kind(id) {
            k @ (Kind::Door | Kind::Trapdoor | Kind::Gate) if !on(id, "powered") => {
                let r = reg();
                // `BlockSetType.canOpenByWindCharge`：原版只有铁的不行
                let set = k == Kind::Gate || crate::behavior::door_set(id).map_or(!r.block(id).name.starts_with("iron_"), |d| d.by_hand);
                if !set || k == Kind::Door && !r.is(id, "half", "lower") {
                    return;
                }
                let now = !on(id, "open");
                let pitch = self.float() * 0.1 + 0.9;
                self.set(p, withb(id, "open", now));
                self.lv.sound(p, swing_sound(id, now), 1.0, pitch);
            }
            Kind::Lever => self.pull_lever(p, id),
            Kind::Button if !on(id, "powered") => self.press_button(p, id),
            Kind::Bell => self.ring_bell(p, facing_of(id), false),
            Kind::Candle | Kind::CandleCake if on(id, "lit") => {
                self.set(p, withb(id, "lit", false));
                self.lv.sound(p, "block.candle.extinguish", 1.0, 1.0);
            }
            _ => {}
        }
    }
}
