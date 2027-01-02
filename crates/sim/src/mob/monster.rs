// 照抄原版 26.3 net/minecraft/world/entity/monster/Monster.java 的 checkMonsterSpawnRules、isDarkEnoughToSpawn、updateNoActionTime，
// net/minecraft/world/entity/Mob.java 的 checkDespawn、finalizeSpawn、burnUndead、isSunBurnTick、dropCustomDeathLoot，
// net/minecraft/world/entity/Entity.java 的 baseTick（着火那几段）、igniteForTicks，net/minecraft/world/DifficultyInstance.java
// 改动：写成 `Mobs`、`Mob` 的方法；区块有人待过多久引擎没有记，按 0 算（openspec 变更 vanilla-extra-mobs design.md D5）

//! 怪物用的框架：暗处生成、放下来时的随机、走远消失、着火和日晒、手里的东西（openspec 变更 vanilla-extra-mobs，design.md D4～D8）。

use super::attributes::{AttributeModifier, ModifierOperation};
use super::ext::Ext;
use super::types::{self, Attribute, SpawnCtx};
use super::{Env, Kind, Land, Mob, Mobs, flag};
use crate::armor::SADDLE;
use crate::attribute::BURNING_TIME;
use crate::enchantment::Enchantments;
use crate::enchantment_helper::After;
use crate::entity_inside::{Cauldron, in_cauldron};
use crate::gamerules::Difficulty;
use crate::hooks::Why;
use crate::item::{Slot, Stack};
use crate::level::{Event, View};
use crate::effect::MobEffectInstance;
use crate::vitals::{Cause, Effect};
use glam::{DVec3, IVec3};
use std::any::Any;
use std::collections::HashSet;
use std::sync::{Arc, OnceLock};
use world::Identifier;

/// 每个区块几刻记一次待了多久。
const INHABIT_EVERY: u64 = 20;

// ---------------- 生成 ----------------

/// `Monster.checkMonsterSpawnRules`：够暗才行。和平难度、规则 `spawn_monsters` 引擎先看过了，脚下能不能站由放置类型管。
pub fn check_monster_spawn_rules(c: &SpawnCtx) -> bool {
    is_dark_enough_to_spawn(c)
}

/// `Mob.checkMobSpawnRules`：脚下的方块站得住。
pub fn check_mob_spawn_rules(c: &SpawnCtx) -> bool {
    super::natural::valid_floor(c.kind, c.below)
}

/// `Monster.checkSurfaceMonstersSpawnRules`：还要看得见天。
pub fn check_surface_monsters_spawn_rules(c: &SpawnCtx) -> bool {
    check_monster_spawn_rules(c) && c.can_see_sky(c.pos)
}

/// `Monster.isDarkEnoughToSpawn`，数值是主世界的（`monster_spawn_block_light_limit` 0，`monster_spawn_light_level` 0 到 7 均匀）。
fn is_dark_enough_to_spawn(c: &SpawnCtx) -> bool {
    if c.sky_light as i32 > c.random_int(32) || c.block_light > 0 {
        return false;
    }
    let dark = if c.thundering { 10 } else { c.sky_darken };
    c.sky_light.saturating_sub(dark).max(c.block_light) as i32 <= c.random_int(8)
}

/// 一格有多亮，`l` = 亮度等级（`LevelReader.getLightLevelDependentMagicValue`，环境光 0 的维度）。
pub(super) fn brightness(l: u8) -> f32 {
    let l = l as f32 / 15.0;
    l / (4.0 - 3.0 * l)
}

/// 区域难度（`DifficultyInstance`）。
#[derive(Clone, Copy, Debug)]
pub struct DifficultyInstance {
    base: Difficulty,
    effective: f32,
}

impl DifficultyInstance {
    /// `total` = 世界的时刻，`local` = 这个区块有人待过几刻，`moon` = 月亮多亮（0..1）。
    pub fn new(base: Difficulty, total: i64, local: i64, moon: f32) -> Self {
        let effective = if base == Difficulty::Peaceful {
            0.0
        } else {
            let global = ((total as f32 - 72_000.0) / 1_440_000.0).clamp(0.0, 1.0) * 0.25;
            let mut near = (local as f32 / 3_600_000.0).clamp(0.0, 1.0) * if base == Difficulty::Hard { 1.0 } else { 0.75 };
            near += (moon * 0.25).clamp(0.0, global);
            if base == Difficulty::Easy {
                near *= 0.5;
            }
            base.id() as f32 * (0.75 + global + near)
        };
        Self { base, effective }
    }

