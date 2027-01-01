//! 僵尸村民。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/zombie/ZombieVillager.java、
//! world/entity/npc/villager/{VillagerType,VillagerProfession,VillagerData,VillagerDataHolder}.java
//! 治好、和村民互相变在 `curing.rs`。

use crate::zombie::{self, ZombieData};
use modapi::{
    EntityClass, EntityFields, EntityKey, EntityTypeBuilder, GoalCtx, Heightmap, MobCategory, Operation, Registrar, Sounds, SpawnFinish, SpawnPlacementType, check_monster_spawn_rules,
    serde_json::{Value, json},
};

const SOUNDS: Sounds = Sounds {
    ambient: "minecraft:entity.zombie_villager.ambient",
    baby_ambient: "minecraft:entity.zombie_villager.ambient",
    hurt: "minecraft:entity.zombie_villager.hurt",
    death: "minecraft:entity.zombie_villager.death",
};

/// `VillagerProfession`，次序照登记的先后。
pub const PROFESSIONS: [&str; 15] = [
    "none", "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "nitwit", "shepherd", "toolsmith", "weaponsmith",
];

/// `VillagerType` 和 `BY_BIOME`：住在哪些群系的穿哪一种；别的群系都是平原的。
pub const TYPES: [(&str, &[&str]); 7] = [
    ("desert", &["badlands", "desert", "eroded_badlands", "wooded_badlands"]),
    ("jungle", &["bamboo_jungle", "jungle", "sparse_jungle"]),
    ("plains", &[]),
    ("savanna", &["savanna_plateau", "savanna", "windswept_savanna"]),
    ("snow", &["deep_frozen_ocean", "frozen_ocean", "frozen_river", "ice_spikes", "snowy_beach", "snowy_taiga", "snowy_plains", "grove", "snowy_slopes", "frozen_peaks", "jagged_peaks"]),
    ("swamp", &["swamp", "mangrove_swamp"]),
    ("taiga", &["old_growth_spruce_taiga", "old_growth_pine_taiga", "windswept_gravelly_hills", "windswept_hills", "taiga", "windswept_forest"]),
];
pub const PLAINS: u8 = 2;

/// `VillagerData`：[`TYPES`]、[`PROFESSIONS`] 里第几个，几级。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VillagerData {
    pub ty: u8,
    /// 还没抽是 `None`（原版一造出来就抽；这里生成时抽，不走生成的第一刻补上）。
    pub profession: Option<u8>,
    pub level: u8,
    /// `VillagerDataFinalized`：样子定了，不再照群系换。
    pub finalized: bool,
    /// 自然生成的，等第一刻照群系换样子（`finalizeVillagerType`）。
    pending: bool,
}

impl VillagerData {
    /// 村民变过来的：样子定了。
    pub fn of(ty: u8, profession: u8, level: u8) -> Self {
        Self { ty, profession: Some(profession), level, finalized: true, pending: false }
    }
}

impl Default for VillagerData {
    fn default() -> Self {
        Self { ty: PLAINS, profession: None, level: 1, finalized: false, pending: false }
    }
}

pub fn short<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)?.as_str().map(|s| s.trim_start_matches("minecraft:"))
}

fn fields() -> EntityFields {
    EntityFields::of(ZombieData::default)
        .save(|d, out| {
            zombie::save(d, out);
            crate::curing::save(d, out);
            let v = d.villager;
            let name = |n: &str| format!("minecraft:{n}");
            let profession = PROFESSIONS[v.profession.unwrap_or(0) as usize];
            out.insert("VillagerData".into(), json!({ "type": name(TYPES[v.ty as usize].0), "profession": name(profession), "level": v.level }));
            out.insert("VillagerDataFinalized".into(), v.finalized.into());
        })
        .read(|d, input| {
            zombie::read(d, input);
            crate::curing::read(d, input);
            let Some(v) = input.get("VillagerData") else { return };
            d.villager = VillagerData {
                ty: type_named(v),
                profession: Some(profession_named(v)),
                level: v.get("level").and_then(Value::as_u64).unwrap_or(1).clamp(1, 5) as u8,
                finalized: true,
                pending: false,
            };
        })
        .sync(
            |d, out| out.extend([d.villager.ty, d.villager.profession.unwrap_or(0), d.villager.level]),
            |d, b| {
                if let &[ty, profession, level] = b
                    && (ty as usize) < TYPES.len()
                    && (profession as usize) < PROFESSIONS.len()
                {
                    (d.villager.ty, d.villager.profession, d.villager.level) = (ty, Some(profession), level);
                }
            },
        )
        .into()
}

fn finalize_spawn(c: &mut SpawnFinish) {
    // 职业这时就抽好：等到第一刻，客户端会先看到一眼没穿衣服的
    let profession = c.random_int(PROFESSIONS.len() as i32) as u8;
    if let Some(d) = c.mob_mut().data_mut::<ZombieData>() {
        d.villager.pending = !d.villager.finalized;
        d.villager.profession.get_or_insert(profession);
    }
    zombie::finalize_spawn(c);
}

/// 第一刻：抽职业，照脚下的群系定样子。
fn tick(c: &mut GoalCtx) {
    dress(c);
    crate::curing::tick(c);
}

fn dress(c: &mut GoalCtx) {
    let Some(v) = c.data::<ZombieData>().map(|d| d.villager) else { return };
    if v.profession.is_some() && !v.pending {
        return;
    }
    let profession = v.profession.unwrap_or_else(|| c.random_int(PROFESSIONS.len() as i32) as u8);
    let here = c.position().floor().as_ivec3();
    let ty = if v.pending { TYPES.iter().position(|(_, biomes)| biomes.iter().any(|b| c.biome_is(here, b))).map_or(PLAINS, |i| i as u8) } else { v.ty };
    if let Some(d) = c.data_mut::<ZombieData>() {
        d.villager = VillagerData { ty, profession: Some(profession), finalized: v.finalized || v.pending, pending: false, ..v };
    }
}

fn class() -> EntityClass {
    zombie::class()
        .fields(fields())
        .tick(tick)
        .finalize_spawn(finalize_spawn)
        .mob_interact(crate::curing::interact)
        .custom_persistence(|m| m.data::<ZombieData>().is_some_and(crate::curing::stays))
        .step_sound("minecraft:entity.zombie_villager.step")
        .sounds(SOUNDS)
        .baby_sized(0.49, 0.98, 0.67)
}

pub fn register(r: &mut Registrar) -> EntityKey {
    let builder = EntityTypeBuilder::of(class(), MobCategory::Monster).sized(0.6, 1.95).eye_height(1.74).client_tracking_range(8).experience(zombie::xp);
    let key = crate::mob(r, "zombie_villager", builder, zombie::attributes());
    r.spawn_placement(key, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, check_monster_spawn_rules, Operation::And);
    key
}

/// 存档里 `VillagerData` 写的是哪一种（`type`）；认不得的是平原。
pub fn type_named(v: &Value) -> u8 {
    short(v, "type").and_then(|n| TYPES.iter().position(|t| t.0 == n)).map_or(PLAINS, |i| i as u8)
}

/// 同上，职业（`profession`）；认不得的是没有职业。
pub fn profession_named(v: &Value) -> u8 {
    short(v, "profession").and_then(|n| PROFESSIONS.iter().position(|p| *p == n)).unwrap_or(0) as u8
}
