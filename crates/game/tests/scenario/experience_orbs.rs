//! 场景测试：捡经验球、经验修补、繁殖给经验、模组改经验、玩家的 TNT（openspec 变更 experience-orbs，specs/experience-orbs/spec.md）。只用权威 crate。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::{Action, Game, NoHost, Pointed, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::hooks::{Env, LevelChange, LivingExperienceDrop, ModDef, PickupXp, Prio, Registrar, XpChange, build};
use sim::item::Stack;
use sim::mob::{Kind, PLAYER};
use sim::orb::Orb;
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

/// y < 64 是石头，不会变。
struct Flat;

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        assert!(list.is_empty(), "这里的测试不改方块：{list:?}");
        false
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

/// 玩家站在 `FEET` 的地上，身上是空的；不自然生成生物。
fn game(mode: GameMode) -> Game {
    let mut g = Game::new(FEET, mode);
    g.player.on_ground = true;
    g.spawned = true;
    g.inv = Default::default();
    g.time.speed = 1.0;
    g.time.paused = false;
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    g
}

fn hooked(init: fn(&mut Registrar)) -> Game {
    let m = ModDef { id: "rmc_test_xp", deps: &[], init };
    let hooks = Arc::new(build(&[&m], &Env::default()).unwrap_or_else(|e| panic!("应通过启动检查：{e}")));
    let mut g = game(GameMode::Survival);
    g.lv.set_hooks(hooks);
    g
}

fn tick(g: &mut Game) {
    g.tick(&mut Flat, &mut NoHost::default());
}

/// 在 `at` 放一个静止的球：`count` 个 `value` 点的。
fn put(g: &mut Game, at: DVec3, value: i32, count: i32) {
    let mut orb = Orb::new(at, DVec3::ZERO, value);
    orb.count = count;
    orb.on_ground = at.y == FEET.y;
    g.lv.add_orb(orb);
}

/// 还在的球：(点数, 个数)，从小到大。个数是 0 的已经没了。
fn orbs(g: &Game) -> Vec<(i32, i32)> {
    let mut v: Vec<_> = g.lv.orbs.iter().filter(|o| o.count > 0).map(|o| (o.value, o.count)).collect();
    v.sort();
    v
}

/// (等级, 总数)。
fn xp(p: &Player) -> (i32, i32) {
    (p.xp.level, p.xp.total)
}

/// 临时的数据包目录，丢掉时删掉。
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 装着经验修补（照原版 `mending` 的效果）的一局；不用官方 jar。
fn mending_game(name: &str) -> (Game, Dir) {
    let dir = Dir(std::env::temp_dir().join(format!("rmc-test-orb-{name}-{}", std::process::id())));
    let pack = dir.0.join("datapacks/a");
    let ench = pack.join("data/minecraft/enchantment");
    std::fs::create_dir_all(&ench).expect("建不了临时目录");
    std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了文件");
    std::fs::write(
        ench.join("mending.json"),
        r#"{"description":"Mending","supported_items":"minecraft:iron_sword","weight":2,"max_level":1,"anvil_cost":4,"slots":["any"],
            "min_cost":{"base":25,"per_level_above_first":25},"max_cost":{"base":75,"per_level_above_first":25},
            "effects":{"minecraft:repair_with_xp":[{"effect":{"type":"minecraft:multiply","factor":2.0}}]}}"#,
    )
    .expect("写不了文件");
    let mut g = game(GameMode::Survival);
    g.cmd.engine = sim::commands::Commands::new(Some(dir.0.join("datapacks")), &g.lv.hooks);
    tick(&mut g);
    assert!(g.lv.enchantments.get("minecraft:mending").is_some(), "前提：经验修补读进来了");
    (g, dir)
}

/// 主手（0 号格）放一把掉了 `damage` 耐久、有经验修补的铁剑。
fn give_sword(g: &mut Game, damage: u16) {
    let line = format!("give @s iron_sword[enchantments={{mending:1}},damage={damage}]");
    let o = g.execute(&line, PermissionLevel::Gamemasters, &mut Flat);
    assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{line}：{:?} {:?}", o.error, o.results);
    assert_eq!(g.inv.selected, 0, "前提：手上是 0 号格");
    let s = g.inv.items[0].as_ref().expect("前提：剑在手上");
    assert_eq!((s.name(), s.damage), ("iron_sword", damage), "前提");
}

fn damage(g: &Game, slot: usize) -> u16 {
    g.inv.items[slot].as_ref().expect("剑应还在").damage
}

// ---------------- 捡经验球 ----------------

// experience-orbs / 捡经验球 / 一个一个捡
#[test]
fn 一个一个捡() {
    let mut g = game(GameMode::Survival);
    put(&mut g, FEET, 7, 3);
    assert_eq!((xp(&g.player), g.player.take_xp_delay), ((0, 0), 0), "前提");
    // (这一刻以后的总数, 球剩几个)
    for (i, (total, left)) in [(7, 2), (7, 2), (14, 1), (14, 1), (21, 0)].into_iter().enumerate() {
        tick(&mut g);
        assert_eq!(g.player.xp.total, total, "第 {} 刻的总数", i + 1);
        let want = if left > 0 { vec![(7, left)] } else { vec![] };
        assert_eq!(orbs(&g), want, "第 {} 刻的球", i + 1);
    }
    assert_eq!(xp(&g.player), (2, 21));
}

