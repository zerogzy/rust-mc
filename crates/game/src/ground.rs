//! 玩家身上的附魔踩着方块、每刻起的作用（openspec 变更 enchantment-effects design.md D8）。算哪些事在 sim/src/enchantment_ground.rs。
//! 只有说了算的一方算，客户端照发来的属性走。

use crate::access::{EditWorld, Sight, edit};
use crate::aftermath::{owner, suffer};
use sim::enchantment::Being;
use sim::enchantment_ground::Did;
use sim::level::Event;

impl crate::Game {
    pub(crate) fn ground_part(&mut self, w: &mut impl EditWorld) {
        let p = &mut self.player;
        let list = std::mem::take(&mut p.vitals.worn.list);
        let mut this = Being::some_player();
        if !list.is_empty() {
            this = Being::player(p);
            (this.riding, this.below) = (self.ride.is_some() || self.seat.is_some(), Some(p.block_on(&*w, 0.500_001)));
        }
        let (gear, alive) = (p.vitals.worn.gear().clone(), p.alive());
        let did = self.gear.ground.step(&gear, &list, alive, p.pos, p.on_ground, this, &mut || p.vitals.rand());
        p.vitals.worn.list = list;
        let me = owner(self.id, p);
        for d in did {
            match d {
                Did::Add(a, m) => p.swap_attribute_modifiers(&[], &[(a, m)]),
                Did::Remove(a, id) => p.swap_attribute_modifiers(&[(a, id)], &[]),
                Did::Disk(d, level) => {
                    let at = p.pos;
                    edit(w, &mut self.lv, |e| d.apply(level, e, at));
                }
                Did::Sound(name, volume, pitch) => self.lv.sound_at(p.pos, name, volume, pitch),
                Did::Sparks(s) => {
                    let size = p.bbox().max - p.bbox().min;
                    let cmd = s.cmd(p.pos, [size.x, size.y], p.pos - p.old_pos, &mut || p.vitals.rand());
                    self.lv.events.push(Event::Particles(cmd));
                }
                Did::After(after) => suffer(p, &mut self.inv, &Sight(&*w), &after, &me),
            }
        }
    }
}
