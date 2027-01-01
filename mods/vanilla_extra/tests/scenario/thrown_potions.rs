//! 场景测试：扔出去的喷溅、滞留药水（openspec 变更 vanilla-extra-thrown-potions，specs/thrown-potions/spec.md）。
//!
//! 「另一个客户端看见」在 `crates/client/src/scenario_vanilla_extra.rs`；滞留药水留下的云是另一种能力，这里不管。
//!
//! 期望值抄自 26.3 `ThrowablePotionItem`、`AbstractThrownPotion`、`ThrownSplashPotion`、`ThrowableProjectile`、`Projectile`、
//! `ProjectileItem.DispenseConfig`、`HealOrHarmMobEffect`、`Potions`。

use crate::potions::{Flat, assert_on_me, effect, filled, hand, holding, inst, item, on_me, potion, state};
use crate::vanilla_extra::kind;
use game::access::edit;
use game::{Action, Game, NoHost, Show, Someone, Source};
use glam::{DVec3, IVec3};
use modapi::{
    Attribute, AttributeSupplier, Difficulty, EntityClass, EntityTypeBuilder, Goal, GoalBehaviour, GoalCtx, MobCategory, MobEffectInstance, ModDef, Potion, PotionContents, Registrar,
};
use modtest::sim;
use sim::Blocks;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::level::Level;
use sim::mob::Kind;
use sim::player::{GameMode, Player};
use sim::thrown::Thrown;
use vanilla_extra::enderman::EndermanData;
use world::{BlockId, reg};

/// `AbstractThrownPotion.getDefaultGravity`
const GRAVITY: f64 = 0.05;
/// `ThrowableProjectile.getAirDrag`
const DRAG: f64 = 0.99;
/// `Projectile.shoot`：散布 1 时每个方向最多偏多少（乘速度以前）。
const SPREAD: f64 = 0.0172275;

// ---------------- 测试生物 ----------------

/// 只有一种生物 `thrower`：往西平着扔一瓶喷溅的伤害药水，只扔一次。和 `vanilla_extra` 一起装（`vanilla_extra::setup`）。
pub static THROWER: ModDef = ModDef { id: "rmc_test_thrower", deps: &[], init: init_thrower };

struct ThrowOnce {
    done: bool,
}

impl GoalBehaviour for ThrowOnce {
    fn can_use(&mut self, _: &mut GoalCtx) -> bool {
        !self.done
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.done = true;
        let bottle = Potion::parse("minecraft:harming").expect("有伤害药水").stack(reg().item("splash_potion").expect("有喷溅药水"), 1);
        c.throw_item(bottle, DVec3::NEG_X, GRAVITY);
    }
}

fn init_thrower(r: &mut Registrar) {
    let class = EntityClass::animal().goal(1, Goal::Custom { name: "ThrowOnce", new: || Box::new(ThrowOnce { done: false }) });
    let key = r.entity_type("thrower", EntityTypeBuilder::of(class.should_drop_loot(false), MobCategory::Creature).sized(0.6, 1.8));
    r.entity_attributes(key, AttributeSupplier::mob().add(Attribute::MovementSpeed, 0.25));
}

// ---------------- 辅助 ----------------

/// 甲站在 (0.5, 64, 0.5)，半夜，生存模式，手里没用的东西不管。
pub(crate) fn field() -> (Game, Flat) {
    let (mut g, w) = holding(GameMode::Survival, Stack::new(item("glass_bottle"), 1));
    g.time.set(18_000.0);
    (g, w)
}

/// 走一刻，返回这一刻的声音和粒子。
pub(crate) fn tick(g: &mut Game, w: &mut Flat) -> Vec<Show> {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]).shows
}

/// `by` 从 `at` 以 `vel` 扔出一瓶，走到碎了，再走一刻（生物身上的效果在它们下一次更新时才有）。
fn throw(g: &mut Game, w: &mut Flat, s: Stack, at: DVec3, vel: DVec3, by: u32) -> Vec<Show> {
    g.lv.throw_item(at, vel, s, GRAVITY, by);
    let mut shows = Vec::new();
    for _ in 0..60 {
        shows.extend(tick(g, w));
        if g.lv.thrown.is_empty() {
            shows.extend(tick(g, w));
            return shows;
        }
    }
    panic!("前提：60 刻里该碎了：{:?}", g.lv.thrown);
}

