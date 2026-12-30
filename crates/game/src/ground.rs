//! 玩家身上的附魔踩着方块、每刻起的作用（openspec 变更 enchantment-effects design.md D8）：灵魂疾行、冰霜行者。
//!
//! 照原版 26.3 `LivingEntity.onChangedBlock`、`EnchantmentHelper.{runLocationChangedEffects,stopLocationBasedEffects,tickEffects}`、
//! `Enchantment.runLocationChangedEffects`。只有说了算的一方算，客户端照发来的属性走。

use crate::access::{EditWorld, Sight, edit};
use crate::aftermath::{owner, suffer};
use glam::IVec3;
use sim::attribute::Attribute;
use sim::enchantment::{Act, Being, Scene};
use sim::enchantment_helper::{Held, afters, modifier};
use sim::item::Slot;
use sim::level::Event;
use world::Identifier;

/// 踩方块的效果开着的一条（`activeLocationDependentEnchantments`）。
struct Active {
    /// 哪一格、哪种附魔、它的第几条。
    key: (usize, String, usize),
    added: Vec<(Attribute, Identifier)>,
}

/// 上一刻的样子。
#[derive(Default)]
pub(crate) struct Ground {
    gear: [Slot; 6],
    at: Option<IVec3>,
    on_ground: bool,
    on: Vec<Active>,
}

fn scene(h: &Held, this: Being, active: Option<bool>) -> Scene<'static> {
    Scene { level: h.level, this: Some(this), attacker: None, direct: None, is_direct: false, damage: None, tool: None, active }
}

impl crate::Game {
    pub(crate) fn ground_part(&mut self, w: &mut impl EditWorld) {
        let p = &mut self.player;
        let gear = *p.vitals.worn.gear();
        let mut ground = std::mem::take(&mut self.gear.ground);
        let changed: [bool; 6] = std::array::from_fn(|k| gear[k] != ground.gear[k]);
        // 换下来的、改过的那件，先把开着的关掉
        for a in ground.on.extract_if(.., |a| changed[a.key.0]) {
            p.swap_attribute_modifiers(&a.added, &[]);
        }
        ground.gear = gear;
        if !p.alive() {
            self.gear.ground = ground;
            return;
        }
        // 走到另一格算一次，落地再算一次
        let at = p.pos.floor().as_ivec3();
        let runs = (ground.at != Some(at)) as usize + (p.on_ground && !ground.on_ground) as usize;
        (ground.at, ground.on_ground) = (Some(at), p.on_ground);
        if p.vitals.worn.list.iter().any(|h| !h.enchantment.works.location_changed.is_empty() || !h.enchantment.works.tick.is_empty()) {
            let below = p.block_on(&*w, 0.500_001);
            let mut this = Being::player(p);
            (this.riding, this.below) = (self.ride.is_some() || self.seat.is_some(), Some(below));
            for h in p.vitals.worn.list.clone() {
                for _ in 0..runs.max(changed[h.slot as usize] as usize) {
                    self.location_changed(w, &mut ground, &h, this);
                }
                for e in &h.enchantment.works.tick {
                    if e.fits(&scene(&h, this, None), &mut || self.player.vitals.rand()) {
                        self.enchantment_act(w, &h, &e.effect, None);
                    }
                }
            }
        }
        self.gear.ground = ground;
    }

    /// `Enchantment.runLocationChangedEffects`
    fn location_changed(&mut self, w: &mut impl EditWorld, ground: &mut Ground, h: &Held, this: Being) {
        for (n, e) in h.enchantment.works.location_changed.iter().enumerate() {
            let key = (h.slot as usize, h.enchantment.id.clone(), n);
            let at = ground.on.iter().position(|a| a.key == key);
            if e.fits(&scene(h, this, Some(at.is_some())), &mut || self.player.vitals.rand()) {
                // 属性只在刚开的时候加，别的每次都做
                let mut added = Vec::new();
                self.enchantment_act(w, h, &e.effect, at.is_none().then_some(&mut added));
                if at.is_none() {
                    ground.on.push(Active { key, added });
                }
            } else if let Some(k) = at {
                let a = ground.on.remove(k);
                self.player.swap_attribute_modifiers(&a.added, &[]);
            }
        }
    }

    fn enchantment_act(&mut self, w: &mut impl EditWorld, h: &Held, a: &Act, mut added: Option<&mut Vec<(Attribute, Identifier)>>) {
        let p = &mut self.player;
        match a {
            Act::All(l) => {
                for a in l {
                    self.enchantment_act(w, h, a, added.as_deref_mut());
                }
            }
            Act::Attribute(m) => {
                if let Some(added) = added
                    && let Some(new) = modifier(m, h)
                {
                    p.swap_attribute_modifiers(&[], &[new]);
                    added.push((new.0, new.1.id));
                }
            }
            Act::ReplaceDisk(d) => {
                let at = p.pos;
                edit(w, &mut self.lv, |e| d.apply(h.level, e, at));
            }
            Act::Sound(n) => {
                let (name, volume, pitch) = n.roll(h.level, &mut || p.vitals.rand());
                self.lv.sound_at(p.pos, name, volume, pitch);
            }
            Act::Particles(s) => {
                let size = p.bbox().max - p.bbox().min;
                let cmd = s.cmd(p.pos, [size.x, size.y], p.pos - p.old_pos, &mut || p.vitals.rand());
                self.lv.events.push(Event::Particles(cmd));
            }
            Act::Other(_) => {}
            a => {
                let me = owner(self.id, p);
                for after in afters(a, h, &mut || p.vitals.rand()) {
                    suffer(p, &mut self.inv, &Sight(&*w), &after, &me);
                }
            }
        }
    }
}