    /// `getDifficulty`
    pub fn difficulty(&self) -> Difficulty {
        self.base
    }

    /// `getEffectiveDifficulty`
    pub fn effective_difficulty(&self) -> f32 {
        self.effective
    }

    /// `getSpecialMultiplier`：0..1。
    pub fn special_multiplier(&self) -> f32 {
        ((self.effective - 2.0) / 2.0).clamp(0.0, 1.0)
    }
}

/// 一群里各只共用的（`SpawnGroupData`）：第一只放进去，后面的读。
pub type GroupData = Option<Box<dyn Any + Send>>;

/// 刚放下一只时给实体类的（`Mob.finalizeSpawn` 的参数）。
pub struct SpawnFinish<'a> {
    mobs: &'a mut Mobs,
    mob: &'a mut Mob,
    pub difficulty: DifficultyInstance,
    /// `EntitySpawnReason`
    pub reason: Why,
    pub group: &'a mut GroupData,
}

impl<'a> SpawnFinish<'a> {
    pub(super) fn new(mobs: &'a mut Mobs, mob: &'a mut Mob, difficulty: DifficultyInstance, reason: Why, group: &'a mut GroupData) -> Self {
        Self { mobs, mob, difficulty, reason, group }
    }
}

impl SpawnFinish<'_> {
    pub fn mob(&self) -> &Mob {
        self.mob
    }

    pub fn mob_mut(&mut self) -> &mut Mob {
        self.mob
    }

    /// `Mob.finalizeSpawn`：看多远差一点点，二十只里一只左撇子。变身（`convert_to`）不自动做，原版接着调 `finalizeSpawn` 的自己调。
    pub fn finalize_mob(&mut self) {
        let bonus = self.mobs.triangle(0.0, 0.114_850_000_000_000_01);
        let left = self.mobs.f() < 0.05;
        self.mob.set(flag::LEFT_HANDED, left);
        self.add_permanent_modifier(Attribute::FollowRange, "minecraft:random_spawn_bonus", bonus, ModifierOperation::AddMultipliedBase);
    }

    /// 一群里的另一只（`SpawnGroupData` 里记着编号的）。
    pub fn other_mut(&mut self, id: u32) -> Option<&mut Mob> {
        self.mobs.get_mut(id)
    }

    /// `random.nextFloat()`
    pub fn random_float(&mut self) -> f32 {
        self.mobs.f()
    }

    /// `random.nextInt(n)`
    pub fn random_int(&mut self, n: i32) -> i32 {
        self.mobs.n(n.max(1) as u32) as i32
    }

    /// `random.triangle(mode, deviation)`
    pub fn triangle(&mut self, mode: f64, deviation: f64) -> f64 {
        self.mobs.triangle(mode, deviation)
    }

    /// 加一个效果（`addEffect`），`duration` 是 -1 的不会完。
    pub fn add_effect(&mut self, effect: Effect, duration: i32, amplifier: u8) {
        self.mob.effects.retain(|x| x.effect != effect);
        self.mob.effects.push(MobEffectInstance::new(effect, duration, amplifier));
    }

    /// 往 `slot` 放一件原版物品，注册表里没有的不放。
    pub fn equip(&mut self, slot: EquipmentSlot, item: &str) {
        if let Some(s) = Stack::named(item, 1) {
            self.mob.set_item_slot(slot, Some(s));
        }
    }

    /// `Mob.populateDefaultEquipmentSlots`：按区域难度穿盔甲。
    pub fn populate_default_equipment_slots(&mut self) {
        if self.random_float() >= 0.15 * self.difficulty.special_multiplier() {
            return;
        }
        let mut kind = self.random_int(3) as usize;
        for _ in 0..3 {
            if self.random_float() < 0.1087 {
                kind += 1;
            }
        }
        let partial = if self.difficulty.difficulty() == Difficulty::Hard { 0.1 } else { 0.25 };
        let material = ["leather", "copper", "golden", "chainmail", "iron", "diamond"][kind];
        // EQUIPMENT_POPULATION_ORDER
        let order = [(EquipmentSlot::Head, "helmet"), (EquipmentSlot::Chest, "chestplate"), (EquipmentSlot::Legs, "leggings"), (EquipmentSlot::Feet, "boots")];
        for (k, (slot, piece)) in order.into_iter().enumerate() {
            if k > 0 && self.random_float() < partial {
                break;
            }
            if self.mob.item_by_slot(slot).is_none() {
                self.equip(slot, &format!("{material}_{piece}"));
            }
        }
    }

    /// `Mob.populateDefaultEquipmentEnchantments`：手里的和每件盔甲按区域难度附魔，照附魔提供器
    /// `minecraft:mob_spawn_equipment`。没有登记附魔的什么都不做，随机数也不取。
    pub fn populate_default_equipment_enchantments(&mut self) {
        let all = self.mobs.enchantments.clone();
        if all.is_empty() {
            return;
        }
        self.enchant_spawned_equipment(&all, EquipmentSlot::MainHand, 0.25);
        for slot in [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head] {
            self.enchant_spawned_equipment(&all, slot, 0.5);
        }
    }

    fn enchant_spawned_equipment(&mut self, all: &crate::enchantment::Enchantments, slot: EquipmentSlot, chance: f32) {
        let k = self.difficulty.special_multiplier();
        let Some(mut s) = self.mob.item_by_slot(slot) else { return };
        if self.random_float() >= chance * k {
            return;
        }
        let Some(p) = all.providers.get(crate::enchantment_provider::MOB_SPAWN_EQUIPMENT) else { return };
        p.enchant(&mut s, all, &mut levelgen::RandomSource::legacy(self.mobs.u64() as i64), k);
        self.mob.set_item_slot(slot, Some(s));
    }

    /// 加一个随存档的修饰符，同一个 id 的换掉（`addOrReplacePermanentModifier`）。
    pub fn add_permanent_modifier(&mut self, a: Attribute, id: &str, amount: f64, operation: ModifierOperation) {
        self.mob.add_modifier(a, AttributeModifier { id: Identifier::parse(id).expect("修饰符的 id 写错了"), amount, operation }, true);
    }
}