/// 正好碎在 `at`（下面要有东西挡着）：从半格高处一刻砸下来。
pub(crate) fn smash(g: &mut Game, w: &mut Flat, s: Stack, at: DVec3) -> Vec<Show> {
    throw(g, w, s, at + DVec3::Y * 0.5, DVec3::NEG_Y, 0)
}

/// 离玩家远远的地方，瓶子平常碎在这。
pub(crate) const SPOT: DVec3 = DVec3::new(8.5, 64.0, 8.5);

/// 放一头牛，它的碰撞盒和碎在 [`SPOT`] 的瓶子（宽 0.25）之间隔 `gap` 格。
fn cow_at_gap(g: &mut Game, gap: f64) -> u32 {
    let id = g.mobs.spawn(Kind::Cow, SPOT, false, false);
    let b = g.mobs.get(id).unwrap().bbox();
    let half = (b.max.x - b.min.x) / 2.0;
    let m = g.mobs.get_mut(id).unwrap();
    m.pos.x -= half + gap + 0.125;
    id
}

/// 生物身上的这个效果：(剩几刻, 等级)。
pub(crate) fn on_mob(g: &Game, id: u32, name: &str) -> Option<(i32, u8)> {
    let e = effect(name);
    g.mobs.get(id).expect("还在").effects.iter().find(|x| x.effect == e).map(|x| (x.duration, x.amplifier))
}

/// 装着 `base` 和另加的 `extra` 的喷溅药水。
fn mixed(base: Option<&str>, extra: Vec<MobEffectInstance>) -> Stack {
    let mut s = Stack::new(item("splash_potion"), 1);
    PotionContents { potion: base.map(potion), custom_effects: extra, ..Default::default() }.put(&mut s);
    s
}

/// 世界事件：(编号, 哪一格, 数)。
fn events(shows: &[Show]) -> Vec<(u32, IVec3, u32)> {
    shows.iter().filter_map(|s| if let Show::LevelEvent { event, pos, data } = s { Some((*event, pos.floor().as_ivec3(), *data)) } else { None }).collect()
}

/// 有没有响过这个声音：(类别, 音量)。
pub(crate) fn heard(shows: &[Show], name: &str) -> Vec<(Source, f32)> {
    shows.iter().filter_map(|s| if let Show::Sound { sound, source, volume, .. } = s { (sound == name).then_some((*source, *volume)) } else { None }).collect()
}

fn source(name: &str) -> Source {
    Source::Of(Level::SOUND_SOURCES.iter().position(|s| *s == name).expect("有这一类") as u8)
}

/// 刚出手时的速度：可能已经飞了几刻，倒推回去。
fn launched(t: &Thrown) -> DVec3 {
    (0..t.life).fold(t.vel, |v, _| v / DRAG + DVec3::Y * GRAVITY)
}

/// 每个方向离 `want` 都不超过 `most`。
#[track_caller]
fn assert_near(got: DVec3, want: DVec3, most: f64, what: &str) {
    assert!((got - want).abs().max_element() <= most, "{what}：是 {got}，应在 {want} 的 {most} 以内");
}

// ---------------- 扔药水 ----------------

// thrown-potions / 扔药水 / 扔出去（需求正文：滞留的一样、响扔的声音）
#[test]
fn throwing() {
    for (name, category) in [("splash_potion", "player"), ("lingering_potion", "neutral")] {
        let held = Stack { count: 2, ..filled(name, "swiftness") };
        let (mut g, mut w) = holding(GameMode::Survival, held.clone());
        assert_eq!((g.player.x_rot, g.player.y_rot, g.player.delta), (0.0, 0.0, DVec3::ZERO), "前提：朝南平视，站着不动");
        g.act(Action::UseItem, &mut w);
        assert_eq!(hand(&g), Stack { count: 1, ..held.clone() }, "少一瓶");
        assert_eq!(g.lv.thrown.len(), 1, "应正好飞着一个：{:?}", g.lv.thrown);
        let t = g.lv.thrown[0].clone();
        assert_eq!((t.item.clone(), t.by, t.gravity), (Stack { count: 1, ..held }, g.id, GRAVITY));
        assert_near(t.pos, DVec3::new(0.5, 64.0 + 1.62 - 0.1, 0.5), 1e-6, "从眼睛下 0.1 处出手");
        // Projectile.shootFromRotation：只有竖直那一份减 20 度，然后变成单位长度
        let dir = DVec3::new(0.0, 20f64.to_radians().sin(), 1.0).normalize();
        assert_near(t.vel, dir * 0.5, SPREAD * 0.5 + 1e-6, "速度 0.5，斜着往上");
        assert!((t.vel.length() - 0.5).abs() < 0.02, "速度大小：{}", t.vel.length());
        let up = (t.vel.y / t.vel.z).atan().to_degrees();
        assert!((up - 20.0).abs() < 3.0, "往上约 20 度：{up}");

        let shows = tick(&mut g, &mut w);
        assert_eq!(heard(&shows, &format!("entity.{name}.throw")), [(source(category), 0.5)]);
        let mut before = t.vel;
        for _ in 0..3 {
            let v = g.lv.thrown[0].vel;
            assert_near(v, (before - DVec3::Y * GRAVITY) * DRAG, 1e-6, "每刻往下加 0.05");
            before = v;
            tick(&mut g, &mut w);
        }
    }
}

