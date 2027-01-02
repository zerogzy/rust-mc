//! 附魔在打人、挨打时怎么算（openspec 变更 enchantment-effects design.md D3～D5），照原版 26.3 `EnchantmentHelper`、
//! `Enchantment.doPostAttack`。玩家和生物用同一套；伤害落到谁身上由拿着两边的一方做。

use crate::attribute::Attribute;
use crate::commands::entity::EType;
use crate::commands::loot::effect::Random;
use crate::commands::nbt::Tag;
use crate::components;
use crate::damage_type::{By, DamageType, Typed};
use crate::effect::MobEffectInstance;
use crate::enchantment::{Act, Being, ENCHANTMENTS, Enchantment, Enchantments, Modifier, Scene, Target, Value, read};
use crate::item::{Slot, Stack};
use crate::mob::attributes::{AttributeModifier, ModifierOperation};
use crate::mob::monster::EquipmentSlot;
use crate::mob::{Kind, Mob};
use crate::player::Player;
use crate::vitals::Cause;
use glam::DVec3;
use std::sync::Arc;
use world::{BlockId, Identifier};

/// 物品上的一种附魔。
#[derive(Clone, Debug)]
pub struct Held {
    pub enchantment: Arc<Enchantment>,
    pub level: i32,
    pub slot: EquipmentSlot,
}

/// `EquipmentSlotGroup.test`
pub(crate) fn fits(group: &str, slot: EquipmentSlot) -> bool {
    use EquipmentSlot::*;
    match group {
        "any" => true,
        "hand" => matches!(slot, MainHand | OffHand),
        "armor" => matches!(slot, Feet | Legs | Chest | Head),
        name => name == slot.name(),
    }
}

/// 物品上的附魔，不管在哪一格起不起作用（`runIterationOnItem` 不带格子的那个）。`slot` 只是记下它在哪。
pub fn on_item(s: &Stack, all: &Enchantments, slot: EquipmentSlot) -> Vec<Held> {
    if all.is_empty() {
        return Vec::new();
    }
    read(s, ENCHANTMENTS).into_iter().filter_map(|(id, level)| Some(Held { enchantment: all.get(&id)?.clone(), level, slot })).collect()
}

/// `EnchantmentHelper.hasTag`：物品上有没有标签 `tag` 里的附魔。
pub fn has_tag(s: &Stack, all: &Enchantments, tag: &str) -> bool {
    !s.comps().is_empty() && read(s, ENCHANTMENTS).iter().any(|(id, _)| all.has_tag(tag, id))
}

/// 物品放在 `slot` 时起作用的附魔（`matchingSlot`）。
pub fn in_slot(s: &Stack, all: &Enchantments, slot: EquipmentSlot) -> Vec<Held> {
    let mut l = on_item(s, all, slot);
    l.retain(|h| h.enchantment.slots.iter().any(|g| fits(g, slot)));
    l
}

/// 六个装备格里起作用的附魔（`runIterationOnEquipment`）。东西没换时不重算。
#[derive(Clone, Debug, Default)]
pub struct Worn {
    /// 按 [`EquipmentSlot::ALL`] 排。
    gear: [Slot; 6],
    /// 物品自己写的修饰符现在照哪六件加着。和 `gear` 分开：挨打掉的耐久、打坏的不先改它，不然坏了的那件的去不掉。
    applied: [Slot; 6],
    all: Arc<Enchantments>,
    pub list: Vec<Held>,
    /// 挨打掉的耐久，还没写回物品栏的，次序同 `gear`；`gear` 里的已经掉过了。
    pending: [Option<(BlockId, u16)>; 6],
    /// 有一件挨打时坏了：下次 [`Self::update`] 一定算变了。
    broke: bool,
}

impl Worn {
    /// 返回起作用的附魔变了没有：只掉了耐久的不算。
    pub fn update(&mut self, gear: [Slot; 6], all: &Arc<Enchantments>) -> bool {
        if !self.broke && self.gear == gear && Arc::ptr_eq(&self.all, all) {
            return false;
        }
        (self.gear, self.all) = (gear, all.clone());
        let broke = std::mem::take(&mut self.broke);
        let was = std::mem::replace(&mut self.list, worn(&self.gear, all));
        let key = |h: &Held| (Arc::as_ptr(&h.enchantment), h.level, h.slot);
        broke || !was.iter().map(key).eq(self.list.iter().map(key))
    }