impl Mobs {
    /// `random.triangle(mode, deviation)`
    pub(super) fn triangle(&mut self, mode: f64, deviation: f64) -> f64 {
        mode + deviation * (self.f() as f64 - self.f() as f64)
    }

    /// `ServerLevel.getCurrentDifficultyAt`（design.md D11）。
    pub fn difficulty_at(&self, pos: DVec3) -> DifficultyInstance {
        // `DimensionType.MOON_BRIGHTNESS_PER_PHASE`
        const MOON: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        let clock = self.hs.world.clock;
        let local = self.inhabited.get(&(pos.x.floor() as i32 >> 4, pos.z.floor() as i32 >> 4)).copied().unwrap_or(0);
        DifficultyInstance::new(self.world.difficulty, clock, local as i64, MOON[clock.div_euclid(24_000).rem_euclid(8) as usize])
    }

    /// 编号是 `id` 的刚放下来（`finalizeSpawn`）：实体类登记了的才调，公共的那一段（`Mob.finalizeSpawn`）也只给它们做。
    pub fn finalize_spawn(&mut self, id: u32, reason: Why, group: &mut GroupData) {
        let Some(i) = self.find(id) else { return };
        let Some(f) = types::get(self.list[i].kind).and_then(|t| t.builder.class.finalize_spawn) else { return };
        let mut m = self.take_shell(i);
        let difficulty = self.difficulty_at(m.pos);
        let mut c = SpawnFinish { mobs: self, mob: &mut m, difficulty, reason, group };
        c.finalize_mob();
        f(&mut c);
        self.list[i] = m;
    }