#[test]
fn 隔着卸载边界捡不到() {
    struct Edge;
    impl Blocks for Edge {
        fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
            Flat.block(x, y, z)
        }
        fn column_loaded(&self, x: i32, _: i32) -> bool {
            x < 16
        }
    }
    impl EditWorld for Edge {
        fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
            Flat.apply(list)
        }
    }
    let mut g = game(GameMode::Survival);
    g.player.pos.x = 15.9;
    put(&mut g, FEET.with_x(16.1), 7, 1);
    g.tick(&mut Edge, &mut NoHost::default());
    assert_eq!(orbs(&g), [(7, 1)]);
    assert_eq!(g.player.xp.total, 0);
    tick(&mut g);
    assert!(orbs(&g).is_empty());
    assert_eq!(g.player.xp.total, 7);
}

// experience-orbs / 经验球怎么动 / 飞向玩家（真正的旁观者不吸引）
#[test]
fn 旁观者不吸引经验球() {
    let mut g = game(GameMode::Spectator);
    let at = FEET + DVec3::X * 4.0;
    put(&mut g, at, 1, 1);
    tick(&mut g);
    assert_eq!(g.lv.orbs[0].following, None);
    assert_eq!(g.lv.orbs[0].pos.x, at.x);
}

// experience-orbs / 捡经验球 / 捡不了
#[test]
fn 旁观的捡不了() {
    let mut g = game(GameMode::Spectator);
    put(&mut g, FEET, 7, 3);
    for _ in 0..20 {
        tick(&mut g);
    }
    assert_eq!((g.player.mode, g.player.pos), (GameMode::Spectator, FEET), "前提：旁观的玩家一直站在球上");
    assert_eq!(orbs(&g), [(7, 3)]);
    assert_eq!(xp(&g.player), (0, 0));
}

// experience-orbs / 捡经验球 / 捡不了
#[test]
fn 死了的捡不了() {
    let mut g = game(GameMode::Survival);
    let o = g.execute("kill @s", PermissionLevel::Gamemasters, &mut Flat);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(!g.player.alive(), "前提：死了");
    assert!(orbs(&g).is_empty(), "前提：没有别的球");
    // 清掉死亡时留下的速度，让尸体从球的位置静止开始。
    g.player.delta = DVec3::ZERO;
    put(&mut g, FEET, 7, 3);
    for _ in 0..20 {
        tick(&mut g);
    }
    assert!(!g.player.alive() && g.player.pos.distance(FEET) < 1e-6, "前提：尸体还在球上，在 {}", g.player.pos);
    assert_eq!(orbs(&g), [(7, 3)]);
    assert_eq!(xp(&g.player), (0, 0));
}

// experience-orbs / 捡经验球 / 两个玩家
#[test]
fn 两个玩家() {
    let mut g = game(GameMode::Survival);
    g.set_me(Me::new("甲", 1));
    let mut b = Someone::new(Me::new("乙", 2), GameMode::Survival);
    b.player = Player::new(FEET, GameMode::Survival);
    b.player.on_ground = true;
    b.spawned = true;
    let yi = g.join(b);
    put(&mut g, FEET, 7, 2);
    g.tick_all(&mut Flat, &mut [] as &mut [(u32, NoHost)]);
    for id in [PLAYER, yi] {
        let got = g.as_player(id, |g| xp(&g.player)).expect("应在场");
        assert_eq!(got, (1, 7), "玩家 {id}");
    }
    assert!(orbs(&g).is_empty(), "{:?}", orbs(&g));
}

// experience-orbs / 捡经验球 / 需求本身：碰撞箱水平放大 1、竖直放大 0.5 以外的捡不起来
#[test]
fn 范围外的不捡() {
    // 玩家碰撞箱宽 0.6、高 1.8，球 0.5：水平中心差 1.55 以内、球底在 66.3 以下才碰得到
    for (inside, outside) in [(FEET + DVec3::X * 1.4, FEET + DVec3::X * 1.8), (FEET + DVec3::Y * 2.1, FEET + DVec3::Y * 2.6)] {
        let mut g = game(GameMode::Survival);
        put(&mut g, inside, 7, 1);
        tick(&mut g);
        assert_eq!((g.player.xp.total, orbs(&g)), (7, vec![]), "对照：{inside} 在范围里");

        let mut g = game(GameMode::Survival);
        put(&mut g, outside, 7, 1);
        tick(&mut g);
        assert_eq!(g.player.pos, FEET, "前提：玩家没动");
        let o = g.lv.orbs.first().expect("球应还在");
        assert!((o.pos.x - FEET.x).abs() > 1.55 || o.pos.y > 66.3, "前提：走完这一刻球还在范围外，在 {}", o.pos);
        assert_eq!((g.player.xp.total, orbs(&g)), (0, vec![(7, 1)]), "{outside}");
    }
}