    /// 装备换成 `gear`：物品自己写的修饰符要去掉哪些、加上哪些（[`crate::item_modifiers::changes`]）。
    pub fn swap_items(&mut self, gear: &[Slot; 6]) -> (crate::item_modifiers::Gone, crate::item_modifiers::Added) {
        if self.applied == *gear {
            return Default::default();
        }
        crate::item_modifiers::changes(&std::mem::replace(&mut self.applied, gear.clone()), gear)
    }

    /// 六个装备格，按 [`EquipmentSlot::ALL`]。
    pub fn gear(&self) -> &[Slot; 6] {
        &self.gear
    }

    /// 四件盔甲（脚、腿、胸、头）。
    pub fn armor(&self) -> &[Slot] {
        &self.gear[2..]
    }

    /// `LivingEntity.doHurtEquipment`：`slots` 里的盔甲挨了减护甲之前的 `damage` 点。返回坏了几件。
    /// 物品栏不在手边，先记着，由 [`Self::settle`] 写回去。
    pub fn hurt_armor(&mut self, cause: Cause, damage: f32, slots: std::ops::Range<usize>, random: Random) -> usize {
        let n = (damage / 4.0).max(1.0) as u16;
        let mut broken = 0;
        for k in slots {
            if self.gear[k + 2].as_ref().is_some_and(|s| wears_when_hurt(s, cause)) && self.lose(k + 2, n, random) {
                broken += 1;
            }
        }
        broken
    }

    /// 手里举着挡的那件掉 `n` 点耐久（`BlocksAttacks.hurtBlockingItem`），也由 [`Self::settle`] 写回去。返回坏了没有。
    pub fn wear_hand(&mut self, off: bool, n: u16, random: Random) -> bool {
        self.lose(off as usize, n, random)
    }

    /// `gear` 第 `k` 件掉 `n` 点耐久，返回坏了没有。
    fn lose(&mut self, k: usize, n: u16, random: Random) -> bool {
        let Some(s) = self.gear[k].clone().filter(|s| s.durability() > 0) else { return false };
        let n = durability_change(&s, &self.all, random, n);
        self.pending[k] = Some((s.id, self.pending[k].map_or(0, |p| p.1).saturating_add(n)));
        self.gear[k] = s.wear(n);
        if self.gear[k].is_some() {
            return false;
        }
        self.list.retain(|h| h.slot != EquipmentSlot::ALL[k]);
        self.broke = true;
        true
    }

    /// 把挨打掉的耐久写回物品栏：主手、副手、盔甲四格。这一格已经换了别的就算了。
    pub fn settle(&mut self, main: &mut Slot, off: &mut Slot, armor: &mut [Slot; 4]) {
        let slots = [main, off].into_iter().chain(armor);
        for (pending, slot) in std::mem::take(&mut self.pending).into_iter().zip(slots) {
            if let Some((id, n)) = pending
                && slot.as_ref().is_some_and(|s| s.id == id)
            {
                *slot = slot.take().and_then(|s| s.wear(n));
            }
        }
    }

    /// 自己算着玩的（客户端预测）：掉的耐久不算数。
    pub fn forget_wear(&mut self) {
        self.pending = Default::default();
    }

    /// 玩家手里、身上的东西掉 `n` 点耐久（`ItemStack.hurtAndBreak`）。
    pub fn wear(&self, s: Stack, n: u16, random: Random) -> Slot {
        let n = durability_change(&s, &self.all, random, n);
        s.wear(n)
    }
}

/// 穿着挨打掉不掉耐久：`Equippable.damageOnHurt`（鞘翅是否），`ItemStack.canBeHurtBy`（下界合金的不怕火）。
fn wears_when_hurt(s: &Stack, cause: Cause) -> bool {
    // 整个组件是现拼出来的，只拼一遍
    let field = |t: &Tag, key| t.as_compound()?.get(key).cloned();
    components::get(s, "minecraft:equippable").is_some_and(|t| field(&t, "damage_on_hurt").is_none_or(|t| t.as_i64() != 0))
        && !(cause.is_fire() && components::get(s, "minecraft:damage_resistant").and_then(|t| field(&t, "types")).is_some_and(|t| t.as_str() == Some("#minecraft:is_fire")))
}

