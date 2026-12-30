//! 场景测试：举盾挡伤害（openspec 变更 vanilla-extra-shields，specs/vanilla-extra-shields/spec.md 的「举盾挡伤害」「挡住以后怎样」
//! 「盾牌的耐久」「斧头停用盾牌」「弹回去的箭」），不读官方 jar。
//!
//! 期望值照 26.3 `LivingEntity.hurtServer`、`applyItemBlocking`，`BlocksAttacks`，`Items.SHIELD`，`AbstractArrow`，`ProjectileDeflection`。
//! 角度、种类、数量这些成批的，真的举起盾牌以后直接交给 `Player::hurt_by`；僵尸、箭、爆炸、玩家打玩家走 `game::Game` 的一刻。

use crate::banners::{Flat, game, stack};
use crate::shields::shield;
use crate::vanilla_extra::kind;
use game::{Action, Game, NoHost, PlayerAct, Pointed, Show, Someone};
use glam::{DVec3, IVec3};
use modapi::EquipmentSlot;
use modtest::sim;
use sim::attribute::Attribute;
use sim::blocking::{Hit, Hurt, disable_seconds};
use sim::commands::Me;
use sim::commands::snbt;
use sim::components;
use sim::damage_type::{By, Typed, vanilla};
use sim::effect::MobEffectInstance;
use sim::enchantment::ENCHANTMENTS;
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::level::Event;
use sim::mob::{Arrow, PLAYER, Pickup};
use sim::player::{GameMode, Player};
use sim::vitals::{Cause, Effect};
use world::{AIR, reg};

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 正前方（朝南，+z）2 格。
const FRONT: DVec3 = DVec3::new(0.5, 64.0, 2.5);
const BLOCK: &str = "item.shield.block";
const BREAK: &str = "item.shield.break";
const HURT: &str = "entity.player.hurt";

// ---------------- 辅助 ----------------

/// 站在平地上朝南平视，半夜（僵尸不着火），普通难度（伤害不缩放），不自己回血，主手拿 `held`。
fn arena(mode: GameMode, held: Slot) -> (Game, Flat) {
    let (mut g, w) = game(mode);
    g.lv.game_rules.set(Rule::NATURAL_HEALTH_REGENERATION, 0);
    g.time.set(18_000.0);
    assert_eq!(g.lv.difficulty, Difficulty::Normal, "前提：普通难度");
    face(&mut g.player, 0.0);
    g.player.x_rot = 0.0;
    g.inv.items[0] = held;
    (g, w)
}

fn face(p: &mut Player, yaw: f32) {
    (p.y_rot, p.y_head_rot, p.y_body_rot) = (yaw, yaw, yaw);
}

/// 走一刻，返回响了哪些声音。
fn tick(g: &mut Game, w: &mut Flat) -> Vec<String> {
    let shows = g.tick_all(w, &mut [] as &mut [(u32, NoHost)]).shows;
    shows.iter().filter_map(|s| if let Show::Sound { sound, .. } = s { Some(sound.trim_start_matches("minecraft:").to_string()) } else { None }).collect()
}

fn ticks(g: &mut Game, w: &mut Flat, n: u32) {
    for _ in 0..n {
        tick(g, w);
    }
}

fn times(heard: &[String], name: &str) -> usize {
    heard.iter().filter(|s| *s == name).count()
}

/// 按住右键，走到正好举了 `n` 刻。
#[track_caller]
fn raise(g: &mut Game, w: &mut Flat, n: u32) {
    g.act(Action::UseItem, w);
    for _ in 0..=n {
        tick(g, w);
        if g.player.holding != 0 && g.player.held_for == n {
            return;
        }
    }
    panic!("前提：举了 {n} 刻，实际手 {}、{} 刻", g.player.holding, g.player.held_for);
}

/// 举好了盾牌的一局。
#[track_caller]
fn raised() -> (Game, Flat) {
    let (mut g, mut w) = arena(GameMode::Survival, Some(shield()));
    raise(&mut g, &mut w, 10);
    (g, w)
}

fn hurt(g: &mut Game, hit: Hit) -> Hurt {
    g.player.hurt_by(&|_: IVec3| AIR, hit)
}

/// 满血、不在无敌时间里挨一下，返回掉了多少血。
fn strike(g: &mut Game, hit: Hit) -> f32 {
    let v = &mut g.player.vitals;
    (v.health, v.cooldown, v.last_hurt) = (20.0, 0, 0.0);
    hurt(g, hit);
    20.0 - g.player.vitals.health
}

fn zombie_hit(damage: f32) -> Hit {
    Hit::new(Cause::Mob(kind("zombie")), damage).from(FRONT)
}

#[track_caller]
fn near(got: f32, want: f32, why: &str) {
    assert!((got - want).abs() < 1e-4, "{why}：应是 {want}，是 {got}");
}

/// 主手那件掉了多少耐久；挨打掉的先记在身上，走一刻才写回物品栏。
#[track_caller]
fn worn(g: &mut Game, w: &mut Flat) -> u16 {
    tick(g, w);
    g.inv.items[0].clone().expect("主手的东西还在").damage
}

// ---------------- 举盾挡伤害 ----------------

