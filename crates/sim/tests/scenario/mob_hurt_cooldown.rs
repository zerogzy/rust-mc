//! 场景测试：mob-hurt-cooldown（openspec 变更 vanilla-extra-tipped-arrows，specs/mob-hurt-cooldown/spec.md）。
//! 数照原版 26.3 `LivingEntity.hurtServer`：`damageCooldownTime > 10` 时和 `lastHurt`（没算护甲的）比，更重的只受差额。
//!
//! 写法：
//! - 两条路都走（[`Way`]）：打的、射的走 `Mobs::hurt_from`；火、药水、岩浆这些环境伤害走 `Herd::wound`（它就是引擎
//!   自己用的那一个），由 [`WOUNDER`] 在生物走一刻时替测试交上去，所以这条路每下要走 1 刻；
//! - 另有两个测试用真的岩浆和真的效果走环境那条路；
//! - 玩家在 (0.5, 64, 0.5)，平地 y < 64 是石头；牛满血 10 点、没有护甲。

use glam::{DVec3, IVec3};
use modtest::testai::{self, STALKER};
use modtest::{Game, RulesDir, TEST_A};
use sim::damage_type::{self, By, DamageType, Scaling, Typed};
use sim::effect::MobEffectInstance;
use sim::hooks::{Cmd, ModDef, Registrar};
use sim::level::Event as Ev;
use sim::mob::animal::{AnimalExt, Herd};
use sim::mob::types::Attribute;
use sim::mob::{Kind, Mob, PLAYER};
use sim::vitals::{Cause, Effect};
use std::cell::RefCell;

// ---------------- 测试模组 ----------------

thread_local! {
    /// 等着交给生物的环境伤害：编号、原因、多少。
    static WOUNDS: RefCell<Vec<(u32, Cause, f32)>> = const { RefCell::new(Vec::new()) };
}

/// 把 [`WOUNDS`] 里属于这一只的交给引擎。
struct Wounder;

impl AnimalExt for Wounder {
    fn tick(&mut self, h: &mut Herd, m: &mut Mob) {
        let mine: Vec<_> = WOUNDS.with(|w| w.borrow_mut().extract_if(.., |x| x.0 == m.id).collect());
        for (_, cause, damage) in mine {
            h.wound(m, cause, damage);
        }
    }
}

static WOUNDER: ModDef = ModDef { id: "rmc_test_wounder", deps: &[], init: init_wounder };

fn init_wounder(r: &mut Registrar) {
    r.animal_ext(|| Box::new(Wounder));
}

// ---------------- 辅助 ----------------

fn game() -> (Game, RulesDir) {
    modtest::install_test_mods_with(&[&testai::MOD]);
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_A, &testai::MOD, &WOUNDER], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    WOUNDS.with(|w| w.borrow_mut().clear());
    (g, rules)
}

/// 伤害从哪条路来。
#[derive(Clone, Copy, Debug)]
enum Way {
    /// `Mobs::hurt_from`：原因、谁打的。
    Hit(Cause, u32),
    /// 环境伤害，走 1 刻。
    Wound(Cause),
}

const MELEE: Way = Way::Hit(Cause::PlayerAttack, PLAYER);
const MAGIC: Way = Way::Wound(Cause::Magic);

/// 玩家打的、玩家射的、发射器射的；药水的、烧的、仙人掌扎的。
fn ways() -> [Way; 6] {
    [MELEE, Way::Hit(Cause::PlayerArrow, PLAYER), Way::Hit(damage_type::arrow(), 0), MAGIC, Way::Wound(Cause::OnFire), Way::Wound(Cause::Cactus)]
}

impl Way {
    /// 交上去要走几刻。
    fn ticks(self) -> u32 {
        matches!(self, Way::Wound(_)) as u32
    }

