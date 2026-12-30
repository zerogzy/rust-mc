//! 场景测试：player-bow 的「附了魔的弓」（openspec 变更 enchantment-effects，任务 4.1）。附魔从官方 26.3 jar 里读，
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 真的拉弓、射、打中一头牛。箭有散布，所以伤害和退的方向都照打中之前那一支箭的速度算，不取平均。
//! 没附魔的弓在 `player_bow.rs`。

use crate::enchantment_effects_jar::{Ench, NONE, Play, near};
use game::access::EditWorld;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::Blocks;
use sim::attribute::Attribute;
use sim::item::Stack;
use sim::mob::{Pickup, Shot};
use sim::player::GameMode;
use world::blocks::reg;

// ---------------- 辅助 ----------------

const POWER: Ench<'static> = &[("power", 5)];
const INFINITY: Ench<'static> = &[("infinity", 1)];
/// 牛在 5 格外：箭每刻飞不到 3.1 格，头一刻够不着。
const COW: DVec3 = DVec3::new(0.5, 64.0, 5.5);
/// 拉这么多刻是满的，箭是暴击；少一刻就不是（`BowItem.getPowerForTime`）。
const FULL: u32 = 20;
/// 低头这么多度，打在牛身上：眼睛下面 0.1 格射出去，高 1.52，牛高 1.4。
const DOWN: f32 = 10.0;

/// 主手换成这样的弓，背包里放 `arrows` 支箭。
#[track_caller]
fn bow(p: &mut Play, ench: Ench, arrows: u8) {
    p.g.mobs.shots.clear();
    p.hold("bow", ench);
    p.g.inv.items[9] = Stack::named("arrow", arrows).filter(|_| arrows > 0);
}

fn arrows(p: &Play) -> Vec<Shot> {
    p.g.mobs.shots.iter().filter(|s| s.arrow.is_some()).copied().collect()
}

/// 拉 `held` 刻再松手，走到箭射出来那一刻。
#[track_caller]
fn shoot(p: &mut Play, held: u32, x_rot: f32) {
    (p.g.player.y_rot, p.g.player.x_rot) = (0.0, x_rot);
    p.g.act(Action::UseItem, &mut p.w);
    for _ in 0..held {
        p.tick();
    }
    p.g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut p.w);
    p.tick();
    assert_eq!(arrows(p).len(), 1, "前提：射出去一支，还在飞");
}

/// 一头走不动的牛，免得它自己走的那一点混进速度里。
fn cow(p: &mut Play) -> u32 {
    let id = p.cow(COW);
    p.g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    id
}

/// 飞到打中牛为止，返回打中那一刻开头的箭。
#[track_caller]
fn hit(p: &mut Play, cow: u32) -> Shot {
    for _ in 0..20 {
        let [s] = arrows(p)[..] else { panic!("前提：只有一支箭") };
        let m = p.g.mobs.get_mut(cow).unwrap();
        (m.pos, m.vel, m.on_ground) = (COW, DVec3::ZERO, true);
        p.tick();
        if arrows(p).is_empty() {
            assert!(p.lost(cow) > 0.0, "前提：打中了牛");
            return s;
        }
    }
    panic!("20 刻没打中牛：{:?}", arrows(p));
}

/// `AbstractArrow.onHitEntity`：ceil(速度 × 基础伤害)，不算暴击。
fn plain(s: &Shot, base: f64) -> f32 {
    (s.vel.length() * base).ceil() as f32
}

fn count(p: &Play) -> u32 {
    p.g.inv.items.iter().flatten().filter(|s| s.name() == "arrow").map(|s| s.count as u32).sum()
}

// ---------------- 力量 ----------------