// experience-orbs / 捡经验球 / 需求本身：一次只碰一个球
#[test]
fn 两个球一次只捡一个() {
    let mut g = game(GameMode::Survival);
    put(&mut g, FEET, 7, 1);
    put(&mut g, FEET, 3, 1);
    assert_eq!(orbs(&g), [(3, 1), (7, 1)], "前提：两个球没有并起来");
    tick(&mut g);
    let left = orbs(&g);
    assert_eq!(left.len(), 1, "只捡走一个：{left:?}");
    assert_eq!(g.player.xp.total, 10 - left[0].0);
    tick(&mut g);
    assert_eq!(orbs(&g), left, "冷却里");
    tick(&mut g);
    assert_eq!((g.player.xp.total, orbs(&g)), (10, vec![]));
}

// ---------------- 经验修补 ----------------

// experience-orbs / 经验修补 / 全用来修
#[test]
fn 全用来修() {
    let (mut g, _dir) = mending_game("all");
    give_sword(&mut g, 100);
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert!(orbs(&g).is_empty(), "前提：捡了");
    assert_eq!(damage(&g, 0), 86);
    assert_eq!(xp(&g.player), (0, 0));
}

// experience-orbs / 经验修补 / 修满了剩下的给玩家
#[test]
fn 修满了剩下的给玩家() {
    let (mut g, _dir) = mending_game("rest");
    give_sword(&mut g, 5);
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert!(orbs(&g).is_empty(), "前提：捡了");
    assert_eq!(damage(&g, 0), 0);
    assert_eq!(g.player.xp.total, 5);
}

// experience-orbs / 经验修补 / 没有要修的（剑没掉耐久）
#[test]
fn 剑没掉耐久() {
    let (mut g, _dir) = mending_game("whole");
    give_sword(&mut g, 0);
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert_eq!(damage(&g, 0), 0);
    assert_eq!(g.player.xp.total, 7);
}

// experience-orbs / 经验修补 / 没有要修的（掉了耐久的剑在背包里没拿着）
#[test]
fn 背包里的不修() {
    let (mut g, _dir) = mending_game("bag");
    give_sword(&mut g, 100);
    g.inv.items[10] = g.inv.items[0].take();
    assert!(g.inv.items[0].is_none() && g.inv.offhand.is_none(), "前提：两只手是空的");
    let before: Option<Stack> = g.inv.items[10].clone();
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert_eq!(g.player.xp.total, 7);
    assert_eq!(g.inv.items[10], before);
}

// ---------------- 模组改经验 ----------------

// experience-orbs / 模组改经验 / 取消捡
#[test]
fn 取消捡() {
    let mut g = hooked(|r| r.on::<PickupXp>(Prio::Normal, |ev, _| ev.cancel = true));
    put(&mut g, FEET, 7, 3);
    for _ in 0..10 {
        tick(&mut g);
    }
    assert_eq!(orbs(&g), [(7, 3)]);
    assert_eq!(xp(&g.player), (0, 0));
}

fn double(r: &mut Registrar) {
    r.on::<XpChange>(Prio::Normal, |ev, _| ev.amount *= 2);
}

// experience-orbs / 模组改经验 / 改数量
#[test]
fn 改数量() {
    let mut g = hooked(double);
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert!(orbs(&g).is_empty(), "前提：捡了");
    assert_eq!(g.player.xp.total, 14);
}

// experience-orbs / 模组改经验 / 改数量（design D4：`/experience` 也走 `XpChange`）
#[test]
fn 命令给的也改数量() {
    let mut g = hooked(double);
    let o = g.execute("experience add @s 7", PermissionLevel::Gamemasters, &mut Flat);
    assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{:?} {:?}", o.error, o.results);
    assert_eq!(g.player.xp.total, 14);
}

#[test]
fn 命令改别人的经验时奖励给目标() {
    let mut g = hooked(|r| r.on::<XpChange>(Prio::Normal, |_, ctx| {
        ctx.cmd(sim::hooks::Cmd::Give(Stack::named("diamond", 1).unwrap()));
    }));
    g.set_me(Me::new("Alice", 1));
    let mut b = Someone::new(Me::new("Bob", 2), GameMode::Survival);
    b.player = Player::new(FEET, GameMode::Survival);
    b.spawned = true;
    b.inv = Default::default();
    let bob = g.join(b);
    let o = g.execute("experience add Bob 7", PermissionLevel::Gamemasters, &mut Flat);
    assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{:?} {:?}", o.error, o.results);
    g.tick_all(&mut Flat, &mut [] as &mut [(u32, NoHost)]);
    let got = |g: &mut Game| {
        let diamonds = g.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| i32::from(s.count)).sum::<i32>();
        (g.player.xp.total, diamonds)
    };
    assert_eq!(got(&mut g), (0, 0));
    assert_eq!(g.as_player(bob, got), Some((7, 1)));
}