// 源码对照：`ThrowableProjectile.tick` 先加重力、再乘阻力，然后用新的速度走这一步
#[test]
fn gravity_and_drag_come_before_the_step() {
    let (mut g, mut w) = field();
    let (at, vel) = (DVec3::new(8.5, 70.0, 8.5), DVec3::new(0.3, 0.2, 0.0));
    g.lv.throw_item(at, vel, filled("splash_potion", "swiftness"), GRAVITY, 0);
    tick(&mut g, &mut w);
    let t = g.lv.thrown[0].clone();
    let want = (vel - DVec3::Y * GRAVITY) * DRAG;
    assert_near(t.vel, want, 1e-6, "速度");
    assert_near(t.pos, at + want, 1e-6, "位置");
}

// thrown-potions / 扔药水 / 扔进水里（`ThrowableProjectile.applyInertia`：先加重力，水里乘 0.8，空气里乘 0.99）
#[test]
fn water_slows_it_down() {
    let (mut g, mut w) = field();
    for (x, y, z) in (8..16).flat_map(|x| (64..76).flat_map(move |y| (18..23).map(move |z| (x, y, z)))) {
        w.0.insert([x, y, z], state("water"));
    }
    let vel = DVec3::X * 0.5;
    let from = [DVec3::new(9.5, 72.5, 8.5), DVec3::new(9.5, 72.5, 20.5)];
    for p in from {
        g.lv.throw_item(p, vel, filled("splash_potion", "swiftness"), GRAVITY, 0);
    }
    let mut want = [(from[0], vel, DRAG), (from[1], vel, 0.8)];
    for t in 1..=8 {
        tick(&mut g, &mut w);
        assert_eq!(g.lv.thrown.len(), 2, "前提：第 {t} 刻都还飞着");
        for (got, (pos, vel, drag)) in g.lv.thrown.iter().zip(&mut want) {
            *vel = (*vel - DVec3::Y * GRAVITY) * *drag;
            *pos += *vel;
            assert_near(got.vel, *vel, 1e-6, &format!("第 {t} 刻的速度（乘 {drag}）"));
            assert_near(got.pos, *pos, 1e-6, &format!("第 {t} 刻的位置（乘 {drag}）"));
        }
    }
    assert_eq!(at(&w, g.lv.thrown[1].pos.floor().as_ivec3()), state("water"), "前提：一直在水里");
}

// thrown-potions / 扔药水 / 跑着扔（`Projectile.shootFromRotation`：加上 `getKnownMovement`，在地上时竖直的不加）
#[test]
fn running_adds_to_the_throw() {
    let run = DVec3::new(0.0, 0.0, 0.28);
    let table = [
        ("站着", DVec3::ZERO, true, DVec3::ZERO),
        ("往前跑", run, true, run),
        ("斜着跑上台阶", DVec3::new(0.2, 0.5, 0.2), true, DVec3::new(0.2, 0.0, 0.2)),
        ("跳起来", DVec3::new(0.0, 0.33, 0.28), false, DVec3::new(0.0, 0.33, 0.28)),
    ];
    for (what, moved, ground, extra) in table {
        let (mut g, mut w) = holding(GameMode::Survival, filled("splash_potion", "swiftness"));
        let p = &mut g.player;
        (p.old_pos, p.on_ground) = (p.pos - moved, ground);
        // 服务端的 `delta` 不算数：故意写成别的
        p.delta = DVec3::new(-0.7, 0.3, -0.7);
        g.act(Action::UseItem, &mut w);
        let [t] = &g.lv.thrown[..] else { panic!("应正好飞着一个：{:?}", g.lv.thrown) };
        let still = DVec3::new(0.0, 20f64.to_radians().sin(), 1.0).normalize() * 0.5;
        assert_near(t.vel, still + extra, SPREAD * 0.5 + 1e-6, what);
    }
}

