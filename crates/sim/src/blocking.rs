//! 举着东西挡伤害：组件 `minecraft:blocks_attacks`，照 26.3 `BlocksAttacks`。

use crate::commands::nbt::{Compound, Tag};
use crate::damage_type::{TAGS, vanilla, vanilla_tags};
use crate::item::{Slot, Stack};
use crate::player::Player;
use crate::vitals::Cause;
use glam::DVec3;

/// 组件名。
pub const KEY: &str = "minecraft:blocks_attacks";

/// 最多举多少刻（`Item.getUseDuration`）。
pub const USE_DURATION: u32 = 72000;

/// 按住右键是举起来挡（`Item.getUseAnimation` 是 `BLOCK`）。能吃的先吃，右键能穿的先穿（`Item.use` 的次序：`consumable`、
/// `equippable.swappable`、`blocks_attacks`）。
pub fn raises(s: &Stack) -> bool {
    crate::components::get(s, KEY).is_some() && crate::vitals::food(s.name()).is_none() && crate::components::get(s, "minecraft:consumable").is_none() && !crate::armor::swappable(s)
}

/// 打过来的一下（`DamageSource` 里挡伤害要看的）。
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub cause: Cause,
    pub damage: f32,
    /// 从哪来的（`getSourcePosition`）；没有的挡不住。
    pub from: Option<DVec3>,
    /// 穿透的箭：挡不住。引擎的箭还没有穿透，先留着。
    pub piercing: bool,
    /// 近身打的那个，手里的武器能停用盾牌几秒（`getSecondsToDisableBlocking`）；不是近身的是 0。
    pub disable: f32,
}

impl Hit {
    pub fn new(cause: Cause, damage: f32) -> Self {
        Self { cause, damage, from: None, piercing: false, disable: 0.0 }
    }

    pub fn from(self, at: DVec3) -> Self {
        Self { from: Some(at), ..self }
    }

    pub fn disabling(self, seconds: f32) -> Self {
        Self { disable: seconds, ..self }
    }

    /// 近身拿着 `weapon` 打 `victim`：他举着东西时才去查能停用几秒。
    pub fn with(self, weapon: Slot, victim: &Player) -> Self {
        if victim.holding == 0 { self } else { self.disabling(disable_seconds(weapon)) }
    }
}

/// 挨了一下以后。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hurt {
    /// 打伤了没有（`hurtServer` 的返回值）；全挡住的不算。
    pub hit: bool,
    /// 挡掉了多少。
    pub blocked: f32,
}

/// 这件武器打在举着的盾牌上，停用它几秒（`Weapon.disableBlockingForSeconds`）。
pub fn disable_seconds(weapon: Slot) -> f32 {
    weapon.and_then(|s| crate::components::get(&s, "minecraft:weapon")).map_or(0.0, |t| number(t.as_compound(), "disable_blocking_for_seconds", 0.0))
}

fn ticks(seconds: f32) -> i32 {
    (seconds * 20.0).round() as i32
}

fn past_delay(c: Option<&Compound>, held_for: u32) -> bool {
    held_for as i32 >= ticks(number(c, "block_delay_seconds", 0.0))
}

fn number(c: Option<&Compound>, key: &str, or: f32) -> f32 {
    c.and_then(|c| c.get(key)?.as_f64()).map_or(or, |v| v as f32)
}

/// 伤害种类在不在一份名单里（`HolderSet<DamageType>`）：一个标签、一种，或者一列。
fn listed(set: &Tag, cause: Cause) -> bool {
    match set {
        Tag::List(l) => l.iter().any(|t| listed(t, cause)),
        Tag::String(s) => match s.strip_prefix('#') {
            Some(tag) => tagged(tag, cause),
            None => s.trim_start_matches("minecraft:") == cause.kind_id().trim_start_matches("minecraft:"),
        },
        _ => false,
    }
}

fn tagged(tag: &str, cause: Cause) -> bool {
    let (id, name) = (cause.kind_id(), tag.trim_start_matches("minecraft:"));
    if !TAGS.contains(&name) {
        return vanilla_tags().get(&format!("minecraft:{name}")).is_some_and(|l| l.iter().any(|x| x == id));
    }
    match cause {
        Cause::Typed(t) => t.ty.is(name),
        _ => vanilla().iter().any(|t| t.id == id && t.is(name)),
    }
}

/// 声音组件：一个名字，或者 `{sound_id: 名字}`。
fn sound(t: Option<&Tag>) -> Option<String> {
    let t = t?;
    let s = t.as_str().or_else(|| t.as_compound()?.get("sound_id")?.as_str())?;
    Some(s.trim_start_matches("minecraft:").to_string())
}

/// 挡了一下的结果。
#[derive(Default)]
pub(crate) struct Block {
    pub amount: f32,
    /// 格挡的声音；磨坏了的那一下没有。
    pub sound: Option<String>,
    /// 手里的已经磨坏了。
    pub broke: bool,
}

impl Player {
    /// 照两只手里的东西算 [`Player::guarding`]。
    pub fn mark_guarding(&mut self, main: Slot, off: Slot) {
        let held = [None, main, off][self.holding.min(2) as usize].clone();
        self.guarding = held.and_then(|s| crate::components::get(&s, KEY)).is_some_and(|t| past_delay(t.as_compound(), self.held_for));
    }