/// `EnchantmentHelper.processDurabilityChange`：该掉 `n` 点，附魔（耐久）改过以后掉几点。
pub fn durability_change(s: &Stack, all: &Enchantments, random: Random, n: u16) -> u16 {
    if n == 0 || s.durability() == 0 {
        return n;
    }
    let held = on_item(s, all, EquipmentSlot::MainHand);
    let of = |level| Scene { level, this: None, attacker: None, direct: None, is_direct: false, damage: None, tool: Some(s), active: None };
    held.iter().fold(n as f32, |v, h| h.enchantment.works.change(Value::ItemDamage, &of(h.level), random, v)) as u16
}

/// 见 [`Worn`]，生物用：现算。
pub fn worn(gear: &[Slot; 6], all: &Enchantments) -> Vec<Held> {
    if all.is_empty() {
        return Vec::new();
    }
    EquipmentSlot::ALL.into_iter().zip(gear).filter_map(|(slot, s)| Some(in_slot(s.as_ref()?, all, slot))).flatten().collect()
}

impl Being {
    /// 只知道是什么。
    pub(crate) fn plain(ty: EType) -> Self {
        Being { ty, on_ground: false, on_fire: false, flying: false, gliding: false, in_water: false, riding: false, below: None, motion: DVec3::ZERO, fall: 0.0, ticks: 0 }
    }

    /// 不知道是哪一个玩家。
    pub fn some_player() -> Self {
        Self::plain(EType::Player)
    }

    pub fn kind(k: Kind) -> Self {
        Self::plain(EType::Mob(k))
    }

    pub fn player(p: &Player) -> Self {
        Being { on_ground: p.on_ground, on_fire: p.vitals.fire > 0, flying: p.flying, gliding: p.gliding > 0, in_water: p.water > 0.0, motion: p.pos - p.old_pos, fall: p.fall_distance, ticks: p.tick_count as u64, ..Self::plain(EType::Player) }
    }

    pub fn mob(m: &Mob) -> Self {
        Being { on_ground: m.on_ground, on_fire: m.on_fire(), in_water: m.wet, motion: m.vel, fall: m.fall as f64, ticks: m.ext.as_ref().map_or(0, |e| e.tick_count as u64), ..Self::kind(m.kind) }
    }
}

/// `DamageSource`
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub cause: Cause,
    pub attacker: Option<Being>,
    pub direct: Option<Being>,
}

impl Source {
    /// 近身打的：直接碰到的就是打人的。
    pub fn melee(cause: Cause, attacker: Being) -> Self {
        Source { cause, attacker: Some(attacker), direct: Some(attacker) }
    }

    /// 射中的：直接碰到的是箭。
    pub fn shot(cause: Cause, attacker: Option<Being>) -> Self {
        Source { cause, attacker, direct: Some(Being::plain(EType::Arrow)) }
    }

    /// 只知道伤害的种类：打人的是什么种类能说出来就说。
    pub fn of(cause: Cause) -> Self {
        let by = match cause {
            Cause::PlayerAttack | Cause::PlayerArrow | Cause::Typed(Typed { by: By::Player, .. }) => Some(Being::some_player()),
            c => c.mob().map(Being::kind),
        };
        Source { cause, attacker: by, direct: by.filter(|_| !cause.is_projectile()) }
    }

    /// `Enchantment.damageContext`
    fn scene(&self, level: i32, this: Being) -> Scene<'static> {
        Scene { level, this: Some(this), attacker: self.attacker, direct: self.direct, is_direct: !self.cause.is_projectile(), damage: Some(self.cause.kind_id()), tool: None, active: None }
    }
}

/// `modifyDamage`、`modifyKnockback` 这一类：`list` 里的附魔依次改 `v`。`this` 是挨打的。
pub fn change(list: &[Held], what: Value, this: Being, by: &Source, random: Random, v: f32) -> f32 {
    list.iter().fold(v, |v, h| h.enchantment.works.change(what, &by.scene(h.level, this), random, v))
}

/// `EnchantmentHelper.processEquipmentDropChance`：先算 `victim`（参数 `entity` 身上的），再算打死它的。
/// 26.3 的 `Mob.dropCustomDeathLoot` 传的 `entity` 就是打死它的那个。
pub fn equipment_drop_chance(victim: &[Held], attacker: &[Held], this: Being, by: &Source, random: Random, chance: f32) -> f32 {
    let mut v = chance;
    for (list, side) in [(victim, Target::Victim), (attacker, Target::Attacker)] {
        for h in list {
            for (_, w) in h.enchantment.works.equipment_drops.iter().filter(|d| d.0 == side) {
                if w.fits(&by.scene(h.level, this), random) {
                    v = (w.effect)(h.level, random, v);
                }
            }
        }
    }
    v
}