    /// 给编号 `id` 的一下。`hurt` 是 `hurt_from` 该返回的：受没受伤；环境那条路没有返回值，不看。
    #[track_caller]
    fn deal(self, g: &mut Game, id: u32, damage: f32, hurt: bool) {
        match self {
            Way::Hit(cause, by) => {
                let i = g.mobs.find(id).expect("生物还在");
                let from = g.player.pos;
                assert_eq!(g.mobs.hurt_from(&g.world, i, damage, cause, by, Some(from), 0.4), hurt, "{self:?} 的 {damage} 点受没受伤");
            }
            Way::Wound(cause) => {
                WOUNDS.with(|w| w.borrow_mut().push((id, cause, damage)));
                g.mob_ticks(1);
                assert!(WOUNDS.with(|w| w.borrow().is_empty()), "前提：环境伤害交上去了");
            }
        }
    }
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 只留一头新的牛，以前的声音、掉落物不算。
fn cow(g: &mut Game) -> u32 {
    g.mobs.list.clear();
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    g.mobs.out.events.clear();
    g.mobs.slain.clear();
    let m = mob(g, id);
    assert_eq!((m.health, m.hurt, m.invul), (10.0, 0, 0), "前提：满血，没挨过打");
    id
}

/// 牛掉了多少血。
fn lost(g: &Game, id: u32) -> f32 {
    10.0 - mob(g, id).health
}

/// 还红几刻、无敌时间还剩几刻。
fn timers(g: &Game, id: u32) -> (u32, u32) {
    let m = mob(g, id);
    (m.hurt as u32, m.invul as u32)
}

fn cries(g: &Game, sound: &str) -> usize {
    g.mobs.out.events.iter().filter(|e| matches!(e, Ev::Cry { name, .. } if *name == sound)).count()
}

const HURT: &str = "entity.cow.hurt";
const DEATH: &str = "entity.cow.death";

fn drops(g: &Game) -> Vec<&'static str> {
    g.mobs.out.events.iter().filter_map(|e| if let Ev::Throw { stack, .. } | Ev::Pop { stack, .. } = e { Some(stack.name()) } else { None }).collect()
}

/// 全部的先后搭配。
fn pairs() -> Vec<(Way, Way)> {
    ways().into_iter().flat_map(|a| ways().map(|b| (a, b))).collect()
}

// ---------------- 三个场景 ----------------

