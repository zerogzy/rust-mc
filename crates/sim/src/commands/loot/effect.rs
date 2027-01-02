//! 附魔的效果组件（openspec 变更 enchantment-effects design.md D1、D2），照原版 26.3 `EnchantmentEffectComponents`、
//! `ConditionalEffect`、`effects/*`。
//!
//! 读附魔时解释成闭包。条件只看一份快照 [`Scene`]：打人、挨打的路径上没有命令的 `Ctx`。写得对不对照样用战利品条件的那一套查，
//! 所以写错了和原版一样整种附魔读不出来；写得对、但快照里没有的条件算不了，那一条效果不起作用，写警告。

use super::disk::{Disk, Noise, Sparks};
use super::ench::{Leveled, leveled};
use super::predicate::opt_doubles;
use super::read::{P, R, boolean, float, id, list, map, need, opt, string, unknown};
use crate::commands::entity::EType;
use crate::commands::item_test::ItemPredicate;
use crate::commands::nbt::{Compound, Tag};
use crate::damage_type::DamageType;
use crate::item::Stack;
use crate::vitals::Effect;
use glam::DVec3;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use world::BlockId;

/// 随机源：每次给 0 到 1（不含）的数。
pub type Random<'a> = &'a mut dyn FnMut() -> f32;

/// 条件看得到的一个实体。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Being {
    pub(crate) ty: EType,
    pub on_ground: bool,
    pub on_fire: bool,
    pub flying: bool,
    pub gliding: bool,
    pub in_water: bool,
    /// 骑着东西。
    pub riding: bool,
    /// 脚下影响走路的那一格（`getBlockPosBelowThatAffectsMyMovement`）。
    pub below: Option<BlockId>,
    /// 一刻走多少（`getKnownMovement`）、已经落了多高。
    pub motion: DVec3,
    pub fall: f64,
    /// 活了多少刻（`tickCount`）。
    pub ticks: u64,
}

/// 算效果那一刻的情形（`LootContext`）。
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a> {
    pub level: i32,
    /// `this`：挨打的，或者穿着、拿着附魔的。
    pub this: Option<Being>,
    pub attacker: Option<Being>,
    /// 直接碰到的，箭打的时候是箭。
    pub direct: Option<Being>,
    /// 直接碰到的就是打人的（`DamageSource.isDirect`）。
    pub is_direct: bool,
    /// 伤害种类的完整 id。
    pub damage: Option<&'a str>,
    pub tool: Option<&'a Stack>,
    /// 踩方块的效果现在是不是开着。
    pub active: Option<bool>,
}

type Test = Arc<dyn Fn(&Scene, Random) -> bool + Send + Sync>;
type BeingTest = Arc<dyn Fn(&Being) -> bool + Send + Sync>;
/// `EnchantmentValueEffect.process`
type Change = Arc<dyn Fn(i32, Random, f32) -> f32 + Send + Sync>;

/// 带条件的一条。
#[derive(Clone)]
pub struct When<T> {
    test: Option<Test>,
    pub effect: T,
}

impl<T> When<T> {
    pub fn fits(&self, s: &Scene, random: Random) -> bool {
        self.test.as_ref().is_none_or(|t| t(s, random))
    }
}

/// `EnchantmentTarget`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Attacker,
    DamagingEntity,
    Victim,
}

impl Target {
    fn read(t: &Tag) -> R<Self> {
        Ok(match string(t)?.as_str() {
            "attacker" => Target::Attacker,
            "damaging_entity" => Target::DamagingEntity,
            "victim" => Target::Victim,
            k => return Err(format!("Unknown element name:{k}")),
        })
    }
}

/// `EnchantmentAttributeEffect`
#[derive(Clone)]
pub struct Modifier {
    pub id: String,
    pub attribute: String,
    pub amount: Leveled,
    pub operation: String,
}

/// `EnchantmentEntityEffect`、`EnchantmentLocationBasedEffect`
#[derive(Clone)]
pub enum Act {
    All(Vec<Act>),
    /// 着火几秒。
    Ignite(Leveled),
    Damage { min: Leveled, max: Leveled, kind: &'static DamageType },
    /// 随机一种；时长是秒。
    Give { effects: Vec<Effect>, duration: [Leveled; 2], amplifier: [Leveled; 2] },
    /// 附着它的那件掉多少耐久。
    Wear(Leveled),
    Attribute(Modifier),
    /// 换掉脚边一片方块。
    ReplaceDisk(Arc<Disk>),
    Sound(Arc<Noise>),
    Particles(Arc<Sparks>),
    /// 认得，但用得到它的物品游戏里还没有（三叉戟、重锤、矛）。
    Other(String),
}

/// 改一个数的那些组件里，引擎用得到的。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    DamageProtection,
    Damage,
    Knockback,
    ItemDamage,
    AmmoUse,
    RepairWithXp,
    BlockExperience,
    MobExperience,
}