// thrown-potions / 扔药水（需求正文：创造模式不少）
#[test]
fn creative_keeps_the_bottle() {
    let held = filled("splash_potion", "swiftness");
    let (mut g, mut w) = holding(GameMode::Creative, held.clone());
    g.act(Action::UseItem, &mut w);
    assert_eq!((g.inv.items[0].clone(), g.lv.thrown.len()), (Some(held), 1));
}

// thrown-potions / 扔药水 / 发射器射药水
#[test]
fn dispenser_shoots_it() {
    for name in ["splash_potion", "lingering_potion"] {
        let (mut g, mut w) = field();
        let (p, bottle) = (IVec3::new(8, 64, 8), filled(name, "swiftness"));
        w.0.insert(p.to_array(), reg().with(state("dispenser"), "facing", "south"));
        edit(&mut w, &mut g.lv, |e| {
            e.entity(p).items[4] = Some(bottle.clone());
            e.set(p - IVec3::Z, state("redstone_block"));
        });
        let mut shows = Vec::new();
        for _ in 0..10 {
            shows.extend(tick(&mut g, &mut w));
            if !g.lv.thrown.is_empty() {
                break;
            }
        }
        let [t] = &g.lv.thrown[..] else { panic!("应正好射出一个：{:?}", g.lv.thrown) };
        assert_eq!((t.item.clone(), t.by, t.gravity), (bottle, 0, GRAVITY));
        // DispenseConfig：1.1 × 1.25、6 × 0.5
        assert_near(launched(&t), DVec3::Z * 1.375, SPREAD * 3.0 * 1.375 + 2e-3, "朝南，速度 1.375，散布 3");
        assert!(edit(&mut w, &mut g.lv, |e| e.entity(p).items.iter().all(Option::is_none)), "发射器空了");
        assert!(g.drops.list.is_empty(), "没有当普通东西吐出来");
        assert_eq!(heard(&shows, "block.dispenser.launch").len(), 1, "发射的声音");
    }
}

/// 离玩家 3 格的 `thrower` 朝他扔一瓶，走到碎了。
fn hit_by_mob(health: f32) -> Game {
    let (mut g, mut w) = field();
    g.lv.difficulty = Difficulty::Normal;
    g.player.vitals.health = health;
    let k = Kind::named("rmc_test_thrower:thrower").expect("装了测试生物");
    let id = g.mobs.spawn(k, g.player.pos + DVec3::X * 3.0, false, false);
    let mut thrown = false;
    for _ in 0..20 {
        tick(&mut g, &mut w);
        thrown |= g.lv.thrown.iter().any(|t| t.by == id);
    }
    assert!(thrown && g.lv.thrown.is_empty(), "前提：它扔了一瓶，碎了");
    g
}

// thrown-potions / 扔药水 / 生物扔的
#[test]
fn thrown_by_a_mob() {
    // HealOrHarmMobEffect：6 << 0；普通难度伤害不变
    let g = hit_by_mob(20.0);
    assert_eq!((g.player.vitals.health, g.player.alive()), (14.0, true));
    let g = hit_by_mob(5.0);
    assert_eq!(g.player.vitals.dead.as_deref(), Some("death.attack.indirectMagic:rmc_test_thrower:thrower"), "死亡消息里是它");
}

// thrown-potions / 扔药水（滞留的也扔得出去、碎得掉；药水不直接溅到人身上）
#[test]
fn lingering_bottle_breaks() {
    let (mut g, mut w) = field();
    let at = g.player.pos + DVec3::X * 1.5;
    let shows = smash(&mut g, &mut w, filled("lingering_potion", "swiftness"), at);
    assert!(g.lv.thrown.is_empty());
    assert_eq!(events(&shows).iter().map(|e| e.0).collect::<Vec<_>>(), [2002, 1053]);
    assert!(g.player.vitals.effects.is_empty(), "没有喷溅");
}