#[test]
fn 独自捡球立刻离线时奖励跟人走() {
    let mut g = hooked(|r| r.on::<PickupXp>(Prio::Normal, |_, ctx| {
        ctx.cmd(sim::hooks::Cmd::Give(Stack::named("diamond", 1).unwrap()));
    }));
    g.set_me(Me::new("Alice", 1));
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    let id = g.id;
    let gone = g.leave(id).unwrap();
    assert_eq!(gone.player.xp.total, 7);
    assert_eq!(gone.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| i32::from(s.count)).sum::<i32>(), 1);
    let mut b = Someone::new(Me::new("Bob", 2), GameMode::Survival);
    b.player = Player::new(FEET, GameMode::Survival);
    b.spawned = true;
    b.inv = Default::default();
    assert_eq!(g.join(b), id);
    tick(&mut g);
    assert!(!g.inv.items.iter().flatten().any(|s| s.name() == "diamond"));
}

#[test]
fn 停刻时模组击杀按动手人的装备和最新规则结算() {
    use sim::hooks::Cmd;
    for drops in [true, false] {
        let mut g = game(GameMode::Survival);
        g.set_me(Me::new("Alice", 1));
        let mut b = Someone::new(Me::new("Bob", 2), GameMode::Survival);
        b.player = Player::new(FEET, GameMode::Survival);
        b.spawned = true;
        b.inv = Default::default();
        b.inv.items[0] = Stack::named("iron_sword", 1);
        let bob = g.join(b);
        let frozen = g.execute("tick freeze", PermissionLevel::Admins, &mut Flat);
        assert!(frozen.error.is_none(), "{:?}", frozen.error);
        let mob = g.mobs.spawn(Kind::Cow, FEET + DVec3::X * 5.0, false, false);
        g.mobs.world.drops = !drops;
        g.mobs.gear.remove(&bob);
        assert!(g.lv.game_rules.set(Rule::MOB_DROPS, i32::from(drops)));
        let kill = Cmd::edit_mobs(move |cx| {
            assert_eq!(cx.id, bob);
            assert_eq!(cx.mobs.world.drops, drops);
            assert_eq!(cx.mobs.gear[&bob][0].as_ref().unwrap().name(), "iron_sword");
            let i = cx.mobs.find(mob).unwrap();
            assert!(cx.mobs.hurt(&*cx.edits, i, 99999.0, cx.id, None, 0.0));
        });
        g.lv.asks.push(Cmd::To(bob, Box::new(kill)));
        g.tick_all(&mut Flat, &mut [] as &mut [(u32, NoHost)]);
        assert!(!g.lv.tick.runs());
        assert!(!g.mobs.get(mob).unwrap().alive());
        g.settle_pending_xp(&Flat);
        let n = g.lv.orbs.iter().map(|o| o.count * o.value).sum::<i32>();
        assert!(if drops { (1..=3).contains(&n) } else { n == 0 }, "掉落 {drops}，给了 {n}");
    }
}

#[test]
fn 单人死亡当刻离线不把奖励留给下一人() {
    for extra in [false, true] {
        let mut g = hooked(|r| r.on::<LivingExperienceDrop>(Prio::Normal, |_, ctx| {
            ctx.cmd(sim::hooks::Cmd::Give(Stack::named("diamond", 1).unwrap()));
        }));
        g.set_me(Me::new("Alice", 1));
        g.player.hurt(sim::vitals::Cause::Cactus, 1000.0);
        assert!(!g.player.alive());
        if extra {
            g.world_only_tick(&mut Flat);
        } else {
            tick(&mut g);
        }
        let id = g.id;
        let gone = g.leave(id).unwrap();
        assert!(gone.inv.death_dropped);
        assert_eq!(gone.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| i32::from(s.count)).sum::<i32>(), 1);
        let mut b = Someone::new(Me::new("Bob", 2), GameMode::Survival);
        b.player = Player::new(FEET, GameMode::Survival);
        b.spawned = true;
        b.inv = Default::default();
        assert_eq!(g.join(b), id);
        tick(&mut g);
        assert!(!g.inv.items.iter().flatten().any(|s| s.name() == "diamond"));
    }
}

#[test]
fn 世界额外一刻的死亡奖励只归死者() {
    let mut g = hooked(|r| r.on::<LivingExperienceDrop>(Prio::Normal, |_, ctx| {
        ctx.cmd(sim::hooks::Cmd::Give(Stack::named("diamond", 1).unwrap()));
    }));
    g.set_me(Me::new("Alice", 1));
    let mut b = Someone::new(Me::new("Bob", 2), GameMode::Survival);
    b.player = Player::new(FEET, GameMode::Survival);
    b.player.hurt(sim::vitals::Cause::Cactus, 1000.0);
    assert!(!b.player.alive());
    b.spawned = true;
    b.inv = Default::default();
    let bob = g.join(b);
    g.world_only_tick(&mut Flat);
    let got = |g: &mut Game| g.inv.items.iter().flatten().filter(|s| s.name() == "diamond").map(|s| i32::from(s.count)).sum::<i32>();
    assert_eq!(g.as_player(bob, got), Some(1));
    g.tick_all(&mut Flat, &mut [] as &mut [(u32, NoHost)]);
    assert_eq!(got(&mut g), 0);
    assert_eq!(g.as_player(bob, got), Some(1));
}