/// 一种附魔的全部效果。
#[derive(Clone, Default)]
pub struct Effects {
    values: BTreeMap<Value, Vec<When<Change>>>,
    immunity: Vec<When<()>>,
    /// (附在谁身上时算, 落在谁身上, 效果)
    pub post_attack: Vec<(Target, Target, When<Act>)>,
    pub location_changed: Vec<When<Act>>,
    pub tick: Vec<When<Act>>,
    pub projectile_spawned: Vec<When<Act>>,
    /// 改怪物身上装备掉落的概率：(附在谁身上时算, 效果)。
    pub equipment_drops: Vec<(Target, When<Change>)>,
    pub attributes: Vec<Modifier>,
    pub prevent_equipment_drop: bool,
    pub prevent_armor_change: bool,
    /// 快照算不了、所以不起作用的。
    pub missed: Vec<String>,
    /// 打中以后的效果里引擎不做的有几条。
    pub idle: usize,
}

impl fmt::Debug for Effects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Effects({:?})", self.values.keys())
    }
}

impl Act {
    /// 引擎一点也做不了：用得到它的物品游戏里还没有。光有声音、粒子不算做得了。
    fn idle(&self) -> bool {
        match self {
            Act::All(l) => l.iter().any(Act::idle) && l.iter().all(|a| a.idle() || matches!(a, Act::Sound(_) | Act::Particles(_))),
            a => matches!(a, Act::Other(_)),
        }
    }
}

impl Effects {
    /// `Enchantment.applyEffects`：条件对得上的依次改 `v`。
    pub fn change(&self, what: Value, s: &Scene, random: Random, mut v: f32) -> f32 {
        for w in self.values.get(&what).into_iter().flatten() {
            if w.fits(s, random) {
                v = (w.effect)(s.level, random, v);
            }
        }
        v
    }

    pub fn has(&self, what: Value) -> bool {
        self.values.contains_key(&what)
    }

    /// `Enchantment.isImmuneToDamage`
    pub fn immune(&self, s: &Scene, random: Random) -> bool {
        self.immunity.iter().any(|w| w.fits(s, random))
    }
}

/// `RandomSource.nextGaussian`（`MarsagliaPolarGaussian`）
fn gaussian(random: Random) -> f64 {
    loop {
        let (x, y) = (2.0 * random() as f64 - 1.0, 2.0 * random() as f64 - 1.0);
        let r = x * x + y * y;
        if r < 1.0 && r != 0.0 {
            return x * (-2.0 * r.ln() / r).sqrt();
        }
    }
}

/// `RemoveBinomial.process`
fn remove_binomial(p: f32, random: Random, n: f32) -> f32 {
    let drop = if n > 128.0 && n * p >= 20.0 && n * (1.0 - p) >= 20.0 {
        let sigma = (n * p * (1.0 - p)).sqrt() as f64;
        (((n * p).floor() as f64 + gaussian(random) * sigma).round() as i32).clamp(0, n as i32)
    } else {
        (0..n.ceil().max(0.0) as i32).filter(|_| random() < p).count() as i32
    };
    n - drop as f32
}

/// 快照算不了的：说清是哪一项。
enum Miss {
    Wrong(String),
    Unknown(String),
}

impl From<String> for Miss {
    fn from(e: String) -> Self {
        Miss::Wrong(e)
    }
}

/// `EnchantmentAttributeEffect`
fn modifier(c: &Compound) -> R<Modifier> {
    let operation = string(need(c, "operation")?)?;
    if !["add_value", "add_multiplied_base", "add_multiplied_total"].contains(&operation.as_str()) {
        return Err(format!("Unknown element name:{operation}"));
    }
    Ok(Modifier { id: id(need(c, "id")?)?, attribute: id(need(c, "attribute")?)?, amount: leveled(need(c, "amount")?)?, operation })
}

/// `effects` 里的 `attributes`。
fn modifiers(t: &Tag) -> R<Vec<Modifier>> {
    list(t)?.iter().map(|t| modifier(map(t)?)).collect()
}