// ---------------- 喷溅按远近给效果 ----------------

// thrown-potions / 喷溅按远近给效果 / 正砸中
#[test]
fn direct_hit() {
    let (mut g, mut w) = field();
    let at = g.player.pos + DVec3::Y * 6.0;
    throw(&mut g, &mut w, filled("splash_potion", "swiftness"), at, DVec3::ZERO, 0);
    assert_on_me(&g, "speed", 3600, 0);
    assert_eq!(g.player.vitals.effects.len(), 1);
}

// thrown-potions / 喷溅按远近给效果 / 正砸中（贴着脸扔的，头一刻就砸中：碰撞用的外扩和算距离的是同一个 `computeMargin`，
// 所以不管飞了几刻，两个盒子都挨着）
#[test]
fn point_blank_hit_is_full_strength() {
    let (mut g, mut w) = field();
    let at = g.player.pos + DVec3::Y * 2.5;
    throw(&mut g, &mut w, filled("splash_potion", "swiftness"), at, DVec3::NEG_Y, 0);
    assert_on_me(&g, "speed", 3600, 0);
}

// thrown-potions / 喷溅按远近给效果 / 离两格
#[test]
fn two_blocks_away() {
    let (mut g, mut w) = field();
    let cow = cow_at_gap(&mut g, 2.0);
    smash(&mut g, &mut w, filled("splash_potion", "swiftness"), SPOT);
    let (left, amp) = on_mob(&g, cow, "speed").expect("牛应有迅捷");
    assert_eq!(amp, 0);
    assert!((1795..=1800).contains(&left), "强度 0.5：{left}");
    assert!(g.player.vitals.effects.is_empty(), "玩家离得远");
}

// thrown-potions / 喷溅按远近给效果 / 离得远不给
#[test]
fn too_far_or_too_short() {
    for (name, gap, given) in [("swiftness", 4.1, false), ("turtle_master", 3.9, false), ("swiftness", 3.9, true)] {
        let (mut g, mut w) = field();
        let cow = cow_at_gap(&mut g, gap);
        smash(&mut g, &mut w, filled("splash_potion", name), SPOT);
        // 神龟 400 刻 × 0.025 = 10 刻，太短；迅捷 3600 × 0.025 = 90 刻，说明 3.9 格还在范围里
        assert_eq!(!g.mobs.get(cow).unwrap().effects.is_empty(), given, "{name} 离 {gap} 格：{:?}", g.mobs.get(cow).unwrap().effects);
    }
}

// thrown-potions / 喷溅按远近给效果（需求正文：不超过 20 刻的不给；一直有的 `mapDuration` 不变）
#[test]
fn short_and_infinite_effects() {
    let (mut g, mut w) = field();
    let cow = cow_at_gap(&mut g, 2.0);
    // 一半：38 → 19，44 → 22
    let s = mixed(None, vec![inst("speed", -1, 1), inst("slowness", 38, 0), inst("weakness", 44, 0)]);
    smash(&mut g, &mut w, s, SPOT);
    assert_eq!(on_mob(&g, cow, "speed"), Some((-1, 1)), "一直有");
    assert_eq!(on_mob(&g, cow, "slowness"), None, "太短");
    let (left, _) = on_mob(&g, cow, "weakness").expect("超过 20 刻的给");
    assert!((19..=22).contains(&left), "{left}");
}

// thrown-potions / 喷溅按远近给效果 / 亡灵反过来
#[test]
fn healing_hurts_zombies() {
    let (mut g, mut w) = field();
    let id = g.mobs.spawn(kind("zombie"), SPOT, false, false);
    assert_eq!(g.mobs.get(id).unwrap().health, 20.0, "前提：满血");
    throw(&mut g, &mut w, filled("splash_potion", "healing"), SPOT + DVec3::Y * 2.5, DVec3::NEG_Y, 0);
    assert_eq!(g.mobs.get(id).unwrap().health, 14.0);
    assert!(g.mobs.get(id).unwrap().effects.is_empty(), "不留在身上");
}

/// `mode` 模式的乙，站在 `at`。
fn join(g: &mut Game, at: DVec3, mode: GameMode) -> u32 {
    join_as(g, Me::new("乙", 2), at, mode)
}