#[test]
fn 生命值为零还没结算死亡时不捡球() {
    let mut g = game(GameMode::Survival);
    g.player.vitals.health = 0.0;
    assert!(g.player.alive());
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert_eq!(orbs(&g), [(7, 1)]);
    assert_eq!(g.lv.orbs[0].following, None);
    assert_eq!(xp(&g.player), (0, 0));
}

// experience-orbs / 模组改经验 / 需求本身：`LevelChange` 能取消
#[test]
fn 取消升级() {
    let mut plain = game(GameMode::Survival);
    put(&mut plain, FEET, 7, 1);
    tick(&mut plain);
    assert_eq!(xp(&plain.player), (1, 7), "对照：没人取消时 7 点升 1 级");

    let mut g = hooked(|r| r.on::<LevelChange>(Prio::Normal, |ev, _| ev.cancel = true));
    put(&mut g, FEET, 7, 1);
    tick(&mut g);
    assert!(orbs(&g).is_empty(), "前提：捡了");
    assert_eq!(g.player.xp.level, 0);
}

/// 玩家空手打死面前的一头牛，走一刻：(掉的经验, 掉没掉牛肉)。
fn kill_cow(mut g: Game) -> (i32, bool) {
    let id = g.mobs.spawn(Kind::Cow, FEET + DVec3::Z * 1.5, false, false);
    let m = g.mobs.get_mut(id).expect("刚放的牛");
    (m.health, m.on_ground) = (0.1, true);
    assert!(g.lv.orbs.is_empty() && g.drops.list.is_empty(), "前提");
    g.act(Action::Attack { entity: Pointed::Mob(id) }, &mut Flat);
    // 站远，免得把球和肉捡走
    g.player.pos = FEET + DVec3::X * 30.0;
    tick(&mut g);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "前提：打死了");
    assert_eq!(g.player.xp.total, 0, "前提：球没被捡走");
    let beef = g.drops.list.iter().any(|d| d.stack.name() == "beef");
    (g.lv.orbs.iter().map(|o| o.value * o.count).sum(), beef)
}

/// 生物的事件也要换上同一条总线。
fn mob_hooked(init: fn(&mut Registrar)) -> Game {
    let mut g = hooked(init);
    let hooks = g.lv.hooks.clone();
    g.mobs.set_hooks(hooks);
    g
}

// experience-orbs / 模组改经验 / 改掉落
#[test]
fn 取消牛的经验肉照掉() {
    let (n, beef) = kill_cow(game(GameMode::Survival));
    assert!((1..=3).contains(&n) && beef, "对照：没有模组时给经验、掉肉：{n} {beef}");

    let g = mob_hooked(|r| r.on::<LivingExperienceDrop>(Prio::Normal, |ev, _| ev.cancel = true));
    assert_eq!(kill_cow(g), (0, true));
}

// experience-orbs / 模组改经验 / 改掉落（需求里写的：`LivingExperienceDrop` 里改点数）
#[test]
fn 改牛的经验() {
    let g = mob_hooked(|r| {
        r.on::<LivingExperienceDrop>(Prio::Normal, |ev, _| {
            assert!(ev.attacking_player.is_some() && (1..=3).contains(&ev.original), "{:?} {}", ev.attacking_player, ev.original);
            ev.amount = 50;
        })
    });
    assert_eq!(kill_cow(g), (50, true));
}

// ---------------- 繁殖给经验 ----------------

/// 喂两头挨着的牛、玩家走远，走到小牛出生的那一刻：那一刻末的球 (点数, 个数)。
fn breed(mob_drops: bool) -> Vec<(i32, i32)> {
    let mut g = game(GameMode::Survival);
    assert!(g.lv.game_rules.set(Rule::MOB_DROPS, mob_drops as i32));
    g.inv.items[0] = Stack::named("wheat", 2);
    assert_eq!(g.inv.selected, 0, "前提：手上是 0 号格");
    let cows = [FEET + DVec3::new(-0.6, 0.0, 2.0), FEET + DVec3::new(0.6, 0.0, 2.0)].map(|at| {
        let id = g.mobs.spawn(Kind::Cow, at, false, false);
        g.mobs.get_mut(id).expect("刚放的牛").on_ground = true;
        id
    });
    for id in cows {
        let location = g.mobs.get(id).expect("牛还在").pos;
        g.act(Action::Interact { entity: Pointed::Mob(id), location }, &mut Flat);
        assert!(g.mobs.get(id).is_some_and(|m| m.love > 0), "前提：喂上了");
    }
    assert!(g.inv.items[0].is_none() && g.lv.orbs.is_empty(), "前提：两个麦子都用掉了，还没有球");
    g.player.pos = FEET + DVec3::X * 30.0;
    for _ in 0..600 {
        tick(&mut g);
        if g.mobs.list.len() > 2 {
            assert!(g.mobs.list.iter().any(|m| m.baby()), "生的是小牛");
            assert_eq!(g.player.xp.total, 0, "前提：球没被捡走");
            return orbs(&g);
        }
        assert!(g.lv.orbs.is_empty(), "生下来以前没有球");
    }
    panic!("600 刻没有生下小牛");
}