// player-bow / 附了魔的弓 / 力量
// power.json：1 + 0.5 × (级数 − 1)，加在基础伤害 2 上：I 级 3，V 级 5。打中的时候才加（`EnchantmentHelper.modifyDamage`），再乘速度
#[test]
fn 力量() {
    let mut p = Play::new();
    for (ench, base) in [(NONE, 2.0), (&[("power", 1)][..], 3.0), (POWER, 5.0)] {
        // 差一刻拉满：没有暴击，一点不差
        bow(&mut p, ench, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL - 1, DOWN);
        let s = hit(&mut p, id);
        assert!(!s.arrow.unwrap().crit, "前提：不是暴击");
        near(p.lost(id), plain(&s, base));

        // 拉满：暴击再加 0 到 伤害 / 2 + 1 点。没附魔的至多 7 + 4 = 11，力量 V 至少 14，分得开
        bow(&mut p, ench, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL, DOWN);
        let s = hit(&mut p, id);
        assert!(s.arrow.unwrap().crit, "前提：是暴击");
        let least = plain(&s, base);
        let most = least + (least as u32 / 2 + 1) as f32;
        assert!((least..=most).contains(&p.lost(id)), "{ench:?}：掉了 {}，应在 {least} 到 {most}", p.lost(id));
    }
}

// player-bow / 附了魔的弓（需求正文：箭记住射它的弓，射出去以后换了手里的东西不影响）
#[test]
fn 射出去以后换了手里的() {
    let mut p = Play::new();
    p.hold("bow", POWER);
    let strong = p.g.inv.items[0];
    p.hold("bow", NONE);
    let weak = p.g.inv.items[0];
    for (ench, then, base) in [(POWER, weak, 5.0), (POWER, None, 5.0), (NONE, strong, 2.0)] {
        bow(&mut p, ench, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL - 1, DOWN);
        p.g.inv.items[0] = then;
        let s = hit(&mut p, id);
        near(p.lost(id), plain(&s, base));
    }
}

// player-bow / 附了魔的弓（需求正文）：弓在副手一样算。`EnchantmentHelper.modifyDamage` 只看射它的那把弓，不看 json 的 `slots`
#[test]
fn 副手的弓() {
    let mut p = Play::new();
    bow(&mut p, POWER, 1);
    p.g.inv.offhand = p.g.inv.items[0].take();
    p.ready();
    let id = cow(&mut p);
    shoot(&mut p, FULL - 1, DOWN);
    let s = hit(&mut p, id);
    near(p.lost(id), plain(&s, 5.0));
}

// ---------------- 冲击 ----------------

// player-bow / 附了魔的弓 / 冲击
// 先是每支箭都有的 0.4（`LivingEntity.dealDefaultKnockback`，方向是箭飞的方向）；冲击再推一下
// 水平 级数 × 0.6 × (1 − 击退抗性)、往上 0.1（`AbstractArrow.doKnockback`，`Entity.push` 直接加，不先减半）。
// punch.json：每级 1，II 级是 1.2
#[test]
fn 冲击() {
    let mut p = Play::new();
    for resist in [0.0, 0.5] {
        let mut up = Vec::new();
        for (ench, extra) in [(NONE, 0.0), (&[("punch", 1)][..], 0.6), (&[("punch", 2)][..], 1.2)] {
            bow(&mut p, ench, 1);
            let id = cow(&mut p);
            p.g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::KnockbackResistance, Some(resist));
            shoot(&mut p, FULL - 1, DOWN);
            let s = hit(&mut p, id);
            near(p.lost(id), plain(&s, 2.0));
            let v = p.g.mobs.get(id).unwrap().vel;
            let want = s.vel.with_y(0.0).normalize() * (0.4 + extra) * (1.0 - resist);
            assert!(v.with_y(0.0).distance(want) < 1e-6, "{ench:?}，抗性 {resist}：是 {v}，水平的应是 {want}");
            up.push(v.y);
        }
        for y in &up[1..] {
            assert!((y - up[0] - 0.1).abs() < 1e-6, "往上多 0.1，抗性不减它：{up:?}");
        }
    }
}

// ---------------- 火矢 ----------------

/// 隔着一片水射牛：水在 z 从 2 到 `to` 的格子里。返回牛还要烧几刻。
#[track_caller]
fn through_water(p: &mut Play, to: i32) -> i16 {
    let water = reg().default_of("water").expect("有水");
    let cells = move || (-2..=2).flat_map(move |x|(64..=67).flat_map(move |y| (2..=to).map(move |z| [x, y, z])));
    bow(p, &[("flame", 1)], 1);
    let id = cow(p);
    p.w.apply(&cells().map(|c| (c, water)).collect::<Vec<_>>());
    shoot(p, FULL, DOWN);
    hit(p, id);
    p.w.apply(&cells().map(|c| (c, world::AIR)).collect::<Vec<_>>());
    p.g.mobs.get(id).unwrap().fire.max(0)
}