    /// 第 `i` 只被雷劈了：实体类重写的 `thunderHit`。伤害另外算。
    pub fn thunder_hit(&mut self, i: usize) {
        let m = &mut self.list[i];
        if let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.thunder_hit) {
            f(m);
        }
    }

    /// 离玩家不到 128 格的已加载区块记它待了多久（`LevelChunk.incrementInhabitedTime`，design.md D11）：
    /// 每个区块 [`INHABIT_EVERY`] 刻看一次，按 x 错开。
    pub(super) fn inhabit(&mut self, v: &impl View, players: &[Env]) {
        let turn = (self.tick % INHABIT_EVERY) as i32;
        // 几个玩家都够得着的只记一次
        let mut done = HashSet::new();
        for p in players {
            let c = [p.pos.x, p.pos.z].map(|x| (x.floor() as i32) >> 4);
            for x in (c[0] - 8..=c[0] + 8).filter(|x| x.rem_euclid(INHABIT_EVERY as i32) == turn) {
                for z in c[1] - 8..=c[1] + 8 {
                    if super::natural::close(p, (x, z)) && done.insert((x, z)) && v.loaded(x, z) {
                        *self.inhabited.entry((x, z)).or_default() += INHABIT_EVERY;
                    }
                }
            }
        }
    }

    /// 在 `p` 放一只（`SpawnPlacements.isSpawnPositionOk`、`checkSpawnRules`，没有碰着东西，`apart` 格以内没有玩家），调过 `finalizeSpawn`。
    pub(super) fn try_spawn(&mut self, v: &impl View, kind: Kind, p: IVec3, reason: Why, apart: f64, players: &[Env]) -> Option<u32> {
        let at = p.as_dvec3();
        let near = players.iter().any(|e| e.seen && e.pos.distance_squared(at) < apart * apart);
        if !v.loaded(p.x >> 4, p.z >> 4) || !self.position_ok(v, kind, p) || !self.rules_ok(v, kind, p, players) || near || !self.unobstructed(v, kind, at) || !self.fits(v, kind, at) {
            return None;
        }
        let id = self.spawn(kind, at, false, false);
        self.finalize_spawn(id, reason, &mut None);
        Some(id)
    }

    // ---------------- 走远消失 ----------------

    /// `Mob.checkDespawn`：怪物、蝙蝠离最近的玩家超过 128 格当刻消失；超过 32 格、600 刻没动静以后每刻八百分之一。返回 true = 没了。
    /// 事件处理器要留着的（`KEEP`）不消失。
    pub(super) fn check_despawn(&mut self, i: usize) -> bool {
        let m = &self.list[i];
        if !m.alive() || self.players.is_empty() || super::persists(m) || !super::goes_away(m.kind) {
            return false;
        }
        let d2 = self.reach2(m.pos);
        let far = types::MobCategory::Monster.despawn_distance();
        if d2 > far * far {
            return true;
        }
        d2 > 32.0 * 32.0 && m.ext.as_ref().is_some_and(|e| e.no_action > 600) && self.n(800) == 0
    }

    // ---------------- 着火 ----------------

    /// 身子在水里，或者淋着雨（`Entity.isInWaterOrRain`）。
    pub(super) fn wet_or_rained(&self, w: &Land<impl View>, m: &Mob) -> bool {
        // 站着不动的隔几刻才看一次水（`walk`），这里自己量；`Mob::wet` 连岩浆也算，不能用
        if world::blocks::reg().state(w.0.block(m.cell())).water() && super::depth(w, m) > 0.0 {
            return true;
        }
        self.rained(w, m.pos, m.height())
    }

    /// `Entity.isInRain`：脚那一格，或者头顶那一格。
    pub(super) fn rained(&self, w: &Land<impl View>, at: DVec3, height: f64) -> bool {
        if !self.hs.world.rain {
            return false;
        }
        let (x, z) = (at.x.floor() as i32, at.z.floor() as i32);
        let (roof, c) = (w.0.roof(x, z), w.0.climate(x, z));
        [at.y, at.y + height].iter().any(|y| {
            let y = y.floor() as i32;
            roof <= y && c.rain && !c.cold(y)
        })
    }

    /// `Entity.baseTick` 里着火的几段：碰着火和岩浆点着，每 20 刻烧一点，进水、进炼药锅、淋雨灭掉。`m` 是拿出来单独算的那只，活着才调。
    pub(super) fn burn(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if m.fire <= 0 {
            return;
        }
        if m.fire_immune() {
            m.fire = 0;
            return;
        }
        let lava = world::blocks::reg().state(w.0.block(m.cell())).lava();
        if m.fire % 20 == 0 && !lava {
            self.wound(w.0, m, Cause::OnFire, 1.0);
        }
        m.fire -= 1;
        // 站在有水、有细雪的炼药锅里：灭掉，锅少一级（`LayeredCauldronBlock.entityInside`）；刚烧死的不算（`Entity.checkInsideBlocks`）
        let c = m.cell();
        let pot = m.fire > 0 && m.alive() && in_cauldron(w.0.block(c), c, &m.bbox()) == Some(Cauldron::Douse);
        if pot {
            self.out.edits.push(Box::new(move |e| e.douse_in_cauldron(c)));
        }
        if self.wet_or_rained(w, m) || pot {
            m.fire = 0;
            let pitch = 1.6 + (self.f() - self.f()) * 0.4;
            self.out.cry(m.pos, "entity.generic.extinguish_fire", 0.7, pitch);
        }
    }

    /// 怪物每刻多做的（`Monster.aiStep`）：亮处算没动静；怕晒的白天着火。
    pub(super) fn monster_step(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let eye = m.eye();
        let br = self.magic_light(w.0, eye);
        // Monster.updateNoActionTime；史莱姆、蝙蝠不是 `Monster`
        if br > 0.5 && types::get(m.kind).is_none_or(|t| !t.builder.class.no_pathfinder) {
            m.ext_mut().no_action += 2;
        }
        if burns_in_daylight(m.kind) && self.sun_burns(w, m, br, eye) {
            match m.item_by_slot(EquipmentSlot::Head) {
                None => m.ignite(160),
                Some(s) => {
                    // 帽子替它挡着，自己慢慢磨坏
                    let worn = self.n(2) as u16;
                    m.set_item_slot(EquipmentSlot::Head, s.wear(worn));
                }
            }
        }
    }

    /// `getLightLevelDependentMagicValue`：眼睛那一格现在多亮。
    pub(super) fn magic_light(&self, v: &(impl View + ?Sized), at: DVec3) -> f32 {
        let [sky, block] = v.light(at.floor().as_ivec3());
        brightness(sky.saturating_sub(self.sky_darken()).max(block))
    }

    /// `Mob.isSunBurnTick`。
    fn sun_burns(&mut self, w: &Land<impl View>, m: &Mob, br: f32, eye: DVec3) -> bool {
        // 环境属性 `gameplay/monsters_burn`：官方 jar 的 timeline/day.json，12542 起不烧，23460 起又烧
        let day = self.hs.world.clock.rem_euclid(24_000);
        if (12_542..23_460).contains(&day) || br <= 0.5 {
            return false;
        }
        self.f() * 30.0 < (br - 0.4) * 2.0 && !self.wet_or_rained(w, m) && !m.in_powder_snow(w) && can_see_sky(w.0, eye.floor().as_ivec3())
    }

    // ---------------- 掉手里的东西 ----------------

    /// `Mob.dropCustomDeathLoot`：原始概率决定是否要求玩家击杀和是否磨损，附魔只改掉落判定的概率。
    pub(super) fn drop_gear(&mut self, m: &mut Mob, killer: &super::Killer) {
        let credit = m.player_credit.is_some() || m.local_credit.is_some();
        let chances = m.ext.as_ref().map_or_else(Default::default, |e| e.drop_chances).0;
        for (slot, mut chance) in EquipmentSlot::ALL.into_iter().zip(chances) {
            let Some(s) = m.item_by_slot(slot) else { continue };
            if chance == 0.0 {
                continue;
            }
            let preserved = chance > 1.0;
            // 26.3 传进 `processEquipmentDropChance` 的 `entity` 是打死它的那个，不是它自己：「受害者身上的」那一半
            // 看的也是打死它的那个的装备，条件里的 `this` 也是
            if !killer.worn.is_empty() && let Some(this) = killer.by.attacker {
                chance = crate::enchantment_helper::equipment_drop_chance(&killer.worn, &killer.worn, this, &killer.by, &mut || self.f(), chance);
            }
            // 消失诅咒的不掉（`PREVENT_EQUIPMENT_DROP`）
            let kept = crate::enchantment_helper::on_item(&s, &self.enchantments, EquipmentSlot::MainHand);
            if kept.iter().any(|h| h.enchantment.works.prevent_equipment_drop) || !(credit || preserved) || self.f() >= chance {
                continue;
            }
            let max = s.durability() as u32;
            let damage = if max > 0 && !preserved {
                let k = 1 + self.n(max.saturating_sub(3).max(1));
                (max - self.n(k)) as u16
            } else {
                s.damage
            };
            self.out.events.push(Event::Throw { pos: m.pos + DVec3::Y * 0.3, vel: DVec3::new(0.0, 0.2, 0.0), stack: Stack { damage, ..s } });
            m.set_item_slot(slot, None);
        }
    }
}

