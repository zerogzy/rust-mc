//! 玩家捡经验球（openspec 变更 experience-orbs design.md D4），照原版 26.3 `Player.aiStep` 里碰经验球的那几行和
//! `ExperienceOrb.playerTouch`。球怎么动在 `sim::orb`。

use crate::Game;
use crate::access::EditWorld;
use glam::DVec3;
use sim::Aabb;
use sim::experience::Gain;
use sim::hooks::PickupXp;
use sim::orb::Take;

/// 捡一次以后隔几刻才能再捡。
const DELAY: u8 = 2;

impl Game {
    /// 身边有球就随机碰一个。活着、不旁观由调用方看。
    pub(crate) fn pick_orb<W: EditWorld>(&mut self, w: &W) {
        if self.lv.orbs.is_empty() {
            return;
        }
        let me = self.player.bbox();
        let area = match self.ride.and_then(|id| self.mobs.get(id)) {
            Some(m) => {
                let v = m.bbox();
                Aabb { min: me.min.min(v.min), max: me.max.max(v.max) }.inflate(DVec3::new(1.0, 0.0, 1.0))
            }
            None if self.player.riding || self.seat.is_some() => me.inflate(DVec3::new(1.0, 0.0, 1.0)),
            None => me.inflate(DVec3::new(1.0, 0.5, 1.0)),
        };
        let near = |o: &sim::orb::Orb| o.here() && area.intersects(&o.bbox());
        let n = self.lv.orbs.iter().filter(|o| near(o)).count();
        if n == 0 {
            return;
        }
        let k = self.lv.int(n as i32) as usize;
        let Some(i) = self.lv.orbs.iter().enumerate().filter(|(_, o)| near(o)).nth(k).map(|(i, _)| i) else { return };
        if self.player.take_xp_delay == 0 {
            self.touch_orb(w, i);
        }
    }

    /// `ExperienceOrb.playerTouch`
    fn touch_orb<W: EditWorld>(&mut self, w: &W, i: usize) {
        if self.lv.hooks.has::<PickupXp>() {
            let orb = self.lv.orbs[i].clone();
            let who = crate::bus::actor(&self.player, &self.inv);
            if crate::bus::fire::<PickupXp>(&mut self.lv, w, &mut PickupXp { actor: &who, orb: &orb, cancel: false }) {
                return;
            }
        }
        self.player.take_xp_delay = DELAY;
        let o = &mut self.lv.orbs[i];
        let (key, value) = (o.key, o.value);
        o.count -= 1;
        if o.count <= 0 {
            self.lv.orbs.remove(i);
        }
        self.lv.orb_takes.push(Take { key, by: self.id });
        // 挨打掉的耐久先写回去，修的才是真的那件
        crate::gear::settle(&mut self.player, &mut self.inv);
        let inv = &mut self.inv;
        let [feet, legs, chest, head] = &mut inv.armor;
        let left = self.lv.repair_with_xp([&mut inv.items[inv.selected], &mut inv.offhand, feet, legs, chest, head], value);
        if left > 0 {
            crate::bus::gain(&mut self.lv, w, &mut self.player, &self.inv, Gain::Points(left));
        }
    }
}
