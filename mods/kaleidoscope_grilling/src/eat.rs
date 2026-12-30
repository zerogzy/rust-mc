//! 吃：一口口咬的串、整盘端着吃，热着的效果翻倍、饱和多给，撒的调料给效果（HotFoodHandler、FoodState.applySeasoning、
//! MultiBiteSkewerItem、SecretSkewerItem、GoldenSkewerItem、CursedSkewerItem）。
//!
//! 效果和饱和是交出命令以后才加上的，所以吃完先记一笔，下一刻再拿吃之前的样子比。

use kaleidoscope_cookery::table::Bite;
use modapi::building::sim::player::Player;
use modapi::{AttachKey, AttachmentType, By, Cause, Cmd, DVec3, DamageType, Food, Holder, PlayerTick, Prio, Registrar, Scaling, Slot, Stack, Typed, UseItemFinish, food, intern_damage_type, rules};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::effects::{effect, particles, sound};
use crate::rec::{clear_expired, is_hot, rec};
use crate::skewer::own;
use crate::{plate, spice};

/// 吃热的之前什么样，吃完要补什么。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meal {
    /// 这一串一共吃几刻（三口的有两种）。
    pub total: u32,
    /// 吃之前的饱和，每种效果还剩多久。
    pub(crate) saturation: f32,
    pub(crate) effects: Vec<(String, i32)>,
    /// 哪一刻吃完的、撒了什么。
    pub(crate) due: Option<(u64, Vec<String>)>,
}

static MEAL: OnceLock<AttachKey<Meal>> = OnceLock::new();

pub fn meal(p: &Player) -> Meal {
    MEAL.get().and_then(|&k| p.attachments.get(k)).cloned().unwrap_or_default()
}

pub fn note(m: Meal) -> Cmd {
    Cmd::set_data(Holder::Player, *MEAL.get().expect("附件在启动时登记"), m)
}

/// 吃完一样东西：热的才记。
fn finished(p: &Player, s: &Stack, now: u64) -> Option<Cmd> {
    is_hot(s, now).then(|| note(Meal { due: Some((now, rec(s).season)), ..meal(p) }))
}

/// FoodState.applySeasoning。
fn seasoning(p: &Player, season: &[String]) -> Vec<Cmd> {
    let n = |kind| spice::count(season, kind);
    let k = match n("duration") {
        0 => 1,
        1..4 => 2,
        _ => 4,
    };
    let has = |name: &str| effect(name).is_some_and(|e| p.vitals.has(e));
    let mut out = Vec::new();
    let mut give = |name: &str, ticks: i32, count: usize| {
        if count > 0
            && let Some(e) = effect(name)
        {
            out.push(Cmd::Potion(e, ticks, (count >= 4) as u8));
        }
    };
    give("speed", 3600 * k, n("speed"));
    give("strength", 3600 * k, n("strength"));
    if n("numbness") >= 4 {
        give("kaleidoscope_grilling:numb", 900 * k, 1);
    }
    if !has("kaleidoscope_grilling:heavy_metal_poisoning") {
        give("kaleidoscope_grilling:heavy_metal", 3600 * k, n("totem"));
    }
    give("kaleidoscope_grilling:dragon_blood", 3600 * k, n("vitality"));
    out
}

/// 热着吃的：新加的效果时间翻倍（无敌除外），饱和多给 25%，再加调料的。
fn settle(p: &Player, m: &Meal, season: &[String]) -> Vec<Cmd> {
    let mut out = Vec::new();
    let invincible = effect("kaleidoscope_grilling:invincible");
    for &(e, left, amp) in p.vitals.effects.iter().filter(|e| Some(e.0) != invincible) {
        let old = m.effects.iter().find(|x| x.0 == e.key()).map_or(0, |x| x.1);
        if left > old {
            out.push(Cmd::RemoveEffect(e));
            out.push(Cmd::Potion(e, old + (left - old) * 2, amp));
        }
    }
    let gained = p.vitals.saturation - m.saturation;
    if gained > 0.0 {
        out.push(Cmd::SetSaturation((p.vitals.saturation + gained * 0.25).min(p.vitals.food as f32)));
    }
    out.extend(seasoning(p, season));
    out
}