// experience-orbs / 繁殖给经验 / 喂牛
#[test]
fn 喂牛给一个球() {
    for _ in 0..5 {
        let got = breed(true);
        let [(value, count)] = got[..] else { panic!("应正好一个球：{got:?}") };
        assert!(count == 1 && (1..=7).contains(&value), "{got:?}");
    }
}

// experience-orbs / 繁殖给经验 / 喂牛（`mob_drops` 关着）
#[test]
fn 规则关着繁殖不给() {
    assert_eq!(breed(false), []);
}

// ---------------- 玩家的 TNT ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Changing(HashMap<[i32; 3], BlockId>);

impl Blocks for Changing {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Changing {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// TNT 在 (3, 64, 0)、红石矿紧挨着。`by_player`：拿打火石右键点 TNT 顶面；否则直接 `prime`（没有主人）。
/// 走到爆炸的那一刻为止，返回那一刻末的经验球点数。
fn blow_up_redstone(by_player: bool) -> i32 {
    let mut g = game(GameMode::Survival);
    let mut w = Changing::default();
    let (tnt, ore) = (IVec3::new(3, 64, 0), IVec3::new(4, 64, 0));
    let tnt_id = world::id_of("tnt").expect("有 TNT");
    let ore_id = world::id_of("redstone_ore").expect("有红石矿");
    w.apply(&[(tnt.to_array(), tnt_id), (ore.to_array(), ore_id)]);
    assert!(g.lv.tnt.is_empty() && g.lv.orbs.is_empty(), "前提");
    if by_player {
        g.inv.items[0] = Stack::named("flint_and_steel", 1);
        assert_eq!(g.inv.selected, 0, "前提：手上是 0 号格");
        let hit = BlockHit { pos: tnt, normal: IVec3::Y, point: tnt.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        g.act(Action::UseItemOn { hit }, &mut w);
    } else {
        assert!(game::access::edit(&mut w, &mut g.lv, |e| e.prime(tnt, tnt_id, 80)), "前提：点着了");
        w.apply(&[(tnt.to_array(), AIR)]);
    }
    assert_eq!(g.lv.tnt.len(), 1, "前提：有一个点着的 TNT");
    assert_eq!(w.block(tnt.x, tnt.y, tnt.z), AIR, "前提：TNT 方块没了");
    // 玩家走远，免得炸死、也免得把球捡走
    g.player.pos = DVec3::new(20.5, 64.0, 0.5);
    for _ in 0..100 {
        g.tick(&mut w, &mut NoHost::default());
        if g.lv.tnt.is_empty() {
            break;
        }
    }
    assert!(g.lv.tnt.is_empty(), "前提：炸了");
    assert_eq!(w.block(ore.x, ore.y, ore.z), AIR, "前提：红石矿炸掉了");
    assert_eq!(g.player.xp.total, 0, "前提：球还没被捡走");
    g.lv.orbs.iter().map(|o| o.value * o.count).sum()
}

// experience-orbs / 挖方块给经验 / 玩家的 TNT
#[test]
fn 玩家点燃的TNT给经验() {
    let n = blow_up_redstone(true);
    assert!((1..=5).contains(&n), "一块红石矿 1 到 5 点：{n}");
}

// experience-orbs / 挖方块给经验 / 不给的（没有主人的 TNT 炸）
#[test]
fn 没有主人的TNT不给经验() {
    assert_eq!(blow_up_redstone(false), 0);
}

#[test]
fn 玩家离开后点着的炸药不再归他() {
    let mut g = game(GameMode::Survival);
    let mut w = Changing::default();
    let p = IVec3::new(3, 64, 0);
    let id = world::id_of("tnt").unwrap();
    w.apply(&[(p.to_array(), id)]);
    assert!(game::access::edit(&mut w, &mut g.lv, |e| e.prime_by(p, id, 80, PLAYER)));
    assert_eq!(g.lv.tnt[0].by, PLAYER);
    g.lv.forget(PLAYER);
    assert_eq!(g.lv.tnt[0].by, 0);
}

#[test]
fn 玩家点燃的炸药炸死牛给经验() {
    let mut g = game(GameMode::Survival);
    let mut w = Changing::default();
    let at = FEET + DVec3::X * 12.0;
    let id = g.mobs.spawn(Kind::Cow, at, false, false);
    g.mobs.get_mut(id).unwrap().health = 0.5;
    assert!(game::access::edit(&mut w, &mut g.lv, |e| e.prime_by(at.floor().as_ivec3(), world::id_of("tnt").unwrap(), 1, PLAYER)));
    g.tick(&mut w, &mut NoHost::default());
    assert!(!g.mobs.get(id).unwrap().alive());
    assert!((1..=3).contains(&given(&g)));
}

#[test]
fn 生物补刀不覆盖玩家功劳() {
    let mut g = game(GameMode::Survival);
    let at = FEET + DVec3::X * 12.0;
    let id = g.mobs.spawn(Kind::Cow, at, false, false);
    let other = g.mobs.spawn(Kind::Wolf, at + DVec3::Z, false, false);
    let i = g.mobs.find(id).unwrap();
    let view = game::access::Sight(&Flat);
    assert!(g.mobs.hurt_from(&view, i, 1.0, sim::vitals::Cause::PlayerAttack, PLAYER, None, 0.0));
    for _ in 0..11 {
        tick(&mut g);
    }
    let i = g.mobs.find(id).unwrap();
    assert!(g.mobs.hurt_from(&view, i, 50.0, sim::vitals::Cause::Mob(Kind::Wolf), other, None, 0.0));
    assert!(!g.mobs.get(id).unwrap().alive());
    tick(&mut g);
    assert!((1..=3).contains(&given(&g)));
}

// ---------------- 熔炉给经验 ----------------

use game::PlayerAct;
use game::menu::{ContainerInput, SlotRef};
use sim::item::Slot;
use sim::level::{BlockEntity, kind, slot_count};
use sim::uses::Menu;

/// 熔炉在哪；漏斗在它正下方。
const AT: IVec3 = IVec3::new(0, 64, 2);
const UNDER: IVec3 = IVec3::new(0, 63, 2);
const IRON: &str = "minecraft:iron_ingot_from_smelting_raw_iron";
const DYE: &str = "minecraft:green_dye";

/// 在 `at` 放下 `block`，里面前几格装上 `items`。
fn place(g: &mut Game, w: &mut Changing, at: IVec3, block: &str, items: Vec<Slot>) {
    let id = world::id_of(block).expect("应有这个方块");
    w.apply(&[(at.to_array(), id)]);
    let mut v = items;
    v.resize(slot_count(id), None);
    g.lv.restore(at, kind(id), BlockEntity { items: v, ..Default::default() });
}

fn run_ticks(g: &mut Game, w: &mut Changing, n: usize) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
    }
}

/// 生存模式的玩家和一个装好原料、燃料的熔炉，走 `ticks` 刻。`hopper`：下面接一个漏斗。
fn smelt(raw: u8, coal: u8, hopper: bool, ticks: usize) -> (Game, Changing) {
    let mut g = game(GameMode::Survival);
    g.open_own();
    let mut w = Changing::default();
    if hopper {
        place(&mut g, &mut w, UNDER, "hopper", vec![]);
    }
    place(&mut g, &mut w, AT, "furnace", vec![Stack::named("raw_iron", raw), Stack::named("coal", coal), None]);
    run_ticks(&mut g, &mut w, ticks);
    (g, w)
}

fn open_furnace(g: &mut Game, w: &mut Changing) {
    let id = w.block(AT.x, AT.y, AT.z);
    g.open_menu(Menu::Furnace(AT), id, w);
}

/// 在开着的熔炉界面里点 `r` 这一格。
fn click(g: &mut Game, w: &mut Changing, r: SlotRef, button_num: u8, input: ContainerInput) {
    let slot_num = g.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("容器里应有 {r:?}")) as i16;
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num, input }, w);
}

