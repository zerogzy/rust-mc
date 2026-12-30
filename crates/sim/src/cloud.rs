//! 滞留药水留下的药水云，照抄原版 26.3 net/minecraft/world/entity/AreaEffectCloud.java
//! 改动：药水内容和时长折扣留在那瓶药水上（[`Cloud::item`]）；半径由服务端和客户端各自每刻减，被用掉一次才再发一回。

use crate::alchemy::{PotionContents, duration_scale};
use crate::effect::is_instantaneous;
use crate::item::Stack;
use crate::level::Level;
use crate::place::Edits;
use crate::thrown::{Touch, Touched};
use glam::DVec3;

/// 云有多高。
pub const HEIGHT: f64 = 0.5;
/// 多久看一次圈里有谁。
const LOOK: i32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Cloud {
    /// 底面中心。
    pub pos: DVec3,
    /// 哪瓶药水留下的：效果、颜色、时长折扣从它身上读。
    pub item: Stack,
    pub radius: f32,
    pub radius_on_use: f32,
    pub radius_per_tick: f32,
    /// 过了几刻（`tickCount`）。
    pub age: i32,
    /// 等完以后最多多少刻，−1 = 一直在。
    pub duration: i32,
    pub duration_on_use: i32,
    pub wait_time: i32,
    pub reapplication_delay: i32,
    /// 谁留下的（实体编号），0 = 没有人，或者他不在。
    pub by: u32,
    /// 是玩家时他的 UUID，随存档。
    pub owner: Option<[i32; 4]>,
    /// 作用过的：(谁, 到第几刻才再作用)。不存档。
    pub victims: Vec<(u32, i32)>,
    /// 半径被用掉过几次；变了才再发给客户端。
    pub uses: u32,
    /// 见 [`crate::object`]，新建时写 0。
    pub key: u32,
}

/// 读进来的刻数最多这么大，几个相加也不溢出。
pub const MAX_TICKS: i32 = 1 << 28;

impl Cloud {
    /// 滞留药水 `item` 留下的（`ThrownLingeringPotion.onHitAsPotion`）。
    pub fn lingering(pos: DVec3, item: Stack, by: u32) -> Self {
        Self { pos, item, radius: 3.0, radius_on_use: -0.5, radius_per_tick: -3.0 / 600.0, age: 0, duration: 600, duration_on_use: 0, wait_time: 10, reapplication_delay: 20, by, owner: None, victims: Vec::new(), uses: 0, key: 0 }
    }

    pub fn waiting(&self) -> bool {
        self.age < self.wait_time
    }

    pub fn color(&self) -> u32 {
        PotionContents::of(&self.item).map_or(crate::alchemy::BASE_POTION_COLOR, |c| c.color())
    }

    fn bbox(&self) -> crate::Aabb {
        crate::Aabb::at_feet(self.pos, self.radius as f64 * 2.0, HEIGHT)
    }

    fn set_radius(&mut self, r: f32) -> bool {
        self.radius = r.clamp(0.0, 32.0);
        r >= 0.5
    }

    /// 长一刻、缩一点，两端都走。返回 false = 散了。
    pub fn grow_old(&mut self) -> bool {
        self.age = self.age.saturating_add(1);
        if self.duration != -1 && self.age - self.wait_time >= self.duration {
            return false;
        }
        self.waiting() || self.radius_per_tick == 0.0 || self.set_radius(self.radius + self.radius_per_tick)
    }

    /// 每刻（`serverTick`）。返回 false = 散了。
    fn tick(&mut self, lv: &mut Level) -> bool {
        if !self.grow_old() {
            return false;
        }
        if self.waiting() || self.age % LOOK != 0 {
            return true;
        }
        self.victims.retain(|v| self.age < v.1);
        let Some(contents) = PotionContents::of(&self.item).filter(|c| c.has_effects()) else {
            self.victims.clear();
            return true;
        };
        let area = self.bbox();
        let near = |b: &&crate::level::Body| b.living && b.bbox.intersects(&area) && !self.victims.iter().any(|v| v.0 == b.id);
        let near: Vec<_> = lv.bodies.iter().filter(near).map(|b| (b.id, b.kind, b.bbox.center())).collect();
        if near.is_empty() {
            return true;
        }
        let effects: Vec<_> = contents.scaled_effects(duration_scale(&self.item)).collect();
        for (who, kind, at) in near {
            // 一样都加不上的不算用掉
            let takes = |e: &crate::effect::MobEffectInstance| kind.is_none_or(|k| crate::mob::types::can_be_affected(k, e.effect));
            let d = (at - self.pos).with_y(0.0);
            if !effects.iter().any(takes) || d.length_squared() > (self.radius * self.radius) as f64 {
                continue;
            }
            self.victims.push((who, self.age + self.reapplication_delay));
            for e in &effects {
                let what = if is_instantaneous(e.effect) { Touch::Instant { effect: e.effect, amplifier: e.amplifier, scale: 0.5 } } else { Touch::Effect(*e) };
                lv.touch(Touched { who, by: self.by, from: self.pos, bottle: false, what });
            }
            self.uses += 1;
            if self.radius_on_use != 0.0 && !self.set_radius(self.radius + self.radius_on_use) {
                return false;
            }
            if self.duration_on_use != 0 && self.duration != -1 {
                self.duration = self.duration.saturating_add(self.duration_on_use);
                if self.duration <= 0 {
                    return false;
                }
            }
        }
        true
    }
}

impl Edits<'_> {
    pub(crate) fn tick_clouds(&mut self) {
        let mut list = std::mem::take(&mut self.lv.clouds);
        list.retain_mut(|c| !self.loaded_at(c.pos.floor().as_ivec3()) || c.tick(self.lv));
        list.append(&mut self.lv.clouds);
        self.lv.clouds = list;
    }
}