/// 客户端用得到的效果：只有属性，提示框里要写。别的不看，也不管写得对不对，服务端查过了。
/// 名字带命名空间和不带的都写了时，和服务端一样算后一条。
pub(crate) fn shown(c: &Compound) -> R<Effects> {
    let attributes = c.iter().filter(|(k, _)| crate::commands::full_id(k) == "minecraft:attributes").last().map(|(_, t)| modifiers(t)).transpose()?;
    Ok(Effects { attributes: attributes.unwrap_or_default(), ..Effects::default() })
}

impl P<'_> {
    /// 附魔的 `effects`。
    pub(super) fn effects(&self, c: &Compound) -> R<Effects> {
        let mut out = Effects::default();
        for (k, t) in c {
            let full = crate::commands::full_id(k);
            let name = full.strip_prefix("minecraft:").unwrap_or(&full);
            let missed = &mut out.missed;
            match name {
                "damage_protection" => _ = out.values.insert(Value::DamageProtection, self.whens(t, missed, Self::change)?),
                "damage" => _ = out.values.insert(Value::Damage, self.whens(t, missed, Self::change)?),
                "knockback" => _ = out.values.insert(Value::Knockback, self.whens(t, missed, Self::change)?),
                "item_damage" => _ = out.values.insert(Value::ItemDamage, self.whens(t, missed, Self::change)?),
                "ammo_use" => _ = out.values.insert(Value::AmmoUse, self.whens(t, missed, Self::change)?),
                "repair_with_xp" => _ = out.values.insert(Value::RepairWithXp, self.whens(t, missed, Self::change)?),
                "block_experience" => _ = out.values.insert(Value::BlockExperience, self.whens(t, missed, Self::change)?),
                "mob_experience" => _ = out.values.insert(Value::MobExperience, self.whens(t, missed, Self::change)?),
                "damage_immunity" => out.immunity = self.whens(t, missed, |_, t| map(t).map(|_| ()))?,
                "post_attack" => {
                    for t in list(t)? {
                        let c = map(t)?;
                        let (enchanted, affected) = (Target::read(need(c, "enchanted")?)?, Target::read(need(c, "affected")?)?);
                        // 做不了的效果，条件算不算得了没有关系
                        let own = &mut Vec::new();
                        let w = self.when(t, own, &Self::act)?;
                        if !self.act(need(c, "effect")?)?.idle() {
                            missed.append(own);
                            out.post_attack.extend(w.map(|w| (enchanted, affected, w)));
                        } else {
                            out.idle += 1;
                        }
                    }
                }
                "location_changed" => out.location_changed = self.whens(t, missed, Self::act)?,
                "tick" => out.tick = self.whens(t, missed, Self::act)?,
                "projectile_spawned" => out.projectile_spawned = self.whens(t, missed, Self::act)?,
                "attributes" => out.attributes = modifiers(t)?,
                "prevent_equipment_drop" => out.prevent_equipment_drop = map(t).map(|_| true)?,
                "prevent_armor_change" => out.prevent_armor_change = map(t).map(|_| true)?,
                "equipment_drops" => {
                    for t in list(t)? {
                        let enchanted = Target::read(need(map(t)?, "enchanted")?)?;
                        out.equipment_drops.extend(self.when(t, missed, &Self::change)?.map(|w| (enchanted, w)));
                    }
                }
                // 物品游戏里还没有的效果
                "armor_effectiveness" | "smash_damage_per_fallen_block" | "post_piercing_attack" | "hit_block"
                | "projectile_piercing" | "projectile_spread" | "projectile_count" | "trident_return_acceleration" | "trident_spin_attack_strength" | "trident_sound"
                | "fishing_time_reduction" | "fishing_luck_bonus" | "crossbow_charge_time" | "crossbow_charging_sounds" => {}
                _ => return unknown("enchantment_effect_component_type", &full),
            }
        }
        Ok(out)
    }

    /// `ConditionalEffect` 的列表；条件算不了的那几条不要，记进 `missed`。
    fn whens<T>(&self, t: &Tag, missed: &mut Vec<String>, read: impl Fn(&Self, &Tag) -> R<T>) -> R<Vec<When<T>>> {
        Ok(list(t)?.iter().map(|t| self.when(t, missed, &read)).collect::<R<Vec<_>>>()?.into_iter().flatten().collect())
    }

    fn when<T>(&self, t: &Tag, missed: &mut Vec<String>, read: &impl Fn(&Self, &Tag) -> R<T>) -> R<Option<When<T>>> {
        let c = map(t)?;
        let effect = read(self, need(c, "effect")?)?;
        let Some(t) = c.get("requirements") else { return Ok(Some(When { test: None, effect })) };
        // 写得对不对
        self.cond(t)?;
        match self.scene_test(t) {
            Ok(f) => Ok(Some(When { test: Some(f), effect })),
            Err(Miss::Wrong(e)) => Err(e),
            Err(Miss::Unknown(what)) => {
                missed.push(what);
                Ok(None)
            }
        }
    }

    /// `EnchantmentValueEffect`
    fn change(&self, t: &Tag) -> R<Change> {
        let c = map(t)?;
        let value = |k: &str| self.leveled(need(c, k)?);
        Ok(match self.kind(c, "type")?.as_str() {
            "add" => {
                let v = value("value")?;
                Arc::new(move |l, _, n| n + v(l))
            }
            "set" => {
                let v = value("value")?;
                Arc::new(move |l, _, _| v(l))
            }
            "multiply" => {
                let v = value("factor")?;
                Arc::new(move |l, _, n| n * v(l))
            }
            "remove_binomial" => {
                let p = value("chance")?;
                Arc::new(move |l, random, n| remove_binomial(p(l), random, n))
            }
            "exponential" => {
                let (base, power) = (value("base")?, value("exponent")?);
                Arc::new(move |l, _, n| (n as f64 * (base(l) as f64).powf(power(l) as f64)) as f32)
            }
            "all_of" => {
                let all = list(need(c, "effects")?)?.iter().map(|t| self.change(t)).collect::<R<Vec<_>>>()?;
                Arc::new(move |l, random, n| {
                    let mut v = n;
                    for f in &all {
                        v = f(l, random, v);
                    }
                    v
                })
            }
            k => return unknown("enchantment_value_effect_type", k),
        })
    }

    fn damage_kind(&self, id: &str) -> R<&'static DamageType> {
        self.book.loot.damage_type(id).ok_or_else(|| format!("Failed to get element {id}"))
    }

    /// `EnchantmentEntityEffect`
    fn act(&self, t: &Tag) -> R<Act> {
        let c = map(t)?;
        let value = |k: &str| self.leveled(need(c, k)?);
        Ok(match self.kind(c, "type")?.as_str() {
            "all_of" => Act::All(list(need(c, "effects")?)?.iter().map(|t| self.act(t)).collect::<R<_>>()?),
            "ignite" => Act::Ignite(value("duration")?),
            "damage_entity" => Act::Damage { min: value("min_damage")?, max: value("max_damage")?, kind: self.damage_kind(&id(need(c, "damage_type")?)?)? },
            "apply_mob_effect" => Act::Give {
                effects: self.set("mob_effect", need(c, "to_apply")?)?.iter().map(|e| crate::commands::args::effect(e).ok_or_else(|| format!("引擎没有状态效果 {e}"))).collect::<R<_>>()?,
                duration: [value("min_duration")?, value("max_duration")?],
                amplifier: [value("min_amplifier")?, value("max_amplifier")?],
            },
            "change_item_damage" => Act::Wear(value("amount")?),
            "attribute" => Act::Attribute(modifier(c)?),
            // 引擎做不了的写法当成没有
            k @ "replace_disk" => self.disk(c)?.map_or_else(|| Act::Other(k.to_string()), Act::ReplaceDisk),
            k @ "play_sound" => self.noise(c)?.map_or_else(|| Act::Other(k.to_string()), Act::Sound),
            k @ "spawn_particles" => self.sparks(c)?.map_or_else(|| Act::Other(k.to_string()), Act::Particles),
            k @ ("apply_exhaustion" | "apply_impulse" | "explode" | "replace_block" | "run_function" | "set_block_properties" | "summon_entity") => Act::Other(k.to_string()),
            k => return unknown("enchantment_entity_effect_type", k),
        })
    }

    // ---------------- 条件 ----------------

    /// 战利品条件，只看快照。写得对不对已经查过了。
    fn scene_test(&self, t: &Tag) -> Result<Test, Miss> {
        let Tag::Compound(c) = t else { return Err(Miss::Unknown(format!("引用别的谓词 {t}"))) };
        let terms = || -> Result<Vec<Test>, Miss> { list(need(c, "terms")?)?.iter().map(|t| self.scene_test(t)).collect() };
        let kind = self.kind(c, "type")?;
        Ok(match kind.as_str() {
            "inverted" => {
                let f = self.scene_test(need(c, "term")?)?;
                Arc::new(move |s, random| !f(s, random))
            }
            "all_of" => {
                let all = terms()?;
                Arc::new(move |s, random| all.iter().all(|f| f(s, random)))
            }
            "any_of" => {
                let all = terms()?;
                Arc::new(move |s, random| all.iter().any(|f| f(s, random)))
            }
            "random_chance" => {
                let chance = self.chance(need(c, "chance")?)?;
                Arc::new(move |s, random| random() < chance(s.level))
            }
            "enchantment_active_check" => {
                let want = boolean(need(c, "active")?)?;
                Arc::new(move |s, _| s.active == Some(want))
            }
            "match_tool" => {
                let test = opt(c, "predicate", |t| ItemPredicate::read(t, self.book))?;
                Arc::new(move |s, _| s.tool.is_some_and(|x| test.as_ref().is_none_or(|t| t.has(x))))
            }
            "damage_source_properties" => match c.get("predicate") {
                Some(t) => self.damage_scene(map(t)?)?,
                None => Arc::new(|s, _| s.damage.is_some()),
            },
            "entity_properties" => {
                let who = string(need(c, "entity")?)?;
                let pick: fn(&Scene) -> Option<Being> = match who.as_str() {
                    "this" => |s| s.this,
                    "attacker" => |s| s.attacker,
                    "direct_attacker" => |s| s.direct,
                    _ => return Err(Miss::Unknown(format!("entity_properties 的 {who}"))),
                };
                let test = c.get("predicate").map(|t| self.being_test(map(t)?)).transpose()?;
                Arc::new(move |s, _| test.as_ref().is_none_or(|f| pick(s).is_some_and(|b| f(&b))))
            }
            k => return Err(Miss::Unknown(k.to_string())),
        })
    }

    /// 几率：一个数，或者 `enchantment_level`。
    fn chance(&self, t: &Tag) -> Result<Leveled, Miss> {
        if t.as_f64().is_some() {
            let v = float(t)?;
            return Ok(Arc::new(move |_| v));
        }
        let Tag::Compound(c) = t else { return Err(Miss::Unknown(format!("random_chance 的 {t}"))) };
        match self.kind(c, "type")?.as_str() {
            "enchantment_level" => Ok(self.leveled(need(c, "amount")?)?),
            k => Err(Miss::Unknown(format!("random_chance 的 {k}"))),
        }
    }

    fn damage_scene(&self, c: &Compound) -> Result<Test, Miss> {
        let mut tags = Vec::new();
        for t in opt(c, "tags", |t| Ok(list(t)?.to_vec()))?.unwrap_or_default() {
            let c = map(&t)?;
            tags.push((self.set("damage_type", need(c, "id")?)?, boolean(need(c, "expected")?)?));
        }
        let being = |k: &str| c.get(k).map(|t| self.being_test(map(t)?)).transpose();
        let (direct, source) = (being("direct_entity")?, being("source_entity")?);
        let is_direct = opt(c, "is_direct", boolean)?;
        Ok(Arc::new(move |s, _| {
            let Some(kind) = s.damage else { return false };
            let ok = |t: &Option<BeingTest>, b: Option<Being>| t.as_ref().is_none_or(|t| b.is_some_and(|b| t(&b)));
            tags.iter().all(|(l, want)| l.iter().any(|x| x == kind) == *want) && ok(&direct, s.direct) && ok(&source, s.attacker) && is_direct.is_none_or(|v| v == s.is_direct)
        }))
    }

    /// `EntityPredicate` 里快照有的那些项。
    fn being_test(&self, c: &Compound) -> Result<BeingTest, Miss> {
        let mut all: Vec<BeingTest> = Vec::new();
        for (k, t) in c {
            let full = crate::commands::full_id(k);
            all.push(match full.strip_prefix("minecraft:").unwrap_or(&full) {
                "entity_type" => {
                    let mut set = Vec::new();
                    let mut ids = Vec::new();
                    for id in super::read::ids(t)? {
                        match id.strip_prefix('#') {
                            Some(tag) => ids.extend(self.book.kind_ids(tag).ok_or_else(|| format!("Missing tag: '{tag}' in 'minecraft:entity_type'"))?),
                            None => {
                                EType::parse(&id).map_err(|()| format!("Failed to get element {id}"))?;
                                ids.push(id);
                            }
                        }
                    }
                    for id in ids {
                        set.extend(if id == "minecraft:arrow" { Some(EType::Arrow) } else { EType::parse(&id).ok().flatten() });
                    }
                    Arc::new(move |b| set.contains(&b.ty))
                }
                "flags" => self.being_flags(map(t)?)?,
                "vehicle" if map(t)?.is_empty() => Arc::new(|b| b.riding),
                "movement_affected_by" if map(t)?.keys().eq(["block"]) => {
                    let test = self.block_test(need(map(t)?, "block")?)?;
                    if test.needs_entity() {
                        return Err(Miss::Unknown("movement_affected_by 的方块实体".into()));
                    }
                    Arc::new(move |b| b.below.is_some_and(|x| test.state(x)))
                }
                // `MovementPredicate.matches`：按一秒走多少比
                "movement" => {
                    let c = map(t)?;
                    let axis = [opt_doubles(c, "x")?, opt_doubles(c, "y")?, opt_doubles(c, "z")?];
                    let (speed, flat, up, fall) = (opt_doubles(c, "speed")?, opt_doubles(c, "horizontal_speed")?, opt_doubles(c, "vertical_speed")?, opt_doubles(c, "fall_distance")?);
                    Arc::new(move |b| {
                        let v = b.motion * 20.0;
                        axis.iter().zip(v.to_array()).all(|(b, v)| b.has(v)) && speed.has_square(v.length_squared()) && flat.has_square(v.x * v.x + v.z * v.z) && up.has(v.y.abs()) && fall.has(b.fall)
                    })
                }
                "periodic_tick" => {
                    let n = super::read::int(t)?;
                    if n < 1 {
                        return Err(Miss::Wrong(format!("Value must be positive: {n}")));
                    }
                    Arc::new(move |b| b.ticks % n as u64 == 0)
                }
                k => return Err(Miss::Unknown(format!("entity_properties 的 {k}"))),
            });
        }
        Ok(Arc::new(move |b| all.iter().all(|f| f(b))))
    }

    fn being_flags(&self, c: &Compound) -> Result<BeingTest, Miss> {
        let mut all: Vec<(fn(&Being) -> bool, bool)> = Vec::new();
        for (k, t) in c {
            let get: fn(&Being) -> bool = match k.as_str() {
                "is_on_ground" => |b| b.on_ground,
                "is_on_fire" => |b| b.on_fire,
                "is_flying" => |b| b.flying || b.gliding,
                "is_fall_flying" => |b| b.gliding,
                "is_in_water" => |b| b.in_water,
                _ => return Err(Miss::Unknown(format!("flags 的 {k}"))),
            };
            all.push((get, boolean(t)?));
        }
        Ok(Arc::new(move |b| all.iter().all(|(get, want)| get(b) == *want)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 按次序给的随机数，用完了从头来。
    fn fixed(l: &'static [f32]) -> impl FnMut() -> f32 {
        let mut i = 0;
        move || {
            i += 1;
            l[(i - 1) % l.len()]
        }
    }

    /// 有做得了的就不算做不了。
    #[test]
    fn idle_acts() {
        let (other, sound) = (|| Act::Other("explode".into()), || Act::Sound(Arc::new(Noise::silent())));
        assert!(other().idle() && Act::All(vec![other(), sound()]).idle());
        assert!(!sound().idle() && !Act::All(vec![sound()]).idle(), "只有声音的照样要算条件");
        assert!(!Act::All(vec![other(), Act::Ignite(Arc::new(|_| 1.0))]).idle());
    }

    /// `RemoveBinomial.process`：小的一个个掷，大的用正态分布，两种平均都是 n × p。
    #[test]
    fn remove_binomial_both_ways() {
        assert_eq!(remove_binomial(0.5, &mut fixed(&[0.4, 0.6]), 4.0), 2.0);
        assert_eq!(remove_binomial(0.0, &mut fixed(&[0.0]), 4.0), 4.0, "小于才算");
        let mut x = 0x2545_f491_4f6c_dd1du64;
        let mut random = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 40) as f32 / (1u64 << 24) as f32
        };
        let left: f32 = (0..400).map(|_| remove_binomial(0.75, &mut random, 1000.0)).sum::<f32>() / 400.0;
        // 一次的标准差约 13.7，四百次平均的约 0.7
        assert!((left - 250.0).abs() < 3.5, "{left}");
    }
}