/// 同 [`join`]，进来的是 `me`。
pub(crate) fn join_as(g: &mut Game, me: Me, at: DVec3, mode: GameMode) -> u32 {
    let mut s = Someone::new(me, mode);
    s.player = Player::new(at, mode);
    (s.player.on_ground, s.player.flying, s.spawned) = (true, false, true);
    g.join(s)
}

/// 乙身上：(血, 迅捷剩几刻)。
fn state_of(g: &Game, id: u32) -> (f32, Option<i32>) {
    let (v, e) = (&g.body_of(id).expect("乙在场").vitals, effect("speed"));
    (v.health, v.effects.iter().find(|x| x.0 == e).map(|x| x.1))
}

// thrown-potions / 喷溅按远近给效果（需求正文：旁观的玩家不受影响；盔甲架身上没有效果，没有可看的）
#[test]
fn spectators_are_left_out() {
    for (mode, given) in [(GameMode::Survival, true), (GameMode::Spectator, false)] {
        let (mut g, mut w) = field();
        let yi = join(&mut g, SPOT + DVec3::X, mode);
        smash(&mut g, &mut w, filled("splash_potion", "swiftness"), SPOT);
        assert_eq!(state_of(&g, yi).1.is_some(), given, "{mode:?}");
    }
}

// 源码对照：规则 `pvp` 关着时别的玩家扔的伤不到人（`ServerPlayer.hurtServer`），别的效果照给（`addEffect` 不看规则）
#[test]
fn pvp_off_stops_only_the_damage() {
    for (pvp, health) in [(1, 14.0), (0, 20.0)] {
        let (mut g, mut w) = field();
        g.lv.game_rules.set(Rule::PVP, pvp);
        let (yi, by) = (join(&mut g, SPOT, GameMode::Survival), g.id);
        assert_eq!(state_of(&g, yi), (20.0, None), "前提：满血，没有效果");
        let s = mixed(Some("harming"), vec![inst("speed", 3600, 0)]);
        throw(&mut g, &mut w, s, SPOT + DVec3::Y * 6.0, DVec3::ZERO, by);
        let (got, speed) = state_of(&g, yi);
        assert_eq!(got, health, "pvp = {pvp}");
        assert!(speed.is_some_and(|t| (3597..=3600).contains(&t)), "pvp = {pvp}：迅捷 {speed:?}");
    }
}

// 源码对照：玩家扔死的，死亡消息里是扔的人（`DamageSource.getLocalizedDeathMessage`；`:@` 表示后面是玩家的名字）
#[test]
fn death_message_names_the_thrower() {
    let (mut g, mut w) = field();
    let (yi, by) = (join(&mut g, SPOT, GameMode::Survival), g.id);
    g.as_player(yi, |g| g.player.vitals.health = 5.0).expect("乙在场");
    throw(&mut g, &mut w, filled("splash_potion", "harming"), SPOT + DVec3::Y * 6.0, DVec3::ZERO, by);
    assert_eq!(g.body_of(yi).unwrap().vitals.dead.as_deref(), Some("death.attack.indirectMagic:@甲"));
}

// 源码对照：没有人扔的（发射器射的），死亡消息里是那瓶药水（`DamageSource.getLocalizedDeathMessage`：没有凶手就说直接打中的那个）
#[test]
fn death_message_names_the_bottle() {
    let (mut g, mut w) = field();
    g.player.vitals.health = 5.0;
    let at = g.player.pos + DVec3::Y * 6.0;
    throw(&mut g, &mut w, filled("splash_potion", "harming"), at, DVec3::ZERO, 0);
    assert_eq!(g.player.vitals.dead.as_deref(), Some("death.attack.indirectMagic:minecraft:splash_potion"));
}

// ---------------- 水瓶砸下去 ----------------

/// [`SPOT`] 那一格。
const CELL: IVec3 = IVec3::new(8, 64, 8);

fn lit(name: &str) -> BlockId {
    let id = reg().with(state(name), "lit", "true");
    assert_eq!(reg().get(id, "lit"), Some("true"), "前提：{name} 点得着");
    id
}

fn at(w: &Flat, p: IVec3) -> BlockId {
    w.block(p.x, p.y, p.z)
}

