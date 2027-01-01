//! 僵尸村民治好变回村民，村民被僵尸打死变成僵尸村民。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/monster/zombie/ZombieVillager.java 的 mobInteract、startConverting、finishConversion、
//! getConversionProgress，Zombie.java 的 killedEntity、convertVillagerToZombieVillager
//! 改动：力量在喂了以后它自己的下一刻加，右键那里没有世界。

use crate::villager::gossip::{GossipType, Gossips, Uuid};
use crate::villager::{NONE, Villager};
use crate::zombie::{self, ZombieData};
use crate::zombie_villager::VillagerData;
use modapi::serde_json::{Map, Value, json};
use modapi::trading::MerchantOffers;
use modapi::{Difficulty, Effect, EntityRef, GoalCtx, IVec3, Interaction, MobEffectInstance, Used, mob_flag, reg};

/// 僵尸村民替村民带着的。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Carried {
    pub offers: Option<MerchantOffers>,
    pub gossips: Option<Gossips>,
    pub xp: i32,
    /// 正在变时还剩几刻（`ConversionTime`）。
    pub conversion_time: Option<i32>,
    /// 谁治的。
    pub conversion_player: Option<Uuid>,
    /// 刚喂了，还没加的力量。
    pub(crate) fed: bool,
}

pub(crate) fn save(d: &ZombieData, out: &mut Map<String, Value>) {
    let none = Carried::default();
    let c = d.carried.as_deref().unwrap_or(&none);
    if let Some(o) = &c.offers {
        out.insert("Offers".into(), o.write());
    }
    if let Some(g) = &c.gossips {
        out.insert("Gossips".into(), g.save());
    }
    out.insert("ConversionTime".into(), c.conversion_time.unwrap_or(-1).into());
    if let Some(p) = c.conversion_player {
        out.insert("ConversionPlayer".into(), json!(p));
    }
    out.insert("Xp".into(), c.xp.into());
}

pub(crate) fn read(d: &mut ZombieData, input: &Map<String, Value>) {
    let int = |k: &str| input.get(k).and_then(Value::as_i64).map(|n| n as i32);
    let player = input.get("ConversionPlayer").and_then(Value::as_array).map(|l| l.iter().filter_map(|n| n.as_i64().map(|n| n as i32)).collect::<Vec<_>>());
    let c = Carried {
        offers: input.get("Offers").map(MerchantOffers::read),
        gossips: input.get("Gossips").map(Gossips::read),
        xp: int("Xp").unwrap_or(0),
        conversion_time: int("ConversionTime").filter(|t| *t != -1),
        conversion_player: player.and_then(|p| p.try_into().ok()),
        // `readAdditionalSaveData` 也走 `startConverting`：去掉虚弱、补上力量
        fed: int("ConversionTime").is_some_and(|t| t != -1),
    };
    d.carried = (c != Carried::default()).then(|| Box::new(c));
}

fn carried(d: &ZombieData) -> Option<&Carried> {
    d.carried.as_deref()
}

/// `removeWhenFarAway`：在变的、有经验的不消失。
pub(crate) fn stays(d: &ZombieData) -> bool {
    carried(d).is_some_and(|c| c.conversion_time.is_some() || c.xp != 0)
}

/// `mobInteract`
pub(crate) fn interact(x: &mut Interaction) -> Used {
    if x.held != Some("golden_apple") {
        return Used::Pass;
    }
    if !x.mob().effects.iter().any(|e| e.effect == Effect::Weakness) {
        return Used::Done;
    }
    let time = x.random_int(2401) + 3600;
    let player = x.player_uuid();
    let m = x.mob_mut();
    m.effects.retain(|e| e.effect != Effect::Weakness);
    m.set(mob_flag::CONVERTING, true);
    if let Some(d) = m.data_mut::<ZombieData>() {
        let c = d.carried.get_or_insert_default();
        (c.conversion_time, c.conversion_player, c.fed) = (Some(time), player, true);
    }
    // 实体事件 16
    let (volume, pitch) = (1.0 + x.random_float(), x.random_float() * 0.7 + 0.3);
    x.play_sound("minecraft:entity.zombie_villager.cure", volume, pitch);
    Used::Spend
}