// vanilla-extra-shields / 举盾挡伤害 / 举够 5 刻才挡
// block_delay_seconds 0.25 × 20 = 5
#[test]
fn 举够5刻才挡() {
    for (held, lost) in [(4, 5.0), (5, 0.0)] {
        let (mut g, mut w) = arena(GameMode::Survival, Some(shield()));
        raise(&mut g, &mut w, held);
        near(strike(&mut g, zombie_hit(5.0)), lost, &format!("举了 {held} 刻"));
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 角度
#[test]
fn 水平90度以内才挡() {
    for pitch in [0.0, -90.0, -60.0, 60.0, 90.0] {
        let (mut g, mut w) = arena(GameMode::Survival, Some(shield()));
        g.player.x_rot = pitch;
        raise(&mut g, &mut w, 10);
        assert_eq!((g.player.x_rot, g.player.y_rot, g.player.pos), (pitch, 0.0, FEET), "前提：朝向和位置没变");
        let slant = |deg: f64| DVec3::new(deg.to_radians().sin(), 0.0, deg.to_radians().cos());
        // 90 度的两个直接写，免得 cos(90°) 不是 0
        let cases = [
            ("正前方", DVec3::Z, true),
            ("左侧 90 度", DVec3::X, true),
            ("右侧 90 度", DVec3::NEG_X, true),
            ("左侧 91 度", slant(91.0), false),
            ("右侧 91 度", slant(-91.0), false),
            ("正后方", DVec3::NEG_Z, false),
        ];
        for (name, dir, blocked) in cases {
            // 只看水平方向：来处高低不算
            for up in [0.0, 5.0, -5.0] {
                let hit = Hit { from: Some(FEET + dir * 2.0 + DVec3::Y * up), ..zombie_hit(5.0) };
                near(strike(&mut g, hit), if blocked { 0.0 } else { 5.0 }, &format!("{name}，来处高 {up}，俯仰 {pitch}"));
            }
        }
    }
}

/// 26.3 `DamageTypeTagsProvider`：`BYPASSES_ARMOR` 的 19 种，加上 `BYPASSES_SHIELD` 自己的 11 种。
const BYPASSES_SHIELD: [&str; 30] = [
    "on_fire",
    "in_wall",
    "cramming",
    "drown",
    "fly_into_wall",
    "generic",
    "wither",
    "dragon_breath",
    "starve",
    "fall",
    "ender_pearl",
    "freeze",
    "stalagmite",
    "magic",
    "indirect_magic",
    "out_of_world",
    "generic_kill",
    "sonic_boom",
    "outside_border",
    "cactus",
    "campfire",
    "dry_out",
    "falling_anvil",
    "falling_stalactite",
    "hot_floor",
    "sulfur_cube_hot",
    "in_fire",
    "lava",
    "lightning_bolt",
    "sweet_berry_bush",
];

// vanilla-extra-shields / 举盾挡伤害 / 挡不住的伤害（标签里的每一种）、挡得住的伤害（其余的每一种）
#[test]
fn 原版的每种伤害() {
    let typed = |id: &str| {
        let ty = vanilla().iter().find(|t| t.id == format!("minecraft:{id}")).unwrap_or_else(|| panic!("没有伤害种类 {id}"));
        Cause::Typed(Typed { ty, by: By::Nobody })
    };
    let zombie = kind("zombie");
    let mut cases: Vec<(Cause, bool)> = BYPASSES_SHIELD.iter().map(|id| (typed(id), false)).collect();
    let others: Vec<&str> = vanilla().iter().map(|t| t.id.trim_start_matches("minecraft:")).filter(|id| !BYPASSES_SHIELD.contains(id)).collect();
    assert_eq!(others.len(), 51 - 30, "前提：原版一共 51 种");
    cases.extend(others.iter().map(|id| (typed(id), true)));
    // 引擎里不按数据来的那些写法
    use Cause as C;
    let environment = [
        C::Fall, C::Stalagmite, C::Lava, C::InFire, C::OnFire, C::Cactus, C::BerryBush, C::Drown, C::InWall, C::Starve, C::Freeze, C::Anvil, C::Lightning, C::Void, C::Magic, C::Wall,
        C::HotFloor, C::Generic, C::OutsideBorder,
    ];
    for c in environment {
        assert!(BYPASSES_SHIELD.contains(&c.kind_id().trim_start_matches("minecraft:")), "前提：{c:?} 在标签里");
        cases.push((c, false));
    }
    cases.extend([C::Mob(zombie), C::PlayerAttack, C::Arrow(zombie), C::PlayerArrow, C::Explosion, C::Firework].map(|c| (c, true)));

    let (mut bare, _) = arena(GameMode::Survival, None);
    for (cause, blocked) in cases {
        let hit = Hit::new(cause, 5.0).from(FRONT);
        near(strike(&mut bare, hit), 5.0, &format!("前提：没有盾牌时 {} 打得伤", cause.kind_id()));
        let (mut g, mut w) = raised();
        near(strike(&mut g, hit), if blocked { 0.0 } else { 5.0 }, cause.kind_id());
        // floor(5) + 1
        assert_eq!(worn(&mut g, &mut w), if blocked { 6 } else { 0 }, "盾牌的耐久：{}", cause.kind_id());
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 挡不住的伤害（穿透的箭、没有来处的）
#[test]
fn 穿透的箭和没有来处的() {
    let arrow = Hit::new(Cause::PlayerArrow, 5.0).from(FRONT);
    for (why, hit, blocked) in [("普通的箭", arrow, true), ("穿透的箭", Hit { piercing: true, ..arrow }, false), ("没有来处", Hit { from: None, ..arrow }, false)] {
        let (mut g, mut w) = raised();
        near(strike(&mut g, hit), if blocked { 0.0 } else { 5.0 }, why);
        assert_eq!(worn(&mut g, &mut w), if blocked { 6 } else { 0 }, "盾牌的耐久：{why}");
    }
    let (mut g, mut w) = raised();
    assert!(g.player.hurt_in(&|_: IVec3| AIR, Cause::PlayerAttack, 5.0), "`hurt_in` 没有来处，打得伤");
    near(g.player.vitals.health, 15.0, "`hurt_in`");
    assert_eq!(worn(&mut g, &mut w), 0);
}

// vanilla-extra-shields / 举盾挡伤害 / 挡不住的伤害（没有来处的 `/damage`）；写了位置的挡得住
#[test]
fn 伤害命令() {
    for (line, health, wear) in [("damage @s 5 minecraft:mob_attack", 15.0, 0), ("damage @s 5 minecraft:mob_attack at 0.5 64 2.5", 20.0, 6)] {
        let (mut g, mut w) = raised();
        let o = g.execute(line, PermissionLevel::Gamemasters, &mut w);
        // 全挡住时原版的命令报「打不伤」，只有打伤的那条不该报错
        assert_eq!(o.error.is_some(), health == 20.0, "{line}：{:?}", o.error);
        near(g.player.vitals.health, health, line);
        assert_eq!(worn(&mut g, &mut w), wear, "{line}");
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 挡得住的伤害（真的爆炸）
#[test]
fn 正面的爆炸() {
    for held in [None, Some(shield())] {
        let (mut g, mut w) = arena(GameMode::Survival, held.clone());
        if held.is_some() {
            raise(&mut g, &mut w, 10);
        }
        g.lv.events.push(Event::Explode { pos: FRONT + DVec3::Y * 0.5, power: 2.0, seen: vec![1.0], loud: 4.0, by: 0, own: true });
        ticks(&mut g, &mut w, 3);
        let health = g.player.vitals.health;
        if held.is_some() {
            assert_eq!(health, 20.0);
            assert!(g.inv.items[0].clone().expect("盾牌还在").damage > 0, "盾牌挡的");
        } else {
            assert!(health > 0.0 && health < 20.0, "前提：没有盾牌时炸得伤，剩 {health}");
        }
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 没有实体弄炸的爆炸
#[test]
fn 没有实体弄炸的爆炸() {
    for (own, health) in [(true, true), (false, false)] {
        let (mut g, mut w) = raised();
        let pos = FRONT + DVec3::Y * 0.5;
        if own {
            g.lv.events.push(Event::Explode { pos, power: 2.0, seen: vec![1.0], loud: 4.0, by: 0, own });
        } else {
            // 模组弄炸的没有实体
            let boom = sim::hooks::Cmd::Explode { pos, power: 2.0, interaction: sim::hooks::ExplosionInteraction::None };
            sim::place::Edits::new(&game::access::Sight(&w), &mut g.lv).run(vec![boom]);
        }
        ticks(&mut g, &mut w, 3);
        assert_eq!(g.player.vitals.health == 20.0, health, "有实体弄炸 {own}，剩 {}", g.player.vitals.health);
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 换了东西当场不挡
// `handleSetCarriedItem`、`SWAP_ITEM_WITH_OFFHAND` 都当场 `stopUsingItem`
#[test]
fn 换了东西当场不挡() {
    let sword = || Some(stack("iron_sword", 1));
    let swap = Action::PlayerAction { action: PlayerAct::SwapItemWithOffhand, pos: IVec3::ZERO, direction: IVec3::ZERO };
    // 只剩 1 点耐久：挡了就坏，掉的耐久最容易算错地方
    let worn_out = Some(Stack { damage: 335, ..shield() });
    for act in [Action::SetCarriedItem { slot: 1 }, swap] {
        let (mut g, mut w) = arena(GameMode::Survival, worn_out.clone());
        (g.inv.items[1], g.inv.offhand) = (sword(), sword());
        raise(&mut g, &mut w, 10);
        g.act(act.clone(), &mut w);
        near(strike(&mut g, zombie_hit(5.0)), 5.0, &format!("{act:?}"));
        ticks(&mut g, &mut w, 2);
        assert_eq!(g.player.holding, 0, "{act:?}");
        let all = [g.inv.items[0].clone(), g.inv.items[1].clone(), g.inv.offhand];
        assert_eq!(all.iter().filter(|s| **s == worn_out).count(), 1, "盾牌没磨：{all:?}");
        assert_eq!(all.iter().filter(|s| **s == sword()).count(), 2, "剑没磨：{all:?}");
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 丢掉了当场不挡
#[test]
fn 丢掉了当场不挡() {
    let (mut g, mut w) = raised();
    g.act(Action::PlayerAction { action: PlayerAct::DropItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
    assert!(g.inv.items[0].is_none(), "前提：丢了");
    near(strike(&mut g, zombie_hit(5.0)), 5.0, "手里没有盾牌了");
}

// vanilla-extra-shields / 举盾挡伤害 / 死了就放下
#[test]
fn 死了就放下() {
    let (mut g, _w) = raised();
    hurt(&mut g, Hit::new(Cause::Void, 1000.0));
    assert!(!g.player.alive(), "前提：死了");
    assert_eq!((g.player.holding, g.player.guarding), (0, false));
}

// vanilla-extra-shields / 举盾挡伤害 / 身体跟着头
// `Player.getMaxHeadRotationRelativeToBody`：`isBlocking` 时 15 度，不然 50 度
#[test]
fn 举着时身体跟着头() {
    let (mut g, mut w) = arena(GameMode::Survival, Some(shield()));
    raise(&mut g, &mut w, 4);
    assert!(!g.player.guarding, "还没过延迟");
    tick(&mut g, &mut w);
    assert!(g.player.guarding, "过了延迟");

    // 别人眼里的他：副本自己看手里的东西算
    for (held, body) in [(Some(shield()), 25.0), (Some(stack("bow", 1)), 0.0)] {
        let mut p = Player::new(FEET, GameMode::Survival);
        let items = g.player.shown();
        p.place(&items, FEET, [0.0; 3], true);
        let mut step = |yaw: f32| {
            p.mark_guarding(held.clone(), None);
            p.follow_shown(&items, FEET, [yaw, yaw, 0.0], true);
            p.y_body_rot
        };
        (0..10).for_each(|_| assert_eq!(step(0.0), 0.0));
        near(step(40.0), body, "头转 40 度，身体在");
    }
}

// vanilla-extra-shields / 举盾挡伤害 / 换了东西当场不挡：换到的那一格也是盾牌
#[test]
fn 换到另一面盾牌也放下() {
    let (mut g, mut w) = arena(GameMode::Survival, Some(shield()));
    g.inv.items[1] = Some(shield());
    raise(&mut g, &mut w, 10);
    g.act(Action::SetCarriedItem { slot: 1 }, &mut w);
    near(strike(&mut g, zombie_hit(5.0)), 5.0, "要重新举");
}

// ---------------- 挡住以后怎样 ----------------

/// 正面 1.2 格外站一只走不动的僵尸（碰不着人，不会挤），等它打中一下。返回打中那一刻响的声音。
#[track_caller]
fn mauled(g: &mut Game, w: &mut Flat, weapon: Slot) -> Vec<String> {
    let id = g.mobs.spawn(kind("zombie"), FEET + DVec3::Z * 1.2, false, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    m.set_item_slot(EquipmentSlot::MainHand, weapon);
    m.on_ground = true;
    assert_eq!(g.player.vitals.cooldown, 0, "前提：不在无敌时间里");
    for _ in 0..400 {
        let heard = tick(g, w);
        if g.player.vitals.cooldown > 0 {
            return heard;
        }
        assert_eq!(g.player.pos, FEET, "前提：打中以前没动过");
    }
    panic!("前提：400 刻里僵尸该打中一下");
}

// vanilla-extra-shields / 挡住以后怎样 / 不磨盔甲也不退
#[test]
fn 不磨盔甲也不退() {
    for held in [None, Some(shield())] {
        let (mut g, mut w) = arena(GameMode::Survival, held.clone());
        g.inv.armor = ["boots", "leggings", "chestplate", "helmet"].map(|p| Some(stack(&format!("iron_{p}"), 1)));
        ticks(&mut g, &mut w, 5);
        if held.is_some() {
            raise(&mut g, &mut w, 10);
        }
        let (armor, knocks) = (g.inv.armor.clone(), g.player.knocks);
        let heard = mauled(&mut g, &mut w, None);
        let speed = g.player.delta;
        ticks(&mut g, &mut w, 3);
        if held.is_some() {
            assert_eq!(g.player.vitals.health, 20.0);
            assert_eq!(g.inv.armor, armor, "盔甲没磨");
            assert_eq!((speed.x, speed.z, g.player.pos, g.player.knocks), (0.0, 0.0, FEET, knocks), "没被击退");
            assert_eq!((times(&heard, BLOCK), times(&heard, HURT)), (1, 1), "{heard:?}");
        } else {
            assert!(g.player.vitals.health < 20.0, "前提：没有盾牌时掉血");
            assert!(g.inv.armor.iter().flatten().all(|s| s.damage > 0), "前提：没有盾牌时磨盔甲");
            assert!(g.player.pos.z < FEET.z && g.player.knocks != knocks, "前提：没有盾牌时往后退，在 {}", g.player.pos);
            assert_eq!((times(&heard, BLOCK), times(&heard, HURT)), (0, 1), "{heard:?}");
        }
    }
}

// vanilla-extra-shields / 挡住以后怎样 / 无敌时间里再打
#[test]
fn 无敌时间里再打() {
    // 全挡住：没打伤，无敌时间 20 刻，上一下算 0 点
    let block = |g: &mut Game| {
        assert_eq!(hurt(g, zombie_hit(5.0)), Hurt { hit: false, blocked: 5.0 });
        assert_eq!((g.player.vitals.health, g.player.vitals.cooldown), (20.0, 20));
    };

    let (mut g, mut w) = raised();
    block(&mut g);
    let heard = tick(&mut g, &mut w);
    assert_eq!((times(&heard, BLOCK), times(&heard, HURT)), (1, 1), "第一下有声音：{heard:?}");
    ticks(&mut g, &mut w, 4);
    assert!(g.player.vitals.cooldown > 10 && g.player.holding == 1, "前提：过了 5 刻，还在无敌时间里，还举着");
    assert_eq!(g.inv.items[0].clone().unwrap().damage, 6, "前提：第一下磨了 6 点");
    assert_eq!(hurt(&mut g, zombie_hit(5.0)), Hurt { hit: false, blocked: 5.0 });
    let heard = tick(&mut g, &mut w);
    assert_eq!((times(&heard, BLOCK), times(&heard, HURT)), (0, 0), "第二下没有声音：{heard:?}");
    assert_eq!(g.inv.items[0].clone().unwrap().damage, 12, "照样磨盾牌");
    assert_eq!(g.player.vitals.health, 20.0);

    let (mut g, mut w) = raised();
    block(&mut g);
    g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
    tick(&mut g, &mut w);
    assert!(g.player.vitals.cooldown > 10 && g.player.holding == 0, "前提：还在无敌时间里，放下了");
    assert!(hurt(&mut g, zombie_hit(5.0)).hit);
    near(g.player.vitals.health, 15.0, "放下以后掉全部的血");
}

// vanilla-extra-shields / 举盾挡伤害 / 狼不帮忙（`OwnerHurtByTargetGoal` 看 `getLastDamageSource`，全挡住的不算）
#[test]
fn 挡住了狼不帮忙() {
    for held in [None, Some(shield())] {
        let (mut g, mut w) = arena(GameMode::Survival, held.clone());
        let id = g.mobs.spawn(sim::mob::Kind::Wolf, FEET + DVec3::new(3.0, 0.0, -3.0), false, false);
        g.mobs.get_mut(id).unwrap().set(sim::mob::flag::TAME | sim::mob::flag::KEEP, true);
        assert!(g.mobs.owned_by(g.mobs.get(id).unwrap(), PLAYER), "前提：是甲的狼");
        if held.is_some() {
            raise(&mut g, &mut w, 10);
        }
        mauled(&mut g, &mut w, None);
        let zombie = g.mobs.list.iter().find(|m| m.kind == kind("zombie")).expect("僵尸还在").id;
        ticks(&mut g, &mut w, 5);
        let target = g.mobs.get(id).expect("狼还在").target;
        assert_eq!(target == zombie, held.is_none(), "盾牌 {}，狼盯着 {target}，僵尸是 {zombie}", held.is_some());
    }
}

// ---------------- 弹回去的箭 ----------------

/// 从正前方 8 格外、胸口高低射来一支不带偏差的箭，走到碰着人的那一刻。`by_player` 是另一个玩家射的，否则是骷髅。
/// 返回 (碰着之前的速度, 弹回去的速度；箭没了是 None)。
#[track_caller]
fn volley(g: &mut Game, w: &mut Flat, by_player: bool, tweak: impl Fn(&mut Arrow)) -> (DVec3, Option<DVec3>) {
    let item = reg().item("arrow").expect("应有箭");
    let id = if by_player {
        let mut s = Someone::new(Me::new("乙", 2), GameMode::Survival);
        s.player = Player::new(FEET + DVec3::Z * 8.0, GameMode::Survival);
        face(&mut s.player, 180.0);
        (s.player.on_ground, s.spawned) = (true, true);
        let archer = s.player.clone();
        let yi = g.join(s);
        g.mobs.shoot_arrow_by_player(yi, &archer, item, 1.6, 0.0, false, Pickup::Disallowed)
    } else {
        let skeleton = g.mobs.spawn(kind("skeleton"), FEET + DVec3::Z * 10.0, false, false);
        let by = g.mobs.get(skeleton).unwrap().clone();
        // 只留箭，免得它自己再射
        g.mobs.list.clear();
        g.mobs.shoot_arrow(&by, item, FEET + DVec3::new(0.0, 1.3, 8.0), DVec3::NEG_Z, 1.6, 0.0, 1.6)
    };
    tweak(g.mobs.shots.iter_mut().find(|s| s.id == id).expect("前提：箭射出来了").arrow.as_mut().expect("是箭"));
    for n in 0..20 {
        let before = g.mobs.shots.iter().find(|s| s.id == id).expect("前提：箭在飞").vel;
        assert!(before.z < -1.0, "前提：朝着人飞，{before}");
        tick(g, w);
        let after = g.mobs.shots.iter().find(|s| s.id == id).map(|s| s.vel);
        if after.is_none_or(|v| v.z > -1.0) {
            assert!(n >= 2, "前提：飞了几刻才碰着");
            return (before, after);
        }
    }
    panic!("前提：20 刻里箭该碰着人");
}

// vanilla-extra-shields / 弹回去的箭 / 骷髅的箭（玩家的箭是另一条路，一样）
#[test]
fn 箭弹回去() {
    for by_player in [false, true] {
        let (mut g, mut w) = arena(GameMode::Survival, None);
        let (_, after) = volley(&mut g, &mut w, by_player, |_| ());
        assert!(after.is_none() && g.player.vitals.health < 20.0, "前提：没有盾牌时扎进去、掉血，玩家射的 {by_player}");

        let (mut g, mut w) = raised();
        let (before, after) = volley(&mut g, &mut w, by_player, |_| ());
        // `AbstractArrow.tick`：碰着时乘 −0.5 × 0.2，同一刻接着走空气阻力 0.99 和重力 0.05
        let want = before * -0.1 * 0.99 - DVec3::Y * 0.05;
        let after = after.expect("箭还在");
        assert!((after - want).length() < 1e-4, "玩家射的 {by_player}：{before} 弹成 {after}，应是 {want}");
        ticks(&mut g, &mut w, 10);
        assert_eq!(g.mobs.shots.iter().filter(|s| s.arrow.is_some()).count(), 1, "箭还在");
        assert_eq!((g.player.vitals.health, g.player.holding), (20.0, 1), "没掉血，还举着");
        assert!(g.inv.items[0].clone().unwrap().damage > 0, "盾牌挡的");
    }
}

// vanilla-extra-shields / 挡住以后怎样 / 着火的箭；弹回去的箭 / 毒箭
#[test]
fn 着火的箭和毒箭() {
    let poison = |a: &mut Arrow| a.effect = Some(MobEffectInstance::new(Effect::Poison, 200, 0));
    let burning = |a: &mut Arrow| a.fire = 100;
    for by_player in [false, true] {
        for held in [None, Some(shield())] {
            let why = format!("盾牌 {}，玩家射的 {by_player}", held.is_some());
            let new = || {
                let (mut g, mut w) = arena(GameMode::Survival, held.clone());
                if held.is_some() {
                    raise(&mut g, &mut w, 10);
                }
                (g, w)
            };
            let (mut g, mut w) = new();
            let (_, after) = volley(&mut g, &mut w, by_player, burning);
            assert_eq!(after.is_some(), held.is_some(), "弹回去没有：{why}");
            assert_eq!(g.player.vitals.fire > 0, held.is_none(), "着火没有：{why}");

            let (mut g, mut w) = new();
            let (_, after) = volley(&mut g, &mut w, by_player, poison);
            assert_eq!(after.is_some(), held.is_some(), "弹回去没有：{why}");
            assert_eq!(g.player.vitals.has(Effect::Poison), held.is_none(), "中毒没有：{why}");
        }
    }
}

// ---------------- 盾牌的耐久 ----------------

// vanilla-extra-shields / 盾牌的耐久 / 磨多少；正文：创造模式不磨
// `ItemDamageFunction(3, 1, 1)`：不到 3 点是 0，否则 floor(1 + 伤害)
#[test]
fn 磨多少() {
    for off in [false, true] {
        for (damage, wear) in [(2.9, 0), (3.0, 4), (10.0, 11)] {
            for mode in [GameMode::Survival, GameMode::Creative] {
                let (mut g, mut w) = arena(mode, None);
                *(if off { &mut g.inv.offhand } else { &mut g.inv.items[0] }) = Some(shield());
                raise(&mut g, &mut w, 10);
                assert_eq!(g.player.holding, 1 + off as u8, "前提：举着这只手的");
                let got = hurt(&mut g, zombie_hit(damage));
                if mode == GameMode::Survival {
                    assert_eq!(got, Hurt { hit: false, blocked: damage }, "前提：挡住了 {damage} 点");
                }
                tick(&mut g, &mut w);
                let s = if off { g.inv.offhand } else { g.inv.items[0].clone() };
                let want = if mode == GameMode::Survival { wear } else { 0 };
                assert_eq!(s.expect("盾牌还在").damage, want, "{damage} 点，副手 {off}，{mode:?}");
                assert_eq!(g.player.vitals.health, 20.0);
            }
        }
    }
}

// vanilla-extra-shields / 盾牌的耐久（正文：创造模式不磨）：创造模式打得着的只有绕过无敌的伤害，原版的盾牌挡不住它；组件里没写 `bypassed_by` 的挡得住
#[test]
fn 创造模式挡住了也不磨() {
    for (mode, wear) in [(GameMode::Survival, 6), (GameMode::Creative, 0)] {
        let (mut g, mut w) = arena(mode, None);
        let o = g.execute("item replace entity @s hotbar.0 with shield[blocks_attacks={item_damage:{threshold:3.0f,base:1.0f,factor:1.0f}}]", PermissionLevel::Gamemasters, &mut w);
        assert!(o.error.is_none(), "{:?}", o.error);
        raise(&mut g, &mut w, 10);
        g.execute("damage @s 5 minecraft:generic_kill at 0.5 64 2.5", PermissionLevel::Gamemasters, &mut w);
        near(g.player.vitals.health, 20.0, "挡住了");
        assert_eq!(worn(&mut g, &mut w), wear, "{mode:?}");
        // 背后来的打得着：上面不是因为创造模式打不着
        g.execute("damage @s 5 minecraft:generic_kill at 0.5 64 -2.5", PermissionLevel::Gamemasters, &mut w);
        near(g.player.vitals.health, 15.0, "前提：这种伤害打得着");
    }
}

// vanilla-extra-shields / 盾牌的耐久（正文：附魔的耐久照算）
// 数据包里的耐久附魔写成一定不掉，不用靠概率
#[test]
fn 附魔的耐久照算() {
    let mut c = crate::enchantments::game(None);
    c.write(
        "data/minecraft/enchantment/unbreaking.json",
        r##"{"description":"x","supported_items":["minecraft:shield"],"weight":5,"max_level":3,"anvil_cost":2,"slots":["any"],
            "min_cost":{"base":5,"per_level_above_first":8},"max_cost":{"base":55,"per_level_above_first":8},
            "effects":{"minecraft:item_damage":[{"effect":{"type":"minecraft:remove_binomial","chance":1.0}}]}}"##,
    );
    c.reopen();
    assert_eq!(c.commands.enchantments().len(), 1, "前提：登记了这一种");
    let mut unbreaking = shield();
    components::apply(&mut unbreaking, &[(ENCHANTMENTS.to_string(), Some(snbt::parse(r#"{"minecraft:unbreaking":3}"#).expect("写法是对的")))].into());

    let (mut g, mut w) = arena(GameMode::Survival, None);
    g.lv.set_hooks(c.host.game.hooks.clone());
    g.mobs.set_hooks(c.host.game.hooks.clone());
    g.cmd.engine = std::mem::take(&mut c.commands);
    for (s, wear) in [(shield(), 11), (unbreaking, 0)] {
        g.inv.items[0] = Some(s);
        g.player.vitals.cooldown = 0;
        raise(&mut g, &mut w, 10);
        assert_eq!(hurt(&mut g, zombie_hit(10.0)).blocked, 10.0, "前提：挡住了");
        assert_eq!(worn(&mut g, &mut w), wear);
        g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
        tick(&mut g, &mut w);
        assert_eq!(g.player.holding, 0, "前提：放下了，换下一面");
    }
}

// vanilla-extra-shields / 盾牌的耐久 / 磨坏了
#[test]
fn 磨坏了() {
    let (mut g, mut w) = arena(GameMode::Survival, Some(Stack { damage: 335, ..shield() }));
    raise(&mut g, &mut w, 10);
    assert_eq!(hurt(&mut g, zombie_hit(5.0)), Hurt { hit: false, blocked: 5.0 });
    assert_eq!((g.player.vitals.health, g.player.holding), (20.0, 0), "这一下没掉血，当场不举了");
    // 同一刻再来一下：上一下算 0 点，掉全部的血
    assert!(hurt(&mut g, zombie_hit(5.0)).hit);
    near(g.player.vitals.health, 15.0, "下一下照常掉血");
    let heard = tick(&mut g, &mut w);
    // 坏了的那一下手里已经是空的，没有格挡的声音
    assert_eq!((times(&heard, BREAK), times(&heard, BLOCK)), (1, 0), "{heard:?}");
    assert_eq!(g.inv.items[0], None, "盾牌没了");
    near(strike(&mut g, zombie_hit(5.0)), 5.0, "再往后也挡不住");
}

// ---------------- 斧头停用盾牌 ----------------

// vanilla-extra-shields / 挡住以后怎样 / 着火的僵尸
// `Zombie.doHurtTarget`：打伤了才点着；困难难度每下 67% 以上
#[test]
fn 着火的僵尸点不着() {
    for held in [None, Some(shield())] {
        let (mut g, mut w) = arena(GameMode::Survival, held.clone());
        g.lv.difficulty = Difficulty::Hard;
        if held.is_some() {
            raise(&mut g, &mut w, 10);
        }
        let id = g.mobs.spawn(kind("zombie"), FEET + DVec3::Z * 1.2, false, false);
        g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::MovementSpeed, Some(0.0));
        let (mut lit, mut blocks) = (false, 0);
        for _ in 0..400 {
            // 不让退，也打不死、磨不坏
            (g.player.pos, g.player.delta, g.player.vitals.health) = (FEET, DVec3::ZERO, 20.0);
            g.inv.items[0].iter_mut().for_each(|s| s.damage = 0);
            let m = g.mobs.get_mut(id).unwrap();
            (m.fire, m.health) = (100, 20.0);
            blocks += times(&tick(&mut g, &mut w), BLOCK);
            lit |= g.player.vitals.fire > 0;
        }
        assert_eq!(lit, held.is_none(), "挡住了 {blocks} 下");
        assert!(held.is_none() || blocks >= 5, "前提：挡住了好几下，{blocks}");
    }
}

// vanilla-extra-shields / 挡住以后怎样 / 蜜蜂
// `Bee.doHurtTarget`：刺伤了才丢刺、消气、放声音
#[test]
fn 蜜蜂的刺还在() {
    const STING: &str = "entity.bee.sting";
    let (mut g, mut w) = raised();
    let id = g.mobs.spawn(sim::mob::Kind::Bee, FRONT + DVec3::Y, false, false);
    let m = g.mobs.get_mut(id).unwrap();
    (m.target, m.grudge) = (PLAYER, 600);
    let mut heard = Vec::new();
    for _ in 0..200 {
        heard = tick(&mut g, &mut w);
        if times(&heard, BLOCK) > 0 {
            break;
        }
    }
    let m = g.mobs.get(id).unwrap();
    assert_eq!((times(&heard, BLOCK), times(&heard, STING)), (1, 0), "{heard:?}");
    assert_eq!((m.has(sim::mob::flag::STUNG), m.target, g.player.vitals.health), (false, PLAYER, 20.0), "刺还在，还盯着");

    g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
    let mut heard = Vec::new();
    let n = (1..=200)
        .find(|_| {
            heard.extend(tick(&mut g, &mut w));
            g.mobs.get(id).unwrap().has(sim::mob::flag::STUNG)
        })
        .expect("放下以后应刺伤");
    assert_eq!((g.mobs.get(id).unwrap().target, g.player.vitals.health < 20.0), (0, true), "不再追，刺伤了");
    // 声音晚一刻；刺没了的蜜蜂随时会死，不再看它
    for _ in 0..60 {
        heard.extend(tick(&mut g, &mut w));
    }
    assert_eq!(times(&heard, STING), 1, "只刺一次");
    assert!(n >= 10, "隔够 20 刻、过了无敌时间才刺伤，第 {n} 刻");
}

/// 甲（0 号位）拿 `weapon` 蓄满了力，乙在正前方 2 格、脸朝 `yaw`，`shielded` 时举着盾牌。返回乙的编号。
#[track_caller]
fn duel(weapon: &str, yaw: f32, shielded: bool) -> (Game, Flat, u32) {
    let (mut g, mut w) = arena(GameMode::Survival, Some(stack(weapon, 1)));
    let mut s = Someone::new(Me::new("乙", 2), GameMode::Survival);
    s.player = Player::new(FRONT, GameMode::Survival);
    face(&mut s.player, yaw);
    (s.player.on_ground, s.spawned) = (true, true);
    s.inv.items[0] = shielded.then(shield);
    let yi = g.join(s);
    if shielded {
        g.as_player(yi, |g| g.act(Action::UseItem, &mut w)).expect("乙在场");
    }
    ticks(&mut g, &mut w, 30);
    assert_eq!(g.id, PLAYER, "前提：甲在 0 号位");
    let p = g.body_of(yi).unwrap();
    assert_eq!((p.holding, p.y_rot, p.vitals.health), (shielded as u8, yaw, 20.0), "前提：乙举没举、朝哪、满血");
    assert!(!shielded || p.held_for >= 5, "前提：举够了");
    (g, w, yi)
}

fn attack(g: &mut Game, w: &mut Flat, id: u32) {
    g.act(Action::Attack { entity: Pointed::Player(id) }, w);
}

/// 乙主手的盾牌掉了多少耐久。
fn shield_wear(g: &mut Game, yi: u32) -> u16 {
    g.as_player(yi, |g| g.inv.items[0].clone()).flatten().expect("盾牌还在").damage
}

// vanilla-extra-shields / 斧头停用盾牌 / 斧头
#[test]
fn 斧头和剑() {
    // 铁斧 9 点，铁剑 6 点；面朝甲是 180 度
    for (weapon, damage, axe) in [("iron_axe", 9.0, true), ("iron_sword", 6.0, false)] {
        let (mut g, mut w, yi) = duel(weapon, 180.0, false);
        attack(&mut g, &mut w, yi);
        near(20.0 - g.body_of(yi).unwrap().vitals.health, damage, &format!("前提：没有盾牌时 {weapon} 打得伤"));

        let (mut g, mut w, yi) = duel(weapon, 180.0, true);
        attack(&mut g, &mut w, yi);
        let p = g.body_of(yi).unwrap();
        assert_eq!((p.vitals.health, p.holding), (20.0, !axe as u8), "{weapon}：没掉血，当场放下没有");
        assert_eq!(p.cooldowns.is_on_cooldown(&shield()), axe, "{weapon}：冷却");
        let heard = tick(&mut g, &mut w);
        assert_eq!((times(&heard, BREAK), times(&heard, BLOCK)), (axe as usize, 1), "{weapon}：{heard:?}");
        assert_eq!(shield_wear(&mut g, yi), damage as u16 + 1, "{weapon}：磨 floor(伤害) + 1");

        // 5 秒 × 20 = 100 刻，上面已经走了 1 刻；冷却完也要重新按才举
        for n in 1..=120 {
            let p = g.body_of(yi).unwrap();
            assert_eq!(p.cooldowns.is_on_cooldown(&shield()), axe && n < 100, "{weapon}：第 {n} 刻的冷却");
            assert_eq!(p.holding, !axe as u8, "{weapon}：第 {n} 刻举没举");
            // 冷却里再按也举不起来
            if axe && n == 50 {
                g.as_player(yi, |g| g.act(Action::UseItem, &mut w)).expect("乙在场");
            }
            tick(&mut g, &mut w);
        }
        g.as_player(yi, |g| g.act(Action::UseItem, &mut w)).expect("乙在场");
        tick(&mut g, &mut w);
        assert_eq!(g.body_of(yi).unwrap().holding, 1, "{weapon}：冷却完再按就举起来");
    }
}

// vanilla-extra-shields / 斧头停用盾牌 / 从背后打
#[test]
fn 斧头从背后打() {
    let (mut g, mut w, yi) = duel("iron_axe", 0.0, true);
    attack(&mut g, &mut w, yi);
    near(g.body_of(yi).unwrap().vitals.health, 11.0, "照常掉 9 点");
    tick(&mut g, &mut w);
    let p = g.body_of(yi).unwrap();
    assert!(!p.cooldowns.is_on_cooldown(&shield()), "盾牌不冷却");
    assert_eq!(p.holding, 1, "还举着");
    assert_eq!(shield_wear(&mut g, yi), 0);
}

// vanilla-extra-shields / 斧头停用盾牌（正文：生物拿斧头一样）
#[test]
fn 僵尸拿斧头() {
    for (weapon, axe) in [("iron_axe", true), ("iron_sword", false)] {
        let (mut g, mut w) = arena(GameMode::Survival, None);
        mauled(&mut g, &mut w, Some(stack(weapon, 1)));
        assert!(g.player.vitals.health < 20.0, "前提：没有盾牌时打得伤");

        let (mut g, mut w) = raised();
        let heard = mauled(&mut g, &mut w, Some(stack(weapon, 1)));
        assert_eq!(g.player.vitals.health, 20.0, "{weapon}");
        assert_eq!((times(&heard, BREAK), times(&heard, BLOCK)), (axe as usize, 1), "{weapon}：{heard:?}");
        // 同一刻里人先走还是僵尸先打，差 1 刻
        let left = g.player.cooldowns.percent(&shield(), 0.0) * 100.0;
        assert!(if axe { (98.9..=100.0).contains(&left) } else { left == 0.0 }, "{weapon}：还剩 {left} 刻");
        tick(&mut g, &mut w);
        assert_eq!(g.player.holding, !axe as u8, "{weapon}：放下没有");
    }
}

// vanilla-extra-shields / 斧头停用盾牌（正文：`weapon.disable_blocking_for_seconds`，斧头是 5）
#[test]
fn 哪些武器能停用() {
    for m in ["wooden", "stone", "iron", "golden", "diamond"] {
        for (tool, seconds) in [("axe", 5.0), ("sword", 0.0), ("pickaxe", 0.0), ("shovel", 0.0), ("hoe", 0.0)] {
            assert_eq!(disable_seconds(Some(stack(&format!("{m}_{tool}"), 1))), seconds, "{m}_{tool}");
        }
    }
    assert_eq!(disable_seconds(None), 0.0, "空手");
}

// vanilla-extra-shields / 斧头停用盾牌（正文：停用几秒照组件的数）
// `disableBlockingForTicks`：round(秒 × 20)
#[test]
fn 停用几秒照组件() {
    for (seconds, ticks) in [(0.0, 0), (1.6, 32), (5.0, 100)] {
        let (mut g, _w) = raised();
        assert_eq!(hurt(&mut g, zombie_hit(5.0).disabling(seconds)), Hurt { hit: false, blocked: 5.0 });
        assert_eq!(g.player.holding, (ticks == 0) as u8, "{seconds} 秒：当场放下没有");
        let mut n = 0;
        while g.player.cooldowns.is_on_cooldown(&shield()) && n < 200 {
            g.player.cooldowns.tick();
            n += 1;
        }
        assert_eq!(n, ticks, "{seconds} 秒");
    }
}