/// [`CELL`] 的四邻：东边火、西边蜡烛、南边营火、北边插蜡烛的蛋糕，都点着；东南角上还有一格火。
fn hearth(w: &mut Flat) -> [(IVec3, BlockId); 5] {
    let list = [(IVec3::X, state("fire")), (IVec3::NEG_X, lit("candle")), (IVec3::Z, lit("campfire")), (IVec3::NEG_Z, lit("candle_cake")), (IVec3::new(1, 0, 1), state("fire"))]
        .map(|(d, id)| (CELL + d, id));
    w.0.extend(list.map(|(p, id)| (p.to_array(), id)));
    list
}

// thrown-potions / 水瓶砸下去 / 灭火（需求正文：滞留的也行，只灭那几格）
#[test]
fn water_puts_out_fires() {
    for name in ["splash_potion", "lingering_potion"] {
        let (mut g, mut w) = field();
        let [fire, candle, campfire, cake, corner] = hearth(&mut w);
        let shows = smash(&mut g, &mut w, filled(name, "water"), SPOT);
        assert_eq!(at(&w, fire.0), world::AIR, "{name}：火没了");
        for (p, id) in [candle, campfire, cake] {
            assert_eq!(at(&w, p), reg().with(id, "lit", "false"), "{name}：灭了，方块还在");
        }
        assert_eq!(reg().block(at(&w, corner.0)).name, "fire", "{name}：斜着的不灭");
        assert!(events(&shows).contains(&(1009, campfire.0, 0)), "{name}：营火灭的声音 {:?}", events(&shows));
    }
}

// thrown-potions / 水瓶砸下去（需求正文：砸到的那一面外一格、砸到的那一格）
#[test]
fn water_puts_out_what_it_hits() {
    // 火没有碰撞，瓶子穿过去砸在地上：地面外一格就是火
    let (mut g, mut w) = field();
    w.0.insert(CELL.to_array(), state("fire"));
    smash(&mut g, &mut w, filled("splash_potion", "water"), SPOT);
    assert_eq!(at(&w, CELL), world::AIR);
    // 正砸在营火上
    let (mut g, mut w) = field();
    let camp = lit("campfire");
    w.0.insert(CELL.to_array(), camp);
    throw(&mut g, &mut w, filled("splash_potion", "water"), SPOT + DVec3::Y, DVec3::NEG_Y, 0);
    assert_eq!(at(&w, CELL), reg().with(camp, "lit", "false"));
}

// thrown-potions / 水瓶砸下去 / 伤末影人（需求正文：4 格内着火的玩家也灭，远的不灭）
#[test]
fn water_hurts_endermen_and_soaks_the_burning() {
    let (mut g, mut w) = field();
    let spot = g.player.pos + DVec3::X * 3.0;
    // 宽 0.6 和 0.9，瓶子宽 0.25：都隔 2 格
    let enderman = g.mobs.spawn(kind("enderman"), spot - DVec3::Z * 2.425, false, false);
    let near = g.mobs.spawn(Kind::Cow, spot + DVec3::Z * 2.575, false, false);
    let far = g.mobs.spawn(Kind::Cow, spot + DVec3::X * 5.0, false, false);
    // 不是 20 的倍数，这两刻里不会烧到血
    for id in [near, far] {
        g.mobs.get_mut(id).unwrap().fire = 190;
    }
    g.player.vitals.fire = 190;
    assert_eq!(g.mobs.get(enderman).unwrap().health, 40.0, "前提：满血");
    smash(&mut g, &mut w, filled("splash_potion", "water"), spot);
    assert_eq!(g.mobs.get(enderman).expect("还在").health, 39.0, "末影人掉 1 点");
    let cow = |id| g.mobs.get(id).map(|m| (m.on_fire(), m.health)).expect("还在");
    assert_eq!((cow(near), cow(far)), ((false, 10.0), (true, 10.0)), "近的牛不烧了、没受伤，远的还烧着");
    assert!(g.player.vitals.fire <= 0 && g.player.vitals.health == 20.0, "玩家也不烧了");
}

/// 末影人传送了几次：每次一路粒子（`levelEvent(2018)`）。
fn teleports(shows: &[Show]) -> usize {
    events(shows).iter().filter(|e| e.0 == 2018).count()
}

