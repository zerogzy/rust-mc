//! 附魔踩着方块、每刻起的作用（openspec 变更 enchantment-effects design.md D8）：灵魂疾行、冰霜行者。玩家和生物用同一套，
//! 这里只算要做哪些事，做由拿着他的一方做。
//!
//! 照原版 26.3 `LivingEntity.onChangedBlock`、`EnchantmentHelper.{runLocationChangedEffects,stopLocationBasedEffects,tickEffects}`、
//! `Enchantment.runLocationChangedEffects`。

use crate::attribute::Attribute;
use crate::commands::loot::disk::{Disk, Sparks};
use crate::commands::loot::effect::Random;
use crate::enchantment::{Act, Being, Scene};
use crate::enchantment_helper::{After, Held, afters, modifier};
use crate::item::Slot;
use crate::mob::attributes::AttributeModifier;
use glam::{DVec3, IVec3};
use std::sync::Arc;
use world::Identifier;

/// 开着的一条（`activeLocationDependentEnchantments`）。
#[derive(Clone, Debug)]
struct Active {
    /// 哪一格、哪种附魔、它的第几条。
    key: (usize, String, usize),
    added: Vec<(Attribute, Identifier)>,
}

/// 上一刻的样子。
#[derive(Clone, Debug, Default)]
pub struct Ground {
    gear: [Slot; 6],
    at: Option<IVec3>,
    on_ground: bool,
    on: Vec<Active>,
}

/// 要做的一件事。
pub enum Did {
    Add(Attribute, AttributeModifier),
    Remove(Attribute, Identifier),
    Disk(Arc<Disk>, i32),
    /// (声音, 音量, 音高)
    Sound(String, f32, f32),
    Sparks(Arc<Sparks>),
    After(After),
}

fn scene(h: &Held, this: Being, active: Option<bool>) -> Scene<'static> {
    Scene { level: h.level, this: Some(this), attacker: None, direct: None, is_direct: false, damage: None, tool: None, active }
}

impl Ground {
    /// 没有开着的，也没记着装备。
    pub fn idle(&self) -> bool {
        self.on.is_empty() && self.gear.iter().all(Option::is_none)
    }

    /// 没有装备的也记着在哪，后来穿上时才不多算。
    pub fn stay(&mut self, pos: DVec3, on_ground: bool) {
        (self.at, self.on_ground) = (Some(pos.floor().as_ivec3()), on_ground);
    }

    /// 走一刻。`gear` 是六个装备格，`list` 是它们上面起作用的附魔；`alive` = 活着。
    pub fn step(&mut self, gear: &[Slot; 6], list: &[Held], alive: bool, pos: DVec3, on_ground: bool, this: Being, random: Random) -> Vec<Did> {
        let changed: [bool; 6] = std::array::from_fn(|k| gear[k] != self.gear[k]);
        // 换下来的、改过的那件，先把开着的关掉
        let mut out: Vec<Did> = self.on.extract_if(.., |a| changed[a.key.0]).flat_map(|a| a.added).map(|(a, id)| Did::Remove(a, id)).collect();
        self.gear = gear.clone();
        if !alive {
            return out;
        }
        // 走到另一格算一次，落地再算一次；刚来的站在地上不算落地（`checkFallDamage` 要 `fallDistance > 0`）
        let moved = self.at != Some(pos.floor().as_ivec3());
        let landed = self.at.is_some() && on_ground && !self.on_ground;
        let runs = moved as usize + landed as usize;
        self.stay(pos, on_ground);
        if list.iter().all(|h| h.enchantment.works.location_changed.is_empty() && h.enchantment.works.tick.is_empty()) {
            return out;
        }
        for h in list {
            // 换了装备另算一次（`collectEquipmentChanges`）
            for _ in 0..runs + changed[h.slot as usize] as usize {
                self.location_changed(h, this, random, &mut out);
            }
            for e in &h.enchantment.works.tick {
                if e.fits(&scene(h, this, None), random) {
                    act(h, &e.effect, None, random, &mut out);
                }
            }
        }
        out
    }

    /// `Enchantment.runLocationChangedEffects`
    fn location_changed(&mut self, h: &Held, this: Being, random: Random, out: &mut Vec<Did>) {
        for (n, e) in h.enchantment.works.location_changed.iter().enumerate() {
            let key = (h.slot as usize, h.enchantment.id.clone(), n);
            let at = self.on.iter().position(|a| a.key == key);
            if e.fits(&scene(h, this, Some(at.is_some())), random) {
                // 属性只在刚开的时候加，别的每次都做
                let mut added = Vec::new();
                act(h, &e.effect, at.is_none().then_some(&mut added), random, out);
                if at.is_none() {
                    self.on.push(Active { key, added });
                }
            } else if let Some(k) = at {
                out.extend(self.on.remove(k).added.into_iter().map(|(a, id)| Did::Remove(a, id)));
            }
        }
    }
}

fn act(h: &Held, a: &Act, mut added: Option<&mut Vec<(Attribute, Identifier)>>, random: Random, out: &mut Vec<Did>) {
    match a {
        Act::All(l) => {
            for a in l {
                act(h, a, added.as_deref_mut(), random, out);
            }
        }
        Act::Attribute(m) => {
            if let Some(added) = added
                && let Some((a, m)) = modifier(m, h)
            {
                added.push((a, m.id));
                out.push(Did::Add(a, m));
            }
        }
        Act::ReplaceDisk(d) => out.push(Did::Disk(d.clone(), h.level)),
        Act::Sound(n) => {
            let (name, volume, pitch) = n.roll(h.level, random);
            out.push(Did::Sound(name.to_string(), volume, pitch));
        }
        Act::Particles(s) => out.push(Did::Sparks(s.clone())),
        Act::Other(_) => {}
        a => out.extend(afters(a, h, random).into_iter().map(Did::After)),
    }
}