fn furnace_slot(g: &Game, i: usize) -> Option<(&str, u8)> {
    g.lv.entities[&AT].items[i].as_ref().map(|s| (s.name(), s.count))
}

/// 炉子记着的 (配方, 次数)，按配方排序。
fn record(g: &Game) -> Vec<(&str, i32)> {
    let mut v: Vec<_> = g.lv.entities[&AT].used.iter().map(|(n, c)| (n.as_str(), *c)).collect();
    v.sort();
    v
}

/// 到现在一共给出的经验：已经进了玩家的加上还在球里的（球可能出生在玩家身上、走一刻就被捡走，两处都要算）。
fn given(g: &Game) -> i32 {
    g.player.xp.total + g.lv.orbs.iter().map(|o| o.value * o.count).sum::<i32>()
}

/// experience-orbs / 熔炉给经验 / 拿成品
#[test]
fn 拿成品() {
    let (mut g, mut w) = smelt(10, 2, false, 2100);
    assert_eq!(furnace_slot(&g, 2), Some(("iron_ingot", 10)), "前提：烧好了 10 个");
    assert_eq!(record(&g), [(IRON, 10)]);
    assert_eq!(given(&g), 0, "拿之前不给");
    assert!(!g.cmd.engine.knows_recipe(IRON), "前提：还没学会");

    open_furnace(&mut g, &mut w);
    click(&mut g, &mut w, SlotRef::Box(2), 0, ContainerInput::Pickup);
    assert_eq!(g.inv.carried, Stack::named("iron_ingot", 10), "前提：拿走了");
    assert_eq!(given(&g), 7);
    assert_eq!(record(&g), [], "给过就清空");
    run_ticks(&mut g, &mut w, 1);
    assert!(g.cmd.engine.knows_recipe(IRON), "拿成品学会用过的配方");

    // 再放一块生铁烧好拿走（上一炉剩下的火还够）
    let before = given(&g);
    g.inv.carried = Stack::named("raw_iron", 1);
    click(&mut g, &mut w, SlotRef::Box(0), 0, ContainerInput::Pickup);
    run_ticks(&mut g, &mut w, 250);
    assert_eq!(furnace_slot(&g, 2), Some(("iron_ingot", 1)), "前提：又烧好 1 个");
    assert_eq!(given(&g), before, "拿之前不给");
    assert!(g.inv.carried.is_none(), "前提：鼠标空着");
    click(&mut g, &mut w, SlotRef::Box(2), 0, ContainerInput::Pickup);
    let got = given(&g) - before;
    assert!(got == 0 || got == 1, "0.7 点按几率进一：{got}");
    assert_eq!(record(&g), []);
}

