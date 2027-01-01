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
        if self.lv.orbs.is_empty() || self.player.vitals.health <= 0.0 || self.player.take_xp_delay != 0 {
            return;
        }
        let me = self.player.bbox();
        let vehicle = self.ride.and_then(|id| self.mobs.get(id)).map(|m| m.bbox()).or_else(|| {
            use sim::commands::EntityId;
            let engine = &self.cmd.engine;
            match engine.rides(engine.myself())? {
                EntityId::Mob(id) => Some(self.mobs.get(id)?.bbox()),
                EntityId::Item(id) => Some(self.drops.list.iter().find(|d| d.id == id)?.bbox()),
                EntityId::Thing(id) => {
                    let t = engine.thing(id)?;
                    let (width, height) = t.size();
                    let half = DVec3::new(width * 0.5, 0.0, width * 0.5);
                    Some(Aabb::new(t.pos - half, t.pos + half + DVec3::Y * height))
                }
                EntityId::Player(_) => None,
            }
        });
        let area = match vehicle {
            Some(v) => {
                Aabb { min: me.min.min(v.min), max: me.max.max(v.max) }.inflate(DVec3::new(1.0, 0.0, 1.0))
            }
            None if self.player.riding || self.seat.is_some() => me.inflate(DVec3::new(1.0, 0.0, 1.0)),
            None => me.inflate(DVec3::new(1.0, 0.5, 1.0)),
        };
        let near = |o: &sim::orb::Orb| o.here() && area.intersects(&o.bbox()) && w.column_loaded(o.pos.x.floor() as i32, o.pos.z.floor() as i32);
        let n = self.lv.orbs.iter().filter(|o| near(o)).count();
        if n == 0 {
            return;
        }
        let k = self.lv.int(n as i32) as usize;
        let Some(i) = self.lv.orbs.iter().enumerate().filter(|(_, o)| near(o)).nth(k).map(|(i, _)| i) else { return };
        self.touch_orb(w, i);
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
        let o = &self.lv.orbs[i];
        let (key, value) = (o.key, o.value);
        self.lv.orb_takes.push(Take { key, by: self.id });
        // 挨打掉的耐久先写回去，修的才是真的那件
        crate::gear::settle(&mut self.player, &mut self.inv);
        let inv = &mut self.inv;
        let [feet, legs, chest, head] = &mut inv.armor;
        let left = self.lv.repair_with_xp([&mut inv.items[inv.selected], &mut inv.offhand, feet, legs, chest, head], value);
        if left > 0 {
            crate::bus::gain(&mut self.lv, w, &mut self.player, &self.inv, Gain::Points(left));
        }
        // 事件交出的命令等捡完才执行，期间球的下标不变。
        self.lv.orbs[i].count -= 1;
        if self.lv.orbs[i].count <= 0 {
            self.lv.orbs.remove(i);
        }
    }
}