/// `EnchantmentHelper.isImmuneToDamage`
pub fn immune(list: &[Held], this: Being, by: &Source, random: Random) -> bool {
    list.iter().any(|h| h.enchantment.works.immune(&by.scene(h.level, this), random))
}

/// `getDamageAfterMagicAbsorb` 的后一半：抗性提升减过以后，附魔保护再减。
pub fn after_protection(list: &[Held], this: Being, by: &Source, random: Random, damage: f32) -> f32 {
    if list.is_empty() || damage <= 0.0 || by.cause.bypasses_enchantments() {
        return damage;
    }
    let points = change(list, Value::DamageProtection, this, by, random, 0.0);
    // CombatRules.getDamageAfterMagicAbsorb
    // 数据包写出来的 NaN 当没有保护
    if points > 0.0 { damage * (1.0 - points.clamp(0.0, 20.0) / 25.0) } else { damage }
}

/// `EnchantmentHelper.processAmmoUse`：射一次用掉几个 `ammo`。
pub fn ammo_use(weapon: &Stack, all: &Enchantments, ammo: &Stack, random: Random, n: u16) -> u16 {
    let of = |level| Scene { level, this: None, attacker: None, direct: None, is_direct: false, damage: None, tool: Some(ammo), active: None };
    on_item(weapon, all, EquipmentSlot::MainHand).iter().fold(n as f32, |v, h| h.enchantment.works.change(Value::AmmoUse, &of(h.level), random, v)) as u16
}

/// `EnchantmentHelper.modifyDurabilityToRepairFromXp`：`n` 点经验能修 `s` 几点耐久。
pub fn repair_from_xp(s: &Stack, all: &Enchantments, random: Random, n: i32) -> i32 {
    let of = |level| Scene { level, this: None, attacker: None, direct: None, is_direct: false, damage: None, tool: Some(s), active: None };
    let v = on_item(s, all, EquipmentSlot::MainHand).iter().fold(n as f32, |v, h| h.enchantment.works.change(Value::RepairWithXp, &of(h.level), random, v));
    (v as i32).max(0)
}

/// `EnchantmentHelper.processBlockExperience`：用 `s` 拆方块，给 `n` 点变成几点。
pub fn block_experience(s: &Stack, all: &Enchantments, random: Random, n: i32) -> i32 {
    let of = |level| Scene { level, this: None, attacker: None, direct: None, is_direct: false, damage: None, tool: Some(s), active: None };
    on_item(s, all, EquipmentSlot::MainHand).iter().fold(n as f32, |v, h| h.enchantment.works.change(Value::BlockExperience, &of(h.level), random, v)) as i32
}

/// `EnchantmentHelper.processMobExperience`：`list` 是打死它的身上的，给 `n` 点变成几点。
pub fn mob_experience(list: &[Held], killed: Being, random: Random, n: i32) -> i32 {
    let of = |level| Scene { level, this: Some(killed), attacker: None, direct: None, is_direct: false, damage: None, tool: None, active: None };
    list.iter().fold(n as f32, |v, h| h.enchantment.works.change(Value::MobExperience, &of(h.level), random, v)) as i32
}

/// `EnchantmentHelper.onProjectileSpawned`：刚射出去的箭着火几刻。
pub fn projectile_spawned(weapon: &[Held], random: Random) -> i32 {
    fn ticks(a: &Act, level: i32) -> i32 {
        match a {
            Act::All(l) => l.iter().map(|a| ticks(a, level)).max().unwrap_or(0),
            Act::Ignite(seconds) => (seconds(level) * 20.0).floor() as i32,
            _ => 0,
        }
    }
    let of = |level| Scene { level, this: Some(Being::plain(EType::Arrow)), attacker: None, direct: None, is_direct: false, damage: None, tool: None, active: None };
    let mut fire = 0;
    for h in weapon {
        for w in h.enchantment.works.projectile_spawned.iter().filter(|w| w.fits(&of(h.level), random)) {
            fire = fire.max(ticks(&w.effect, h.level));
        }
    }
    fire
}

