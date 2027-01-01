//! 场景测试：player-bow 的「附了魔的弓」（openspec 变更 enchantment-effects，任务 4.1）。附魔从官方 26.3 jar 里读，
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 真的拉弓、射、打中一头牛。箭有散布，所以伤害和退的方向都照打中之前那一支箭的速度算，不取平均。
//! 没附魔的弓在 `player_bow.rs`。

use crate::enchantment_effects_jar::{Ench, NONE, Play, near};
use crate::vanilla_extra::kind;
use game::access::EditWorld;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::Blocks;
use sim::attribute::Attribute;
use sim::item::Stack;
use sim::mob::{Dart, PLAYER, Pickup, Shot};
use sim::player::GameMode;
use sim::vitals::Cause;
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
    // 上一轮捡回来的不留
    p.g.inv.items[1..].fill(None);
    p.g.inv.items[9] = Stack::named("arrow", arrows).filter(|_| arrows > 0);
}

fn arrows(p: &Play) -> Vec<Shot> {
    p.g.mobs.shots.iter().filter(|s| s.arrow.is_some()).cloned().collect()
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
    // 只留这一头，免得箭打中上一轮的
    p.g.mobs.list.clear();
    let id = p.cow(COW);
    p.g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    id
}

/// 飞到打中牛为止，返回打中那一刻开头的箭。
#[track_caller]
fn hit(p: &mut Play, cow: u32) -> Shot {
    for _ in 0..20 {
        let [s] = &arrows(p)[..] else { panic!("前提：只有一支箭") };
        let m = p.g.mobs.get_mut(cow).unwrap();
        (m.pos, m.vel, m.on_ground) = (COW, DVec3::ZERO, true);
        p.tick();
        if arrows(p).is_empty() {
            assert!(p.lost(cow) > 0.0, "前提：打中了牛");
            return s.clone();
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
        assert!(!s.arrow.clone().unwrap().crit, "前提：不是暴击");
        near(p.lost(id), plain(&s, base));

        // 拉满：暴击再加 0 到 伤害 / 2 + 1 点。没附魔的至多 7 + 4 = 11，力量 V 至少 14，分得开
        bow(&mut p, ench, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL, DOWN);
        let s = hit(&mut p, id);
        assert!(s.arrow.clone().unwrap().crit, "前提：是暴击");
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
    let strong = p.g.inv.items[0].clone();
    p.hold("bow", NONE);
    let weak = p.g.inv.items[0].clone();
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

/// 隔着一片水射牛：水在 z 从 `from` 到 `to` 的格子里。返回牛还要烧几刻，和打中那一刻开头的箭。
#[track_caller]
fn through_water(p: &mut Play, from: i32, to: i32) -> (i16, Shot) {
    let water = reg().default_of("water").expect("有水");
    let cells = move || (-2..=2).flat_map(move |x|(64..=67).flat_map(move |y| (from..=to).map(move |z| [x, y, z])));
    bow(p, &[("flame", 1)], 1);
    let id = cow(p);
    p.w.apply(&cells().map(|c| (c, water)).collect::<Vec<_>>());
    shoot(p, FULL, DOWN);
    let s = hit(p, id);
    p.w.apply(&cells().map(|c| (c, world::AIR)).collect::<Vec<_>>());
    (p.g.mobs.get(id).unwrap().fire.max(0), s)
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
    assert_eq!(through_water(&mut p, 2, 3).0, 0, "两格厚的水");
    assert_eq!(through_water(&mut p, 2, 2).0, 0, "一格厚的水");
    // 审查 4.3 第 1 条：过水和打中在同一刻（`applyEffectsFromBlocks` 在 `hitTargetsOrDeflectSelf` 前面）
    let (fire, s) = through_water(&mut p, 4, 4);
    assert!(s.pos.z < 4.0 && s.arrow.unwrap().fire > 0, "前提：这一刻开头还没到水、还着着火，在 {}", s.pos);
    assert_eq!(fire, 0, "贴着牛的水");
}

// 审查 4.3 第 2 条：末影人躲开箭、不掉血，但是火留着，箭也不弹开（`Enderman.projectileReceivesSideEffectsOnHit`）
#[test]
fn 火矢点着末影人() {
    let mut p = Play::new();
    bow(&mut p, &[("flame", 1)], 1);
    let id = p.mob(kind("enderman"), COW);
    shoot(&mut p, FULL, DOWN);
    for _ in 0..10 {
        let m = p.g.mobs.get_mut(id).unwrap();
        if m.fire > 0 {
            break;
        }
        (m.pos, m.vel) = (COW, DVec3::ZERO);
        p.tick();
    }
    assert!(p.g.mobs.get(id).unwrap().fire > 80, "着火 5 秒");
    let [s] = &arrows(&p)[..] else { panic!("箭还在") };
    assert!(s.arrow.clone().unwrap().in_ground || s.vel.z > 0.0, "没有弹回来：{}", s.vel);
}

// 审查 4.3 第 2 轮：箭停在碰着末影人的地方，下一刻接着飞；身后贴着的营火照样点着（`AbstractArrow.stepMoveAndHit`）
#[test]
fn 末影人身后的营火() {
    let mut p = Play::new();
    let back = COW.floor().as_ivec3() + IVec3::new(0, 1, 1);
    let campfire = reg().with(reg().default_of("campfire").unwrap(), "lit", "false");
    p.w.apply(&[(back.to_array(), campfire), ((back - IVec3::Y).to_array(), world::STONE)]);
    bow(&mut p, &[("flame", 1)], 1);
    let id = p.mob(kind("enderman"), COW);
    shoot(&mut p, FULL, 2.0);
    let lit = |p: &Play| reg().is(p.w.block(back.x, back.y, back.z), "lit", "true");
    for _ in 0..10 {
        let m = p.g.mobs.get_mut(id).unwrap();
        if m.fire > 0 {
            break;
        }
        (m.pos, m.vel) = (COW, DVec3::ZERO);
        p.tick();
    }
    assert!(p.g.mobs.get(id).unwrap().fire > 0, "前提：碰着了");
    let s = arrows(&p)[0].clone();
    let a = s.arrow.unwrap();
    assert!(!a.in_ground && a.crit && s.vel.z > 2.0 && !lit(&p), "还没碰到营火：{} {}", s.pos, s.vel);
    // 躲开了的不在这里；没躲开的见下一个测试
    p.g.mobs.get_mut(id).unwrap().pos = COW + DVec3::X * 20.0;
    for _ in 0..3 {
        p.tick();
    }
    assert!(lit(&p));
}

// 审查 4.3 第 3 轮：躲不开的（传送失败）留在原地，箭从它身上穿过去，不停在半空
#[test]
fn 箭穿过躲不开的末影人() {
    let mut p = Play::new();
    bow(&mut p, &[("flame", 1)], 1);
    let id = p.mob(kind("enderman"), COW);
    shoot(&mut p, FULL, 2.0);
    let mut touched = false;
    for _ in 0..6 {
        let m = p.g.mobs.get_mut(id).unwrap();
        touched |= m.fire > 0;
        (m.pos, m.vel, m.fire) = (COW, DVec3::ZERO, 0);
        p.tick();
    }
    assert!(touched, "前提：碰着了");
    let z = arrows(&p)[0].pos.z;
    assert!(z > COW.z + 5.0, "箭在 {z}");
}

// 以前就有（`7a5ee7359`）：牛贴着墙站，满弓的暴击照算（`AbstractArrow.onHitBlock` 才去掉 `isCritArrow`）。
// 速度约 3、基础 2 是 6 点，散布大时 7 点；暴击再加 0 到 4 点：30 箭都不超过 7 的机会不到 0.4^30
#[test]
fn 墙前面的牛也挨暴击() {
    let mut p = Play::new();
    let c = COW.floor().as_ivec3();
    let wall: Vec<_> = (-1..=1).flat_map(|x| (0..3).map(move |y| ([c.x + x, c.y + y, c.z + 1], world::STONE))).collect();
    p.w.apply(&wall);
    let mut most = 0.0f32;
    for _ in 0..30 {
        bow(&mut p, NONE, 1);
        let id = cow(&mut p);
        shoot(&mut p, FULL, DOWN);
        hit(&mut p, id);
        most = most.max(p.lost(id));
    }
    assert!(most > 7.0, "最多一箭 {most}");
}

// `TntBlock`、`CampfireBlock`、`AbstractCandleBlock` 的 `onProjectileHit`：着火的箭点着它们，没着火的不点
#[test]
fn 火矢点着方块() {
    let mut p = Play::new();
    let at = IVec3::new(0, 65, 5);
    let unlit = |name: &str| {
        let id = reg().default_of(name).unwrap_or_else(|| panic!("有 {name}"));
        if name == "tnt" { id } else { reg().with(id, "lit", "false") }
    };
    for name in ["tnt", "campfire", "candle_cake"] {
        for (ench, lights) in [(NONE, false), (&[("flame", 1)][..], true)] {
            p.g.lv.tnt.clear();
            p.w.apply(&[(at.to_array(), unlit(name))]);
            bow(&mut p, ench, 1);
            shoot(&mut p, FULL, 2.0);
            for _ in 0..5 {
                p.tick();
            }
            let now = p.w.block(at.x, at.y, at.z);
            if name == "tnt" {
                assert_eq!((now == world::AIR, p.g.lv.tnt.len()), (lights, lights as usize), "TNT，{ench:?}");
            } else {
                assert_eq!(reg().is(now, "lit", "true"), lights, "{name}，{ench:?}");
                assert!(lights || arrows(&p)[0].pos.z < 6.0, "前提：打在 {name} 上");
            }
            p.w.apply(&[(at.to_array(), world::AIR)]);
        }
    }
}

// ---------------- 荆棘 ----------------

// thorns.json 的 `post_attack` 也管箭：荆棘 III 每次 45% 反 1 到 5 点给射箭的，反伤的那一下掉盔甲 2 点耐久
#[test]
fn 箭触发荆棘() {
    let mut p = Play::new();
    let chest = crate::enchantment_wear_jar::make(&mut p, "diamond_chestplate", &[("thorns", 3)]);
    let mut back = 0;
    for _ in 0..40 {
        bow(&mut p, NONE, 1);
        let id = cow(&mut p);
        p.g.mobs.get_mut(id).unwrap().set_item_slot(modapi::EquipmentSlot::Chest, chest.clone());
        shoot(&mut p, FULL, DOWN);
        p.g.player.vitals.health = 20.0;
        let s = hit(&mut p, id);
        let lost = 20.0 - p.g.player.vitals.health;
        let wear = p.g.mobs.get(id).unwrap().item_by_slot(modapi::EquipmentSlot::Chest).unwrap().damage;
        if lost > 0.0 {
            assert!((1.0..=5.0).contains(&lost), "反了 {lost}");
            assert_eq!(wear, 2, "反伤磨盔甲");
            // 照牛的位置推开，不是照箭
            assert!(p.g.player.knock.z < -0.3, "{}，箭 {}", p.g.player.knock, s.vel);
            back += 1;
        } else {
            assert_eq!(wear, 0);
        }
    }
    // 射箭的还在受伤冷却里：不掉血，也不推（`LivingEntity.hurtServer` 先看冷却）
    for _ in 0..40 {
        bow(&mut p, NONE, 1);
        let id = cow(&mut p);
        p.g.mobs.get_mut(id).unwrap().set_item_slot(modapi::EquipmentSlot::Chest, chest.clone());
        shoot(&mut p, FULL, DOWN);
        let me = &mut p.g.player;
        (me.vitals.health, me.vitals.cooldown, me.vitals.last_hurt, me.knock) = (20.0, 20, 10.0, DVec3::ZERO);
        hit(&mut p, id);
        assert!(p.g.player.vitals.cooldown > 10, "前提：还在冷却里");
        assert_eq!((p.g.player.vitals.health, p.g.player.knock), (20.0, DVec3::ZERO));
    }
    // 0.55^40 不到 1e-10；40 次都反是 0.45^40
    assert!((1..40).contains(&back), "40 箭反了 {back} 次");
}

// 审查 4.3 第 5 条的同一条路：着火的箭射中玩家点着 5 秒，穿荆棘的反给射箭的生物
#[test]
fn 玩家中着火的箭() {
    let mut p = Play::new();
    p.wear("chest", "diamond_chestplate", &[("thorns", 3)]);
    p.ready();
    let id = p.mob(kind("zombie"), DVec3::new(0.5, 64.0, 9.5));
    let mut back = 0;
    for _ in 0..40 {
        p.home();
        p.g.player.vitals.cooldown = 0;
        p.g.player.vitals.fire = 0;
        p.g.inv.armor[2].as_mut().unwrap().damage = 0;
        let m = p.g.mobs.get_mut(id).unwrap();
        (m.health, m.invul, m.fire) = (20.0, 0, 0);
        let vel = DVec3::new(0.0, 0.0, -2.0);
        let out = &mut p.g.mobs.out;
        out.shot_by.push((out.shot.len(), Dart { weapon: None, owner: id, vel, on_fire: true, stack: Stack::named("arrow", 1).expect("有箭") }));
        out.shot.push((Cause::Arrow(kind("zombie")), 4.0, DVec3::new(0.5, 64.0, 2.5), PLAYER));
        p.g.world_tick(&mut p.w, false);
        assert!(p.g.player.vitals.health < 20.0, "前提：打伤了");
        assert_eq!(p.g.player.vitals.fire, 100, "着火 5 秒");
        back += (p.g.mobs.get(id).unwrap().health < 20.0) as usize;
    }
    assert!((1..40).contains(&back), "40 箭反了 {back} 次");
}

// ---------------- 无限 ----------------

/// 朝脚前的地上射一支，等它扎稳、不抖了（`shakeTime` 7 刻），再走到它上面。
#[track_caller]
fn stick_and_step_on(p: &mut Play) {
    shoot(p, FULL, 40.0);
    for _ in 0..15 {
        p.tick();
    }
    let [s] = &arrows(p)[..] else { panic!("前提：箭还在") };
    assert!(s.arrow.clone().unwrap().in_ground, "前提：扎在地上");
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
    assert_eq!(arrows(&p)[0].arrow.clone().unwrap().pickup, Pickup::CreativeOnly);

    bow(&mut p, INFINITY, 1);
    stick_and_step_on(&mut p);
    assert_eq!((arrows(&p).len(), count(&p)), (1, 1), "捡不起来，也不多");
    assert_eq!(p.g.inv.items[0].clone().expect("弓没了").damage, 1, "弓照样磨 1 点");
    p.g.player.set_mode(GameMode::Creative);
    for _ in 0..2 {
        p.tick();
    }
    assert!(arrows(&p).is_empty(), "创造模式捡得起来");
}

// player-bow / 附了魔的弓 / 无限（药箭照样用掉、捡得回来：infinity.json 的条件是 `match_tool` `minecraft:arrow`）
#[test]
fn 无限不省药箭() {
    let mut p = Play::new();
    let ammo = crate::potions::filled("tipped_arrow", "swiftness");
    bow(&mut p, INFINITY, 0);
    p.g.inv.items[9] = Some(Stack { count: 2, ..ammo.clone() });
    shoot(&mut p, FULL, 40.0);
    assert_eq!(p.g.inv.items[9].as_ref(), Some(&ammo), "少一支");
    let shots = arrows(&p);
    let a = shots[0].arrow.as_ref().unwrap();
    assert_eq!((&a.stack, a.pickup), (&ammo, Pickup::Allowed));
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

// 审查 4.3 第 4 条：关了 `mob_griefing`，生物的火箭点不着 TNT 和营火（`Projectile.mayInteract`），蜡烛不看这条规则；射箭的已经不在了也点得着
#[test]
fn 生物的火箭看不看规则() {
    let at = IVec3::new(0, 65, 5);
    for (griefing, gone) in [(1, false), (0, false), (0, true)] {
        for name in ["campfire", "candle_cake"] {
            let mut p = Play::new();
            assert!(p.g.lv.game_rules.set(sim::gamerules::Rule::MOB_GRIEFING, griefing));
            let id = reg().with(reg().default_of(name).unwrap(), "lit", "false");
            p.w.apply(&[(at.to_array(), id)]);
            bow(&mut p, &[("flame", 1)], 1);
            shoot(&mut p, FULL, 2.0);
            let zombie = p.mob(kind("zombie"), DVec3::new(0.5, 64.0, -9.5));
            if gone {
                p.g.mobs.list.clear();
            }
            p.g.mobs.shots.last_mut().unwrap().arrow.as_mut().unwrap().owner = zombie;
            for _ in 0..5 {
                p.tick();
            }
            assert_eq!(p.g.mobs.get(zombie).is_none(), gone, "前提：射箭的在不在");
            let lit = reg().is(p.w.block(at.x, at.y, at.z), "lit", "true");
            assert_eq!(lit, griefing == 1 || gone || name == "candle_cake", "{name}，规则 {griefing}，不在了 {gone}");
        }
    }
}

// ---------------- 数据包 ----------------

// 统一审查：数据包把冲击写成无穷大，中箭的牛速度不变成无穷大（`Entity.setDeltaMovement`）
#[test]
fn 冲击是无穷大() {
    let mut c = crate::enchantments::game(Some(&crate::enchantments_jar::jar()));
    let punch = r##"{"description":"x","supported_items":"#minecraft:enchantable/bow","weight":7,"max_level":2,"anvil_cost":1,"slots":["mainhand"],
        "min_cost":{"base":1,"per_level_above_first":11},"max_cost":{"base":21,"per_level_above_first":11},
        "effects":{"minecraft:knockback":[{"effect":{"type":"minecraft:add","value":1e39}}]}}"##;
    c.write("data/minecraft/enchantment/punch.json", punch);
    c.reopen();
    let mut p = Play::over(c);
    let read = p.g.cmd.engine.enchantments().get("minecraft:punch").map(|e| (e.weight, e.works.missed.len(), format!("{:?}", e.works)));
    assert!(read.is_some_and(|w| (w.0, w.1) == (7, 0) && !w.2.contains("[]")), "前提：用的是数据包里的冲击");
    bow(&mut p, &[("punch", 1)], 1);
    let id = cow(&mut p);
    shoot(&mut p, FULL - 1, DOWN);
    hit(&mut p, id);
    p.tick();
    let m = p.g.mobs.get(id).unwrap();
    assert!(m.vel.is_finite() && m.pos.is_finite(), "{} {}", m.vel, m.pos);
}