/// `Level.canSeeSky(pos)`：天空光是满的。
pub(super) fn can_see_sky(v: &(impl View + ?Sized), p: IVec3) -> bool {
    v.light(p)[0] >= 15
}

/// 在不在实体类型标签 `burn_in_daylight` 里（26.3 的那几种，写死的）。
fn burns_in_daylight(k: Kind) -> bool {
    static KINDS: OnceLock<HashSet<Kind>> = OnceLock::new();
    KINDS
        .get_or_init(|| {
            // 26.3 data/minecraft/tags/entity_type/burn_in_daylight.json
            let own = ["skeleton", "stray", "wither_skeleton", "bogged", "zombie", "zombie_horse", "zombie_villager", "drowned", "zombie_nautilus", "phantom"];
            own.iter().filter_map(|n| Kind::named(&format!("minecraft:{n}"))).collect()
        })
        .contains(&k)
}

// ---------------- 手里、身上的东西 ----------------

/// `EquipmentSlot`；次序照 `EquipmentSlot.VALUES`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipmentSlot {
    MainHand,
    OffHand,
    Feet,
    Legs,
    Chest,
    Head,
}

impl EquipmentSlot {
    pub const ALL: [Self; 6] = [Self::MainHand, Self::OffHand, Self::Feet, Self::Legs, Self::Chest, Self::Head];