// 源码对照：没有人扔的水，`EnderMan.hurtServer` 只走药水那一支：受 1 点，一直试到传送走。后一支（不是活物伤的，十回有九回
// 再传送一次）不走，所以每只正好传送一次
#[test]
fn endermen_dodge_water_once() {
    let (mut g, mut w) = field();
    // 不盯着它们
    g.player.x_rot = 90.0;
    let ring = (-1..=1).flat_map(|x| (-1..=1).map(move |z| DVec3::new(x as f64, 0.0, z as f64))).filter(|d| *d != DVec3::ZERO);
    let men: Vec<(u32, DVec3)> = ring.map(|d| SPOT + d * 2.0).map(|at| (g.mobs.spawn(kind("enderman"), at, false, false), at)).collect();
    let shows = smash(&mut g, &mut w, filled("splash_potion", "water"), SPOT);
    for (id, at) in &men {
        let m = g.mobs.get(*id).expect("还在");
        assert_eq!(m.health, 39.0, "掉 1 点");
        assert!(m.pos.distance(*at) > 0.5, "传送走了：{at} → {}", m.pos);
    }
    assert_eq!(teleports(&shows), men.len(), "每只一次");
}

// 源码对照：被水泼死的末影人照样掉出抱着的方块（`dropCustomDeathLoot`），死了不传送（`EnderMan.teleport` 先看 `isAlive`）
#[test]
fn endermen_killed_by_water_drop_their_block() {
    let (mut g, mut w) = field();
    let id = g.mobs.spawn(kind("enderman"), SPOT + DVec3::X * 2.0, false, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.health = 1.0;
    m.data_mut::<EndermanData>().expect("是末影人").carried = Some(state("pumpkin"));
    let shows = smash(&mut g, &mut w, filled("splash_potion", "water"), SPOT);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "死了");
    let fallen: Vec<_> = g.drops.list.iter().map(|i| (i.stack.name(), i.stack.count)).filter(|s| s.0 == "pumpkin").collect();
    assert_eq!(fallen, [("pumpkin", 1)]);
    assert_eq!(teleports(&shows), 0);
}

// 源码对照：`EnderMan.hurtServer` 里扔来的药水只有水伤得到它（`hurtWithCleanWater`）
#[test]
fn endermen_are_not_hurt_by_harming() {
    let (mut g, mut w) = field();
    let id = g.mobs.spawn(kind("enderman"), SPOT + DVec3::X, false, false);
    smash(&mut g, &mut w, filled("splash_potion", "harming"), SPOT);
    assert_eq!(g.mobs.get(id).expect("还在").health, 40.0);
}

// thrown-potions / 水瓶砸下去 / 别的药水不灭火
#[test]
fn other_potions_leave_fires_alone() {
    let (mut g, mut w) = field();
    let all = hearth(&mut w);
    g.player.vitals.fire = 190;
    g.player.pos = SPOT + DVec3::new(2.5, 0.0, -2.5);
    smash(&mut g, &mut w, filled("splash_potion", "swiftness"), SPOT);
    assert!(on_me(&g, "speed").is_some(), "前提：玩家在范围里");
    assert!(g.player.vitals.fire > 0, "人也还烧着");
    for (p, id) in all {
        assert_eq!(reg().block(at(&w, p)).name, reg().block(id).name);
        assert_eq!(reg().get(at(&w, p), "lit"), reg().get(id, "lit"), "还点着");
    }
}

// ---------------- 碎裂看得见听得见 ----------------

// thrown-potions / 碎裂看得见听得见（需求正文：哪种编号、什么颜色；客户端冒什么在 client 的 scenario_vanilla_extra）
#[test]
fn breaking_events() {
    // 颜色：迅捷 3402751、瞬间治疗 16262179（MobEffects）、水 -13083194（PotionContents.BASE_POTION_COLOR）
    for (name, burst, sound, color) in [("swiftness", 2002, 1053, 3_402_751), ("healing", 2007, 1054, 16_262_179), ("water", 2002, 1053, -13_083_194i32 as u32 & 0xFF_FFFF)] {
        let (mut g, mut w) = field();
        let shows = smash(&mut g, &mut w, filled("splash_potion", name), SPOT);
        let got: Vec<_> = events(&shows).into_iter().map(|(e, p, d)| (e, p, d & 0xFF_FFFF)).collect();
        assert_eq!(got, [(burst, CELL, color), (sound, CELL, 0)], "{name}");
    }
}