// mob-hurt-cooldown / 无敌时间里更重的一下 / 更重的一下
#[test]
fn heavier_hit_takes_the_difference() {
    let (mut g, _rules) = game();
    for (first, second) in pairs() {
        let id = cow(&mut g);
        first.deal(&mut g, id, 2.0, true);
        assert_eq!((lost(&g, id), timers(&g, id)), (2.0, (10, 20)), "前提：{first:?} 整份受了");
        assert_eq!(cries(&g, HURT), 1, "前提：{first:?} 叫了一声");
        let vel = mob(&g, id).vel;

        second.deal(&mut g, id, 5.0, true);
        let why = format!("{first:?} 以后 {second:?}");
        assert_eq!(lost(&g, id), 5.0, "一共掉 5 点：{why}");
        assert_eq!(timers(&g, id), (10 - second.ticks(), 20 - second.ticks()), "不重新变红，无敌时间不从头算：{why}");
        assert_eq!(cries(&g, HURT), 1, "第二下不叫：{why}");
        if second.ticks() == 0 {
            assert_eq!(mob(&g, id).vel, vel, "第二下不击退：{why}");
        }
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下 / 更重的一下（第二下没有击退：同样的一下平常是推得动的）
#[test]
fn only_the_full_hit_knocks_back() {
    let (mut g, _rules) = game();
    for second in ways().into_iter().filter(|w| w.ticks() == 0) {
        // 先挨一下不推的，后一下要推也看得出来
        let id = cow(&mut g);
        MAGIC.deal(&mut g, id, 2.0, true);
        g.mobs.get_mut(id).unwrap().vel = DVec3::ZERO;
        second.deal(&mut g, id, 5.0, true);
        assert_eq!((lost(&g, id), mob(&g, id).vel), (5.0, DVec3::ZERO), "{second:?}");

        let id = cow(&mut g);
        g.mobs.get_mut(id).unwrap().vel = DVec3::ZERO;
        second.deal(&mut g, id, 5.0, true);
        assert!(mob(&g, id).vel.x > 0.3, "对照：平常往东推，{second:?} 推成 {}", mob(&g, id).vel);
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下 / 一样重或者更轻
#[test]
fn equal_or_lighter_hits_do_nothing() {
    let (mut g, _rules) = game();
    for (first, second) in pairs() {
        for damage in [5.0, 2.0] {
            let id = cow(&mut g);
            first.deal(&mut g, id, 5.0, true);
            let vel = mob(&g, id).vel;
            second.deal(&mut g, id, damage, false);
            let why = format!("{first:?} 以后 {second:?} {damage} 点");
            assert_eq!(lost(&g, id), 5.0, "{why}");
            assert_eq!(timers(&g, id), (10 - second.ticks(), 20 - second.ticks()), "{why}");
            assert_eq!(cries(&g, HURT), 1, "{why}");
            if second.ticks() == 0 {
                assert_eq!(mob(&g, id).vel, vel, "{why}");
            }
        }
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下 / 差额打死
#[test]
fn the_difference_can_kill() {
    let (mut g, _rules) = game();
    for (first, second) in pairs() {
        let why = format!("{first:?} 以后 {second:?}");
        let id = cow(&mut g);
        first.deal(&mut g, id, 2.0, true);
        // 还剩 3 点，差额是 4 点
        g.mobs.get_mut(id).unwrap().health = 3.0;
        second.deal(&mut g, id, 6.0, true);
        assert!(!mob(&g, id).alive(), "死了：{why}");
        assert!(drops(&g).contains(&"beef"), "照常掉东西：{why}，掉了 {:?}", drops(&g));
        assert_eq!((cries(&g, DEATH), cries(&g, HURT)), (0, 1), "没有死亡的声音：{why}");

        // 差额不够就不死：第二下本身比剩的血重
        let id = cow(&mut g);
        first.deal(&mut g, id, 2.0, true);
        g.mobs.get_mut(id).unwrap().health = 5.0;
        second.deal(&mut g, id, 6.0, true);
        assert_eq!((mob(&g, id).alive(), mob(&g, id).health), (true, 1.0), "{why}");
        assert_eq!(drops(&g), [""; 0], "{why}");
    }
    // 对照：整份打死的叫一声
    for way in ways() {
        let id = cow(&mut g);
        way.deal(&mut g, id, 20.0, true);
        assert_eq!((mob(&g, id).alive(), cries(&g, DEATH)), (false, 1), "{way:?}");
    }
}

// ---------------- 需求正文 ----------------

// mob-hurt-cooldown / 无敌时间里更重的一下（需求正文：记下这一下的伤害）
#[test]
fn a_third_hit_is_compared_with_the_second() {
    let (mut g, _rules) = game();
    for (first, second) in pairs() {
        let why = format!("{first:?} 以后 {second:?}");
        let id = cow(&mut g);
        first.deal(&mut g, id, 2.0, true);
        second.deal(&mut g, id, 5.0, true);
        // 比第一下重，比第二下轻
        first.deal(&mut g, id, 4.0, false);
        assert_eq!(lost(&g, id), 5.0, "{why}");
        // 没打着的那一下不记
        second.deal(&mut g, id, 5.0, false);
        assert_eq!(lost(&g, id), 5.0, "{why}");
        first.deal(&mut g, id, 7.0, true);
        assert_eq!(lost(&g, id), 7.0, "{why}");
    }
}

/// `CombatRules.getDamageAfterAbsorb`，韧性 0。
fn absorbed(damage: f32, armor: f32) -> f32 {
    damage * (1.0 - (armor - damage / 2.0).clamp(armor * 0.2, 20.0) / 25.0)
}

// mob-hurt-cooldown / 无敌时间里更重的一下（需求正文：比的是没算护甲的，差额再算护甲）
#[test]
fn the_difference_goes_through_armour() {
    let (mut g, _rules) = game();
    let piercing = |w: Way| matches!(w, Way::Wound(Cause::Magic | Cause::OnFire));
    for (first, second) in pairs() {
        let why = format!("{first:?} 以后 {second:?}");
        let id = cow(&mut g);
        g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::Armor, Some(10.0));
        // 魔法、着火不吃护甲（标签 bypasses_armor）
        let through = |w: Way, damage: f32| if piercing(w) { damage } else { absorbed(damage, 10.0) };
        let near = |g: &Game, want: f32| assert!((lost(g, id) - want).abs() < 1e-4, "{why}：掉了 {}，应是 {want}", lost(g, id));

        first.deal(&mut g, id, 4.0, true);
        let one = through(first, 4.0);
        near(&g, one);
        // 护甲减过的第一下不到 4 点，可是比的是 4 点
        second.deal(&mut g, id, 3.9, false);
        near(&g, one);
        second.deal(&mut g, id, 8.0, true);
        let two = one + through(second, 8.0 - 4.0);
        near(&g, two);
        // 记下的也是没算护甲的 8 点
        second.deal(&mut g, id, 7.9, false);
        near(&g, two);
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下（需求正文：不重新开始无敌时间）
#[test]
fn the_time_ends_when_the_first_hits_would() {
    let (mut g, _rules) = game();
    for (second, third) in pairs() {
        let why = format!("{second:?} 以后 {third:?}");
        let id = cow(&mut g);
        MELEE.deal(&mut g, id, 2.0, true);
        g.mob_ticks(5 - second.ticks());
        second.deal(&mut g, id, 4.0, true);
        assert_eq!(lost(&g, id), 4.0, "前提：第 5 刻补了差额：{why}");
        // 第一下以后的第 9 刻还算在里面，第 10 刻就不算了
        g.mob_ticks(4 - third.ticks());
        third.deal(&mut g, id, 3.0, false);
        assert_eq!((lost(&g, id), timers(&g, id).1), (4.0, 11), "第 9 刻：{why}");
        g.mob_ticks(1 - third.ticks());
        third.deal(&mut g, id, 3.0, true);
        assert_eq!((lost(&g, id), timers(&g, id)), (7.0, (10, 20)), "第 10 刻是新的一下：{why}");
        assert_eq!(cries(&g, HURT), 2, "{why}");
    }
}

/// 只多了 `bypasses_cooldown` 的伤害。原版这个标签是空的，数据包能往里加。
fn piercing_cooldown() -> Cause {
    let ty = DamageType {
        id: "rmc_test_wounder:fast".into(),
        message_id: "fast".into(),
        exhaustion: 0.0,
        scaling: Scaling::Never,
        sound: "entity.player.hurt",
        intentional: false,
        tags: vec!["bypasses_cooldown"],
    };
    Cause::Typed(Typed { ty: damage_type::intern(ty), by: By::Nobody })
}

// mob-hurt-cooldown / 无敌时间里更重的一下（需求正文：标了 bypasses_cooldown 的不受限制）
#[test]
fn bypasses_cooldown_is_a_full_hit() {
    let (mut g, _rules) = game();
    for fast in [Way::Hit(piercing_cooldown(), 0), Way::Wound(piercing_cooldown())] {
        let id = cow(&mut g);
        MELEE.deal(&mut g, id, 5.0, true);
        g.mob_ticks(3);
        g.mobs.get_mut(id).unwrap().vel = DVec3::ZERO;
        fast.deal(&mut g, id, 2.0, true);
        assert_eq!(lost(&g, id), 7.0, "轻的也整份受：{fast:?}");
        assert_eq!((timers(&g, id), cries(&g, HURT)), ((10, 20), 2), "和平常的一下一样：{fast:?}");
        if fast.ticks() == 0 {
            assert!(mob(&g, id).vel.x > 0.3, "推得动：{}", mob(&g, id).vel);
        }
        // 平常的接着和这一下的 2 点比
        MELEE.deal(&mut g, id, 2.0, false);
        MELEE.deal(&mut g, id, 3.0, true);
        assert_eq!(lost(&g, id), 8.0, "{fast:?}");
    }
}

// ---------------- 还手、算谁杀的（`resolveMobResponsibleForDamage`、`resolvePlayerResponsibleForDamage` 不看是不是整份） ----------------

// mob-hurt-cooldown / 无敌时间里更重的一下（只少了变红、击退和声音，还手照旧）
#[test]
fn a_difference_hit_is_answered() {
    let (mut g, _rules) = game();
    // 引擎自带的狼；跑 Goal 的模组怪（HurtByTarget）
    for kind in [Kind::Wolf, Kind::named(STALKER).expect("测试模组里有它")] {
        for (damage, answered) in [(2.0, true), (1.0, false)] {
            g.mobs.list.clear();
            let id = g.mobs.spawn(kind, DVec3::new(3.5, 64.0, 0.5), false, false);
            let foe = g.mobs.spawn(Kind::Cow, DVec3::new(6.5, 64.0, 0.5), false, false);
            Way::Hit(Cause::Generic, 0).deal(&mut g, id, 1.0, true);
            assert_eq!(mob(&g, id).target, 0, "前提：不知道找谁");
            Way::Hit(Cause::Mob(Kind::Cow), foe).deal(&mut g, id, damage, answered);
            g.mob_ticks(5);
            assert_eq!(mob(&g, id).target, if answered { foe } else { 0 }, "{}，第二下 {damage} 点", kind.spec().name);
        }
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下（差额打死的算在玩家头上）
#[test]
fn kill_credit_for_a_difference_hit() {
    let (mut g, _rules) = game();
    let nobody = Way::Hit(Cause::Generic, 0);
    // 玩家用差额打死的
    let id = cow(&mut g);
    nobody.deal(&mut g, id, 2.0, true);
    g.mobs.get_mut(id).unwrap().health = 3.0;
    MELEE.deal(&mut g, id, 6.0, true);
    assert!(!mob(&g, id).alive(), "前提：死了");
    assert_eq!(g.mobs.slain, [(PLAYER, id)]);

    // 玩家只打了那一下差额，接着被环境伤害的差额弄死：100 刻里都算他的
    let id = cow(&mut g);
    nobody.deal(&mut g, id, 2.0, true);
    MELEE.deal(&mut g, id, 3.0, true);
    assert_eq!(lost(&g, id), 3.0, "前提：玩家的是差额");
    g.mobs.get_mut(id).unwrap().health = 3.0;
    MAGIC.deal(&mut g, id, 7.0, true);
    assert!(!mob(&g, id).alive(), "前提：死了");
    assert_eq!(g.mobs.slain, [(PLAYER, id)]);

    // 玩家那一下没打着（不比上一下重），就不算他的
    let id = cow(&mut g);
    nobody.deal(&mut g, id, 2.0, true);
    MELEE.deal(&mut g, id, 2.0, false);
    g.mobs.get_mut(id).unwrap().health = 3.0;
    MAGIC.deal(&mut g, id, 7.0, true);
    assert!(!mob(&g, id).alive(), "前提：死了");
    assert_eq!(g.mobs.slain, []);
}

// ---------------- 真的环境伤害 ----------------

// mob-hurt-cooldown / 无敌时间里更重的一下 / 更重的一下（岩浆 4 点；点着以后烧的 1 点比它轻，不受）
#[test]
fn lava_after_a_light_hit() {
    let (mut g, _rules) = game();
    for (first, total) in [(2.0, 4.0), (4.0, 4.0), (5.0, 5.0)] {
        let id = cow(&mut g);
        // 碰着什么每 10 刻看一次，轮到哪一刻看编号（`Mobs::hazards`）：挑好时候，让它落在这一下以后的第 5 刻前后
        while (g.mobs.tick_count() + id as u64) % 10 != 5 {
            g.mob_ticks(1);
        }
        g.mobs.out.events.clear();
        Way::Hit(Cause::PlayerAttack, PLAYER).deal(&mut g, id, first, true);
        let c = mob(&g, id).pos.floor().as_ivec3();
        let fill = |g: &Game, b| {
            for x in -4..=4 {
                for y in 0..=2 {
                    for z in -4..=4 {
                        g.world.set(c + IVec3::new(x, y, z), b);
                    }
                }
            }
        };
        fill(&g, modtest::block("lava"));
        g.mob_ticks(9);
        assert!(mob(&g, id).fire > 0, "前提：碰着岩浆了");
        assert_eq!((lost(&g, id), timers(&g, id)), (total, (1, 11)), "先挨 {first} 点");
        assert_eq!(cries(&g, HURT), 1, "先挨 {first} 点");
        fill(&g, world::AIR);
    }
}

// mob-hurt-cooldown / 无敌时间里更重的一下 / 更重的一下（流血：剩 10 的倍数刻时受 1 点魔法伤害，`modtest::testfx`）
#[test]
fn an_effect_after_a_light_hit() {
    let (mut g, _rules) = game();
    let bleeding = Effect::parse("rmc_test_a:bleeding").expect("测试模组里有它");
    for (first, total) in [(None, 1.0), (Some(0.5), 1.0), (Some(1.0), 1.0), (Some(2.0), 2.0)] {
        let id = cow(&mut g);
        if let Some(damage) = first {
            MELEE.deal(&mut g, id, damage, true);
        }
        g.apply(vec![Cmd::AddMobEffect { mob: id, effect: MobEffectInstance::new(bleeding, 10, 0) }]);
        g.mob_ticks(1);
        assert_eq!(mob(&g, id).effects.len(), 1, "前提：效果给上了");
        assert_eq!(lost(&g, id), total, "先挨 {first:?}");
        assert_eq!(cries(&g, HURT), 1, "先挨 {first:?}");
    }
}