/// 手里这样是不是热的，或者是一盘里有热的。
fn hot_in(s: Slot, now: u64) -> bool {
    s.is_some_and(|s| is_hot(&s, now) || own(&s) == "skewer_plate" && plate::items(&s).iter().any(|x| is_hot(x, now)))
}

// ---- 一串吃下去是什么 ----

/// SecretSkewerItem.getFoodProperties：营养 = 料的营养和 × 0.6（有重样的再 × 0.8），饱和按料平均；生的减半。
/// 烤好的按烟熏炉配方换成熟的料。返回 (营养, 饱和系数, 料)。
fn secret(s: &Stack) -> (i32, f32, Vec<Stack>) {
    let r = rec(s);
    let cooked = |x: Stack| rules().cook_in("smoking", x.id).map(|c| c.0).filter(|c| food(c.name()).is_some()).unwrap_or(x);
    let list: Vec<Stack> = r.ings.iter().filter_map(|n| Stack::named(n, 1)).map(|x| if r.cooked { cooked(x) } else { x }).collect();
    let foods: Vec<Food> = list.iter().filter_map(|x| food(x.name())).collect();
    let total: i32 = foods.iter().map(|f| f.nutrition).sum();
    if total <= 0 {
        return (1, 0.0, list);
    }
    let weighted: f32 = foods.iter().map(|f| f.nutrition as f32 * f.modifier).sum();
    let mut n = ((total as f32 * 0.6 * if repeats(&r.ings) { 0.8 } else { 1.0 }).floor() as i32).max(1);
    let mut m = (weighted / total as f32).max(0.0);
    if !r.cooked {
        n = ((n as f32 * 0.5).floor() as i32).max(1);
        m *= 0.5;
    }
    (n, m, list)
}

/// 有重样的料。
pub fn repeats(ings: &[String]) -> bool {
    (1..ings.len()).any(|i| ings[..i].contains(&ings[i]))
}

/// 吃一串加多少营养、饱和系数多少。
pub fn nutrition(s: &Stack) -> (i32, f32) {
    if own(s) == "secret_skewer" {
        let (n, m, _) = secret(s);
        return (n, m);
    }
    food(s.name()).map_or((0, 0.0), |f| (f.nutrition, f.modifier))
}

/// 盘里营养最高的那串（highestNutritionIndex）。
pub fn best(list: &[Stack]) -> Option<usize> {
    let mut best: Option<(usize, i32)> = None;
    for (i, s) in list.iter().enumerate() {
        let n = nutrition(s).0;
        if best.is_none_or(|b| n > b.1) {
            best = Some((i, n));
        }
    }
    best.map(|b| b.0)
}

/// 两个模组自己的食物带的效果（引擎的食物表里只有原版那些）。
fn bites(name: &str) -> &'static [Bite] {
    let ours = crate::table::item(name);
    let theirs = || name.strip_prefix(kaleidoscope_cookery::table::NS).and_then(|n| kaleidoscope_cookery::table::TABLE.items.iter().find(|i| i.name == n));
    ours.or_else(theirs).map_or(&[], |i| &i.effects)
}

fn effects_of(name: &str, roll: &mut dyn FnMut() -> f32) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = food(name).map_or(&[][..], |f| f.effects).iter().filter(|e| roll() < e.3).map(|e| Cmd::Potion(e.0, e.1, e.2)).collect();
    out.extend(kaleidoscope_cookery::items::affect(bites(name), roll));
    out
}

/// CursedSkewerItem：挡不住的那一下。
fn doom() -> Cause {
    let ty = DamageType {
        id: "kaleidoscope_grilling:ordinary_skewer".into(),
        message_id: "kaleidoscope_grilling.ordinary_skewer".into(),
        exhaustion: 0.0,
        scaling: Scaling::ByMob,
        sound: "entity.player.hurt",
        intentional: false,
        tags: vec!["bypasses_armor", "bypasses_invulnerability", "bypasses_resistance"],
    };
    Cause::Typed(Typed { ty: intern_damage_type(ty), by: By::Nobody })
}