/// experience-orbs / 熔炉给经验 / 拿成品（shift、数字键、丢出去各给一次并清空记录）
#[test]
fn 成品格的几种拿法都只给一次() {
    use ContainerInput::*;
    for (what, button, input) in [("shift", 0, QuickMove), ("数字键", 3, Swap), ("丢一个", 0, Throw), ("丢一叠", 1, Throw)] {
        let (mut g, mut w) = smelt(3, 1, false, 650);
        assert_eq!((furnace_slot(&g, 2), record(&g), given(&g)), (Some(("iron_ingot", 3)), vec![(IRON, 3)], 0), "{what}：前提");
        open_furnace(&mut g, &mut w);
        click(&mut g, &mut w, SlotRef::Box(2), button, input);
        assert_ne!(furnace_slot(&g, 2), Some(("iron_ingot", 3)), "{what}：前提：拿动了");
        let n = given(&g);
        assert!(n == 2 || n == 3, "{what}：3 × 0.7：{n}");
        assert_eq!(record(&g), [], "{what}");
        // 格里还有剩的也好、空了也好，再来一次不再给
        click(&mut g, &mut w, SlotRef::Box(2), button, input);
        assert_eq!(given(&g), n, "{what}：再拿一次");
    }
}

/// experience-orbs / 熔炉给经验 / 拿成品（需求本身：每条配方各按自己的经验算）
#[test]
fn 两条配方都给() {
    // 漏斗把铁锭抽走（记录留着），才烧得进另一种成品
    let (mut g, mut w) = smelt(3, 1, true, 700);
    assert_eq!((furnace_slot(&g, 2), record(&g)), (None, vec![(IRON, 3)]), "前提：铁锭抽走了");
    let o = g.execute("setblock 0 63 2 stone", PermissionLevel::Gamemasters, &mut w);
    assert!(o.error.is_none() && w.block(UNDER.x, UNDER.y, UNDER.z) == STONE, "前提：漏斗拆了：{:?}", o.error);

    open_furnace(&mut g, &mut w);
    g.inv.carried = Stack::named("cactus", 2);
    click(&mut g, &mut w, SlotRef::Box(0), 0, ContainerInput::Pickup);
    run_ticks(&mut g, &mut w, 450);
    assert_eq!(furnace_slot(&g, 2), Some(("green_dye", 2)), "前提：烧好了染料");
    assert_eq!(record(&g), [(DYE, 2), (IRON, 3)]);
    assert_eq!(given(&g), 0, "前提：还没给过");

    click(&mut g, &mut w, SlotRef::Box(2), 0, ContainerInput::Pickup);
    // 铁锭 3 × 0.7 给 2 或 3，染料 2 × 1.0 给 2
    let n = given(&g);
    assert!(n == 4 || n == 5, "{n}");
    assert_eq!(record(&g), []);
}

/// experience-orbs / 熔炉给经验 / 漏斗和拆掉
#[test]
fn 漏斗抽走不给拆掉时给() {
    let (mut g, mut w) = smelt(10, 2, true, 2200);
    assert_eq!(furnace_slot(&g, 2), None, "前提：成品抽光了");
    let taken: u32 = g.lv.entities[&UNDER].items.iter().flatten().filter(|s| s.name() == "iron_ingot").map(|s| s.count as u32).sum();
    assert_eq!(taken, 10, "前提：10 个都在漏斗里");
    assert_eq!((given(&g), g.lv.orbs.len()), (0, 0), "抽的时候没有经验球");
    assert_eq!(record(&g), [(IRON, 10)], "记着的留着");

    g.inv.items[0] = Stack::named("iron_pickaxe", 1);
    g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: AT, direction: IVec3::NEG_Z }, &mut w);
    for _ in 0..200 {
        if w.block(AT.x, AT.y, AT.z) == AIR {
            break;
        }
        if !g.hands_begin(&mut w) {
            g.hands_end(&mut w);
        }
    }
    assert_eq!(w.block(AT.x, AT.y, AT.z), AIR, "前提：熔炉挖掉了");
    assert_eq!(given(&g), 7);
    assert_eq!(g.player.xp.total, 0, "前提：还没捡");
    let center = AT.as_dvec3() + DVec3::splat(0.5);
    for o in &g.lv.orbs {
        assert!(o.pos.distance(center) < 1e-6, "球应出在方块中心：{}", o.pos);
    }
}