/// 打中以后的一件事。
#[derive(Clone, Copy, Debug)]
pub enum After {
    /// 着火几刻。
    Ignite(i32),
    Give(MobEffectInstance),
    /// 伤害算 `owner` 打的。
    Hurt { damage: f32, ty: &'static DamageType },
    /// `owner` 那一格的东西掉这么多耐久。
    Wear(EquipmentSlot, u16),
}

#[derive(Clone, Copy, Debug)]
pub struct Follow {
    /// 附魔在谁身上。
    pub owner: Target,
    /// 落在谁身上。
    pub who: Target,
    pub after: After,
}

/// 附魔的主人：荆棘的伤害算谁的、从哪来。
#[derive(Clone, Copy, Debug)]
pub struct Owner {
    pub by: By,
    pub id: u32,
    pub pos: DVec3,
}

impl Owner {
    /// 伤害的原因；第二个是从哪推过来，标了 `no_knockback` 的不推。
    pub fn cause(&self, ty: &'static DamageType) -> (Cause, Option<DVec3>) {
        (Cause::Typed(Typed { ty, by: self.by }), (!ty.is("no_knockback")).then_some(self.pos))
    }
}

/// `Mth.randomBetween`
fn between(random: Random, [min, max]: [f32; 2]) -> f32 {
    random() * (max - min) + min
}

/// `doPostAttackEffectsWithItemSource`：挨打的 `victim` 身上的先算，再算打人的手里那件 `weapon`（[`in_slot`] 主手的）。
pub fn post_attack(victim: &[Held], weapon: &[Held], this: Being, by: &Source, random: Random) -> Vec<Follow> {
    let mut out = Vec::new();
    for (owner, list) in [(Target::Victim, victim), (Target::Attacker, weapon)] {
        for h in list {
            for (enchanted, who, w) in &h.enchantment.works.post_attack {
                if *enchanted == owner && w.fits(&by.scene(h.level, this), random) {
                    act(&w.effect, h, owner, *who, random, &mut out);
                }
            }
        }
    }
    out
}

/// 附魔给的一个属性修饰符（`EnchantmentAttributeEffect`），名字照 `idForSlot`。
pub fn modifier(m: &Modifier, h: &Held) -> Option<(Attribute, AttributeModifier)> {
    let id = Identifier::parse(&format!("{}/{}", m.id, h.slot.name())).ok()?;
    Some((Attribute::from_id(&m.attribute)?, AttributeModifier { id, amount: (m.amount)(h.level) as f64, operation: ModifierOperation::named(&m.operation)? }))
}

/// 这些附魔一直给的属性（`EnchantmentHelper.forEachModifier`）。
pub fn attributes(list: &[Held]) -> Vec<(Attribute, AttributeModifier)> {
    list.iter().flat_map(|h| h.enchantment.works.attributes.iter().filter_map(|m| modifier(m, h))).collect()
}

/// 踩方块、每刻的效果里落在自己身上的那些：着火、药水效果、伤害、掉耐久。
pub fn afters(a: &Act, h: &Held, random: Random) -> Vec<After> {
    let mut out = Vec::new();
    act(a, h, Target::Victim, Target::Victim, random, &mut out);
    out.into_iter().map(|f| f.after).collect()
}

fn act(a: &Act, h: &Held, owner: Target, who: Target, random: Random, out: &mut Vec<Follow>) {
    let l = h.level;
    let after = match a {
        Act::All(all) => return all.iter().for_each(|a| act(a, h, owner, who, random, out)),
        // igniteForSeconds
        Act::Ignite(seconds) => After::Ignite((seconds(l) * 20.0).floor() as i32),
        Act::Damage { min, max, kind } => After::Hurt { damage: between(random, [min(l), max(l)]), ty: kind },
        Act::Give { effects, duration, amplifier } => {
            if effects.is_empty() {
                return;
            }
            let effect = effects[((random() * effects.len() as f32) as usize).min(effects.len() - 1)];
            // Math.round：加一半再往下取整
            let ticks = (between(random, [duration[0](l), duration[1](l)]) * 20.0 + 0.5).floor() as i32;
            let level = (between(random, [amplifier[0](l), amplifier[1](l)]) + 0.5).floor().clamp(0.0, 255.0);
            After::Give(MobEffectInstance::new(effect, ticks, level as u8))
        }
        Act::Wear(n) => After::Wear(h.slot, n(l).clamp(0.0, 65535.0) as u16),
        // 声音、粒子只在踩方块那边用；别的物品游戏里还没有
        Act::Attribute(_) | Act::ReplaceDisk(_) | Act::Sound(_) | Act::Particles(_) | Act::Other(_) => return,
    };
    out.push(Follow { owner, who, after });
}