// player-bow / 附了魔的弓 / 火矢
// 箭着着火时点着打中的 5 秒，100 刻（`AbstractArrow.onHitEntity`）；生物先走、箭后走，这一刻还没烧掉
#[test]
fn 火矢() {
    let mut p = Play::new();
    for (ench, fire) in [(NONE, 0), (&[("flame", 1)][..], 100)] {
        bow(&mut p, ench, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL, DOWN);
        hit(&mut p, id);
        assert_eq!(p.g.mobs.get(id).unwrap().fire.max(0), fire, "{ench:?}");
    }
}

// player-bow / 附了魔的弓 / 火矢（箭穿过水以后不点火）
// 厚的：箭有一刻停在水里（`AbstractArrow.tick` 的 `isInWaterOrRain`）。薄的一格：一刻就飞过去了，照样灭——
// 26.3 看这一刻经过的每一格（`Entity.applyEffectsFromBlocks`，`WaterFluid.entityInside` 交出 `EXTINGUISH`）
#[test]
fn 火矢穿过水() {
    let mut p = Play::new();
    let water = reg().default_of("water").expect("有水");
    assert_ne!(p.w.block(0, 65, 2), water, "前提：平常没有水");
    assert_eq!(through_water(&mut p, 3), 0, "两格厚的水");
    assert_eq!(through_water(&mut p, 2), 0, "一格厚的水");
}

// ---------------- 无限 ----------------

/// 朝脚前的地上射一支，等它扎稳、不抖了（`shakeTime` 7 刻），再走到它上面。
#[track_caller]
fn stick_and_step_on(p: &mut Play) {
    shoot(p, FULL, 40.0);
    for _ in 0..15 {
        p.tick();
    }
    let [s] = arrows(p)[..] else { panic!("前提：箭还在") };
    assert!(s.arrow.unwrap().in_ground, "前提：扎在地上");
    p.g.player.pos = DVec3::new(s.pos.x, 64.0, s.pos.z);
    for _ in 0..2 {
        p.tick();
    }
}

// player-bow / 附了魔的弓 / 无限
// infinity.json 把用掉的箭改成 0（`ProjectileWeaponItem.useAmmo`），用 0 支的箭标着 `INTANGIBLE_PROJECTILE`，只有创造模式捡得起来
#[test]
fn 无限() {
    let mut p = Play::new();
    // 没附魔的：用掉一支，捡得回来
    bow(&mut p, NONE, 1);
    stick_and_step_on(&mut p);
    assert_eq!((arrows(&p).len(), count(&p)), (0, 1), "前提：平常的捡得回来");

    bow(&mut p, INFINITY, 1);
    shoot(&mut p, FULL, 40.0);
    assert_eq!(count(&p), 1, "射完还是 1 支");
    assert_eq!(arrows(&p)[0].arrow.unwrap().pickup, Pickup::CreativeOnly);

    bow(&mut p, INFINITY, 1);
    stick_and_step_on(&mut p);
    assert_eq!((arrows(&p).len(), count(&p)), (1, 1), "捡不起来，也不多");
    assert_eq!(p.g.inv.items[0].expect("弓没了").damage, 1, "弓照样磨 1 点");
    p.g.player.set_mode(GameMode::Creative);
    for _ in 0..2 {
        p.tick();
    }
    assert!(arrows(&p).is_empty(), "创造模式捡得起来");
}

// player-bow / 附了魔的弓 / 无限（身上一支都没有时拉不开弓）：`BowItem.use` 只看有没有箭，不看附魔
#[test]
fn 无限也要有一支箭() {
    let mut p = Play::new();
    for (n, draws) in [(1, true), (0, false)] {
        bow(&mut p, INFINITY, n);
        p.g.act(Action::UseItem, &mut p.w);
        p.tick();
        assert_eq!(p.g.hands_on.eating.is_some(), draws, "有 {n} 支箭");
        for _ in 0..FULL {
            p.tick();
        }
        p.g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut p.w);
        p.tick();
        assert_eq!(arrows(&p).len(), draws as usize, "有 {n} 支箭");
    }
}