    /// 存档里的键（`getSerializedName`）。
    pub fn name(self) -> &'static str {
        ["mainhand", "offhand", "feet", "legs", "chest", "head"][self as usize]
    }

    pub fn named(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.name() == s)
    }
}

/// 每一格死了掉出来的机会（`DropChances`），按 [`EquipmentSlot::ALL`]。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DropChances(pub [f32; 6]);

impl Default for DropChances {
    /// `DEFAULT_EQUIPMENT_DROP_CHANCE`
    fn default() -> Self {
        Self([0.085; 6])
    }
}

/// 六格，按 [`EquipmentSlot::ALL`]。
pub type Gear = [Slot; 6];

impl Mob {
    pub fn gear(&self) -> Gear {
        self.ext.as_ref().map_or([const { None }; 6], |e| e.gear.clone())
    }

    /// `getItemBySlot`
    pub fn item_by_slot(&self, s: EquipmentSlot) -> Slot {
        self.ext.as_ref().and_then(|e| e.gear[s as usize].clone())
    }

    /// 六个装备格；一件都没有是 None。
    pub(super) fn equipped(&self) -> Option<&[Slot; 6]> {
        self.ext.as_ref().map(|e| &e.gear).filter(|g| g.iter().any(Option::is_some))
    }

    /// `LivingEntity.knockback`：往 `dir` 推，击退抗性照减。`grounded` = 挨打之前在不在地上：原版被推了，落地的标记这一刻不变。
    pub(super) fn pushed(&mut self, power: f64, dir: DVec3, grounded: bool) {
        let power = power * self.knockback_left();
        // 数据包能写出无穷大（`Entity.setDeltaMovement` 不收）
        if power > 0.0 && power.is_finite() {
            let d = dir.with_y(0.0).normalize_or(DVec3::X) * power;
            self.vel = DVec3::new(self.vel.x / 2.0 + d.x, if grounded { (self.vel.y / 2.0 + power).min(0.4) } else { self.vel.y }, self.vel.z / 2.0 + d.z);
            self.on_ground = false;
        }
    }

    /// 身子朝的水平方向。
    pub fn facing(&self) -> DVec3 {
        let yaw = self.yaw.to_radians() as f64;
        DVec3::new(-yaw.sin(), 0.0, yaw.cos())
    }

    /// 多推了别人一下，自己慢下来（`causeExtraKnockback`）。
    pub fn recoil(&mut self) {
        self.vel *= DVec3::new(0.6, 1.0, 0.6);
    }

    /// 装备换过以后，把物品自己写的、附魔给的属性换成新的（`stopLocationBasedEffects`、`forEachModifier`），不进存档。
    pub(super) fn gear_attributes(&mut self, all: &Arc<Enchantments>) {
        // 重新读了数据包，附魔也要换成新的
        let stale = |e: &Ext| e.gear != e.geared || !e.held.is_empty() && !e.geared_by.as_ref().is_some_and(|x| Arc::ptr_eq(x, all));
        let Some(e) = self.ext.as_mut().filter(|e| stale(e)) else { return };
        let (gone, added) = crate::item_modifiers::changes(&e.geared, &e.gear);
        (e.geared, e.geared_by) = (e.gear.clone(), Some(all.clone()));
        e.held = crate::enchantment_helper::worn(&e.gear, all);
        let enchanted = crate::enchantment_helper::attributes(&e.held);
        let old = std::mem::replace(&mut e.from_gear, enchanted.iter().map(|(a, m)| (*a, m.id)).collect());
        let mut life = false;
        for (a, id) in gone.into_iter().chain(old) {
            life |= a == Attribute::MaxHealth;
            e.attrs.remove(a, id);
        }
        for (a, m) in added.into_iter().chain(enchanted) {
            life |= a == Attribute::MaxHealth;
            e.attrs.add(a, m, false);
        }
        // 全换完再压血量（`refreshDirtyAttributes` 在这一刻后面）：掉一点耐久也算换了，先去掉再加上，中间不能把血压下来。
        // 没动最大生命的不压：模组给的血可以比最大生命多
        if life {
            self.attribute_updated(Attribute::MaxHealth);
        }
    }