/// `tick` 里 `super` 之前的那一段。
pub(crate) fn tick(c: &mut GoalCtx) {
    let now = c.data::<ZombieData>().and_then(carried).and_then(|k| Some((k.conversion_time?, k.fed)));
    // 读档、用命令改了的也照着抖
    c.mob_mut().set(mob_flag::CONVERTING, now.is_some());
    let Some((left, fed)) = now else { return };
    if !c.mob().alive() {
        return;
    }
    if fed {
        c.mob_mut().effects.retain(|e| e.effect != Effect::Weakness);
        // `Math.min(difficulty - 1, 0)`：除了和平难度都是 0，和平难度里没有僵尸村民
        c.add_effect(MobEffectInstance::new(Effect::Strength, left, 0));
    }
    let left = left.saturating_sub(progress(c));
    if let Some(k) = c.data_mut::<ZombieData>().and_then(|d| d.carried.as_mut()) {
        (k.conversion_time, k.fed) = (Some(left), false);
    }
    if left <= 0 {
        finish(c);
    }
}

/// `getConversionProgress`：这一刻算几刻。
fn progress(c: &mut GoalCtx) -> i32 {
    let mut amount = 1;
    if c.random_float() >= 0.01 {
        return amount;
    }
    // `(int)getX()` 往 0 取整
    let from = c.position().as_ivec3() - 4;
    let mut found = 0;
    for x in 0..8 {
        for y in 0..8 {
            for z in 0..8 {
                if found >= 14 {
                    return amount;
                }
                if reg().tag(c.block(from + IVec3::new(x, y, z)), "speeds_up_zombie_villager_curing") {
                    amount += (c.random_float() < 0.3) as i32;
                    found += 1;
                }
            }
        }
    }
    amount
}

/// `finishConversion`
fn finish(c: &mut GoalCtx) {
    let Some(d) = c.data::<ZombieData>() else { return };
    let (v, k) = (d.villager, d.carried.as_deref().cloned().unwrap_or_default());
    c.drop_preserved_equipment();
    let healer = k.conversion_player.filter(|p| c.is_online(*p));
    let to = c.convert_to_bare("minecraft:villager", |new| {
        new.mob_mut().set(mob_flag::CONVERTING, false);
        if let Some(d) = new.mob_mut().data_mut::<Villager>() {
            (d.ty, d.profession, d.level, d.finalized) = (v.ty, v.profession.unwrap_or(NONE), v.level, v.finalized);
            d.gossips = k.gossips.unwrap_or_default();
            (d.offers, d.xp) = (k.offers, k.xp);
            // ReputationEventType.ZOMBIE_VILLAGER_CURED
            if let Some(who) = healer {
                d.add_gossip(who, &[(GossipType::MajorPositive, 20), (GossipType::MinorPositive, 25)]);
            }
        }
        new.finalize_mob();
        new.add_effect(Effect::Nausea, 200, 0);
    });
    if let Some(id) = to {
        if let Some(who) = healer {
            c.cured_zombie_villager(who, id);
        }
        // levelEvent(1027)
        let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
        c.play_sound("minecraft:entity.zombie_villager.converted", 2.0, pitch);
    }
}

/// `Zombie.killedEntity`：`c` 是被打死的那只。
pub(crate) fn killed_entity(c: &mut GoalCtx, _by: EntityRef) -> bool {
    let turns = match c.difficulty() {
        _ if c.data::<Villager>().is_none() => false,
        Difficulty::Hard => true,
        Difficulty::Normal => c.random_int(2) != 0,
        _ => false,
    };
    !(turns && convert_villager_to_zombie_villager(c))
}

/// `convertVillagerToZombieVillager`
fn convert_villager_to_zombie_villager(c: &mut GoalCtx) -> bool {
    let Some(d) = c.data::<Villager>().cloned() else { return false };
    let to = c.convert_to("minecraft:zombie_villager", |z| {
        // 交易还没掷出来就死了的，治好以后重新掷
        // `new Zombie.ZombieGroupData(false, true)`：小的由变身带过去
        *z.group = Some(Box::new(zombie::ZombieGroupData { is_baby: false }));
        z.finalize_mob();
        zombie::finalize_spawn(z);
        if let Some(n) = z.mob_mut().data_mut::<ZombieData>() {
            // 换过来的不捡东西：村民的 `canPickUpLoot` 是真的，照带
            n.can_pick_up_loot = true;
            n.villager = VillagerData::of(d.ty, d.profession, d.level);
            n.carried = Some(Box::new(Carried { offers: d.offers.filter(|o| !o.0.is_empty()), gossips: Some(d.gossips), xp: d.xp, ..Carried::default() }));
        }
    });
    if to.is_some() {
        // levelEvent(1026)
        let pitch = (c.random_float() - c.random_float()) * 0.2 + 1.0;
        c.play_sound("minecraft:entity.zombie.infect", 2.0, pitch);
    }
    to.is_some()
}