    /// `LivingEntity.applyItemBlocking`：举着的东西挡掉多少，磨它的耐久，被斧头打中时停用它。
    pub(crate) fn apply_item_blocking(&mut self, hit: &Hit, damage: f32) -> Block {
        let mut out = Block::default();
        if damage <= 0.0 || !matches!(self.holding, 1 | 2) {
            return out;
        }
        let off = self.holding == 2;
        let Some((s, tag)) = self.vitals.worn.gear()[off as usize].clone().and_then(|s| Some((s.clone(), crate::components::get(&s, KEY)?))) else { return out };
        let c = tag.as_compound();
        let get = |key: &str| c.and_then(|c| c.get(key));
        if !past_delay(c, self.held_for) || get("bypassed_by").is_some_and(|t| listed(t, hit.cause)) || hit.piercing {
            return out;
        }
        out.amount = reduced(get("damage_reductions"), hit, damage, self.angle_to(hit.from));
        // ItemDamageFunction：没写是挡一点磨一点
        let (threshold, base, factor) = match get("item_damage").and_then(Tag::as_compound) {
            Some(f) => (number(Some(f), "threshold", 0.0), number(Some(f), "base", 0.0), number(Some(f), "factor", 0.0)),
            None => (1.0, 0.0, 1.0),
        };
        let wear = if out.amount < threshold { 0.0 } else { (base + factor * out.amount).floor() };
        if wear > 0.0 && self.mode != crate::player::GameMode::Creative {
            let v = &mut self.vitals;
            let rng = &mut v.rng;
            out.broke = v.worn.wear_hand(off, wear as u16, &mut || crate::vitals::roll(rng));
        }
        if out.broke {
            self.holding = 0;
            // LivingEntity.breakItem
            let broken = sound(crate::components::get(&s, "minecraft:break_sound").as_ref()).unwrap_or_else(|| "entity.item.break".into());
            let pitch = self.vitals.rand() * 0.4 + 0.8;
            self.sound(broken, 0.8, pitch, 0.0);
            return out;
        }
        out.sound = sound(get("block_sound"));
        let stop = ticks(hit.disable * number(c, "disable_cooldown_scale", 1.0));
        if out.amount > 0.0 && stop > 0 {
            // BlocksAttacks.disable
            self.cooldowns.add(&s, stop);
            self.holding = 0;
            if let Some(name) = sound(get("disabled_sound")) {
                let pitch = self.vitals.rand() * 0.4 + 0.8;
                self.sound(name, 0.8, pitch, 0.0);
            }
        }
        out
    }

    /// 来处和头的朝向差多少弧度，只看水平；没有来处的在正后面。
    fn angle_to(&self, from: Option<DVec3>) -> f64 {
        let Some(from) = from else { return std::f32::consts::PI as f64 };
        let yaw = (self.y_rot as f64).to_radians();
        // 就在脚下的，原版那边是长度 0 的向量，正好 90 度
        let to = (from - self.pos).with_y(0.0).normalize_or_zero();
        to.dot(DVec3::new(-yaw.sin(), 0.0, yaw.cos())).clamp(-1.0, 1.0).acos()
    }
}

/// `BlocksAttacks.resolveBlockedDamage`：几条加起来，不超过这一下的伤害。没写是前面 180 度全挡。
fn reduced(list: Option<&Tag>, hit: &Hit, damage: f32, angle: f64) -> f32 {
    let one = |c: Option<&Compound>, base, factor| {
        let wide = number(c, "horizontal_blocking_angle", 90.0) * (std::f32::consts::PI / 180.0);
        let ours = c.and_then(|c| c.get("type")).is_none_or(|t| listed(t, hit.cause));
        if angle > wide as f64 || !ours { 0.0 } else { (number(c, "base", base) + number(c, "factor", factor) * damage).clamp(0.0, damage) }
    };
    let sum: f32 = match list {
        Some(Tag::List(l)) => l.iter().map(|t| one(t.as_compound(), 0.0, 0.0)).sum(),
        _ => one(None, 0.0, 1.0),
    };
    sum.clamp(0.0, damage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_carries_the_component() {
        let (plain, food) = (Stack::named("stick", 1).unwrap(), Stack::named("bread", 1).unwrap());
        let with = |s: Stack| s.with_comps(crate::components::load(r#"{"minecraft:blocks_attacks":{}}"#));
        assert!(!raises(&plain) && raises(&with(plain.clone())));
        assert!(!raises(&food) && !raises(&with(food)), "能吃的还是吃");
        let also = |more: &str| plain.clone().with_comps(crate::components::load(&format!(r#"{{"minecraft:blocks_attacks":{{}},{more}}}"#)));
        assert!(!raises(&also(r#""minecraft:consumable":{}"#)), "带 consumable 的也是吃");
        assert!(!raises(&also(r#""minecraft:equippable":{"slot":"head"}"#)), "能穿的先穿");
        assert!(raises(&also(r#""minecraft:equippable":{"slot":"offhand","swappable":false}"#)), "右键不能换的照样举");
    }
}