    /// 附魔打中以后的事里只动这一只自己的：着火、装备掉耐久。
    pub(super) fn mark(&mut self, after: &After, all: &crate::enchantment::Enchantments, random: crate::commands::loot::effect::Random) {
        match *after {
            After::Ignite(ticks) => self.ignite(ticks.clamp(0, i16::MAX as i32) as i16),
            After::Wear(slot, n) => {
                if let Some(s) = self.item_by_slot(slot).filter(|s| s.durability() > 0) {
                    self.set_item_slot(slot, s.clone().wear(crate::enchantment_helper::durability_change(&s, all, random, n)));
                }
            }
            After::Hurt { .. } | After::Give(_) => {}
        }
    }

    /// `setItemSlot`
    pub fn set_item_slot(&mut self, s: EquipmentSlot, item: Slot) {
        if item.is_some() || self.ext.is_some() {
            self.ext_mut().gear[s as usize] = item;
        }
    }

    /// `setDropChance`：这一格的东西死了掉出来的机会；0 = 不掉。
    pub fn set_drop_chance(&mut self, s: EquipmentSlot, chance: f32) {
        self.ext_mut().drop_chances.0[s as usize] = chance;
    }

    /// 发射器能往哪几格穿（[`crate::level::Body::free`]）：肯捡东西的，空着的格子；猪还有鞍（`Pig.canDispenserEquipIntoSlot`）。
    pub fn dispenser_slots(&self) -> u8 {
        let picks = types::get(self.kind).and_then(|t| t.builder.class.can_pick_up_loot).is_some_and(|f| f(self));
        let mut free = 0;
        if picks {
            free = self.gear().iter().enumerate().filter(|(_, s)| s.is_none()).fold(0, |n, (i, _)| n | 1 << i);
        }
        if self.kind == Kind::Pig && !self.baby() && !self.has(flag::SADDLE) {
            free |= 1 << SADDLE;
        }
        free
    }

    /// 发射器给它穿上一件：一定掉（`setGuaranteedDrop`），也不再消失（`setPersistenceRequired`）。那一格不空时是 false。
    pub fn wear_dispensed(&mut self, slot: usize, s: Stack) -> bool {
        if !self.alive() || self.dispenser_slots() >> slot & 1 == 0 {
            return false;
        }
        match EquipmentSlot::ALL.get(slot) {
            Some(&k) => {
                self.set_item_slot(k, Some(s));
                self.set_drop_chance(k, 2.0);
            }
            None => self.set(flag::SADDLE, true),
        }
        self.set(flag::KEEP, true);
        true
    }

    /// `getDropChances`，按 [`EquipmentSlot::ALL`]。
    pub fn drop_chances(&self) -> DropChances {
        self.ext.as_ref().map_or_else(Default::default, |e| e.drop_chances)
    }

    /// 穿着的、主手拿着的给属性 `a` 加多少：物品默认的数值（`ItemAttributeModifiers`，都是 `add_value`）。
    /// 物品自己写的由 [`Self::gear_attributes`] 加。
    pub(super) fn gear_bonus(&self, a: Attribute) -> f64 {
        let Some(e) = self.ext.as_ref().filter(|e| e.gear.iter().any(Option::is_some)) else { return 0.0 };
        if a == Attribute::AttackDamage {
            return crate::item_modifiers::weapon(e.gear[0].as_ref()).0 as f64 - 1.0;
        }
        let worn = (0..4).filter_map(|k| crate::armor::worn_in(&e.gear[k + 2], k));
        match a {
            Attribute::Armor => worn.map(|p| p.defense as f64).sum(),
            Attribute::ArmorToughness => worn.map(|p| p.toughness as f64).sum(),
            Attribute::KnockbackResistance => worn.map(|p| p.knockback_resistance as f64).sum(),
            _ => 0.0,
        }
    }