/// 吃掉一串（finishFoodAndEffect 加 afterFoodCommitted），手里的由调用方减。
pub fn swallow(p: &Player, s: &Stack, now: u64, creative: bool, roll: &mut dyn FnMut() -> f32) -> Vec<Cmd> {
    let at = p.pos;
    let (n, m) = nutrition(s);
    let mut out = vec![Cmd::Eat { food: n, saturation: m }, sound("minecraft:entity.player.burp", at, 0.5, 0.9 + roll() * 0.1)];
    out.extend(effects_of(s.name(), roll));
    match own(s) {
        // 每块料的效果也吃进去（不算饱食），碗、瓶子还回来
        "secret_skewer" => {
            for x in secret(s).2 {
                let Some(f) = food(x.name()) else { continue };
                out.extend(effects_of(x.name(), roll));
                match x.name() {
                    "kaleidoscope_cookery:red_chili" => out.push(Cmd::Damage(2.0)),
                    "kaleidoscope_cookery:green_chili" => out.push(Cmd::Damage(1.0)),
                    _ => {}
                }
                out.extend(f.left.and_then(|l| Stack::named(l, 1)).filter(|_| !creative).map(Cmd::Give));
            }
        }
        "grilled_golden_skewer" => out.push(sound("minecraft:block.beacon.power_select", at, 0.8, 1.15)),
        // 吃了就死；有无敌的话先把无敌去掉，一半机会挡住
        "ordinary_skewer" => {
            let guard = effect("kaleidoscope_grilling:invincible").filter(|&e| p.vitals.has(e));
            out.extend(guard.map(Cmd::RemoveEffect));
            if guard.is_some() && roll() < 0.5 {
                out.push(sound("minecraft:item.shield.block", at, 1.0, 0.8));
                out.push(sound("minecraft:block.amethyst_block.chime", at, 0.8, 1.35));
                out.push(particles("minecraft:electric_spark", at + DVec3::Y, 28, DVec3::new(0.55, 0.7, 0.55), 0.12));
            } else {
                out.push(sound("minecraft:entity.item.break", at, 1.0, 0.65));
                out.push(sound("minecraft:entity.lightning_bolt.impact", at, 0.7, 0.55));
                out.push(particles("minecraft:damage_indicator", at + DVec3::Y, 24, DVec3::new(0.45, 0.65, 0.45), 0.12));
                out.push(particles("minecraft:large_smoke", at + DVec3::Y * 0.8, 18, DVec3::new(0.4, 0.6, 0.4), 0.04));
                out.push(Cmd::Hurt { cause: doom(), amount: f32::MAX });
            }
        }
        _ => {}
    }
    out.extend(finished(p, s, now));
    out
}

fn tick(ev: &mut PlayerTick, ctx: &mut modapi::Ctx) {
    let p = ev.actor.player;
    let now = ctx.game_time();
    let m = meal(p);
    if let Some((at, season)) = &m.due {
        if now > *at {
            settle(p, &m, season).into_iter().for_each(|c| ctx.cmd(c));
            ctx.cmd(note(Meal::default()));
        }
    } else if hot_in(ev.actor.held.clone(), now) || hot_in(ev.actor.offhand.clone(), now) {
        let effects = p.vitals.effects.iter().map(|e| (e.0.key(), e.1)).collect();
        let next = Meal { saturation: p.vitals.saturation, effects, ..m.clone() };
        if next != m {
            ctx.cmd(note(next));
        }
    }
    // HotFoodExpiryHandler：凉了的把记号去掉，好叠在一起
    if ev.tick % 20 == 0 {
        ctx.cmd(Cmd::edit(|cx| {
            let now = cx.edits.lv.time;
            for s in cx.items.slots.iter_mut().flatten() {
                clear_expired(s, now);
            }
        }));
    }
}

pub fn register(r: &mut Registrar) {
    let _ = MEAL.set(r.attachment("meal", AttachmentType::builder(Meal::default).build()));
    r.on::<PlayerTick>(Prio::Last, tick);
    r.on::<UseItemFinish>(Prio::Normal, |ev, ctx| {
        // 盘子自己不热，里面那串由 swallow 记
        if let Some(c) = finished(ev.actor.player, &ev.item, ctx.game_time()) {
            ctx.cmd(c);
        }
    });
}