    /// `isHolding`：两只手里有没有这种物品（注册表里的名字）。
    pub fn is_holding(&self, name: &str) -> bool {
        self.gear()[..2].iter().flatten().any(|s| s.name() == name)
    }

    /// `EntityType.fireImmune`
    pub fn fire_immune(&self) -> bool {
        types::get(self.kind).is_some_and(|t| t.builder.fire_immune)
    }

    /// `isInvulnerableToBase` 里不怕火的那一条。
    pub fn is_invulnerable_to(&self, cause: Cause) -> bool {
        cause.rule_fire() && self.fire_immune()
    }

    /// `isOnFire`
    pub fn on_fire(&self) -> bool {
        self.fire > 0 && !self.fire_immune()
    }

    /// `igniteForTicks`：烧得更久才改。
    pub fn ignite(&mut self, ticks: i16) {
        // LivingEntity.igniteForTicks
        let ticks = if self.ext.is_some() { (ticks as f64 * self.attribute_value(BURNING_TIME)).ceil() as i16 } else { ticks };
        self.fire = self.fire.max(ticks);
    }

    /// 眼睛有多高（`getEyeHeight`）：登记了的照登记的，没有的是身高的 0.85。
    pub fn eye_height(&self) -> f64 {
        if self.is_sleeping() {
            return super::SLEEPING;
        }
        self.standing_eye_height()
    }

    /// 站着时眼睛有多高（`getEyeHeight(Pose.STANDING)`）。
    pub fn standing_eye_height(&self) -> f64 {
        let Some(t) = types::get(self.kind) else { return self.height() * 0.85 };
        let grown = t.builder.eye_height.map(|h| h as f64);
        let own = if self.baby() { t.builder.class.baby_eye_height.map(|h| h as f64).or(grown.map(|h| h * self.scale())) } else { grown };
        own.map_or_else(|| self.height() * 0.85, |h| h * self.grown())
    }

    /// `getEyePosition`
    pub fn eye(&self) -> DVec3 {
        self.pos + DVec3::Y * self.eye_height()
    }

    fn in_powder_snow(&self, w: &Land<impl View>) -> bool {
        world::blocks::reg().block(w.0.block(self.cell())).name == "powder_snow"
    }

    /// 走 Goal 的模组类型换成小的、大的（`setBaby`）：怪物不会长大，一直是这样。
    pub fn set_baby(&mut self, baby: bool) {
        self.age = if baby { -24_000 } else { 0 };
        let more = super::types::get(self.kind).map_or(0.0, |t| t.builder.class.baby_speed);
        if more != 0.0 {
            let id = Identifier::parse("minecraft:baby").expect("修饰符的 id");
            self.remove_modifier(Attribute::MovementSpeed, id);
            if baby {
                self.add_modifier(Attribute::MovementSpeed, AttributeModifier { id, amount: more, operation: ModifierOperation::AddMultipliedBase }, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `DifficultyInstance` 的几个点，手算的。
    #[test]
    fn difficulty_instance() {
        let d = |b, total, local, moon| DifficultyInstance::new(b, total, local, moon).effective_difficulty();
        assert_eq!(d(Difficulty::Peaceful, 0, 0, 1.0), 0.0);
        assert_eq!(d(Difficulty::Normal, 0, 0, 1.0), 1.5, "头三天月亮不算");
        // 过了 72000 + 1440000 刻：0.75 + 0.25 + min(月 × 0.25, 0.25)
        assert_eq!(d(Difficulty::Normal, 1_512_000, 0, 1.0), 2.5);
        assert_eq!(d(Difficulty::Hard, 1_512_000, 3_600_000, 1.0), 6.75);
        assert_eq!(d(Difficulty::Easy, 1_512_000, 0, 1.0), 1.125);
        let s = |b, total| DifficultyInstance::new(b, total, 0, 0.0).special_multiplier();
        assert_eq!((s(Difficulty::Normal, 1_512_000), s(Difficulty::Hard, 1_512_000)), (0.0, 0.5));
    }

    #[test]
    fn brightness_curve() {
        assert_eq!((brightness(0), brightness(15)), (0.0, 1.0));
        assert!((brightness(11) - 0.407_407).abs() < 1e-5 && (brightness(12) - 0.5).abs() < 1e-6, "{} {}", brightness(11), brightness(12));
    }
}
