//! 场景测试：死了重生以后经验还在不在（openspec 变更 commands-experience，specs/player-experience/spec.md「玩家的经验」）。
//! 照原版 26.3 `ServerPlayer.restoreFrom`、`transferInventoryXpAndScore`。
//! 只用权威 crate：命令用 `Game::execute`，走刻用 `Game::tick`。别的场景在 `crates/sim/tests/scenario/player_experience.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::{Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;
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

/// 生存的玩家站在 (0.5, 64, 0.5)；不自然生成生物。
struct Play(Game);

impl Play {
    fn new() -> Self {
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.time.speed = 1.0;
        g.time.paused = false;
        assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
        Play(g)
    }

    #[track_caller]
    fn ok(&mut self, line: &str) {
        let o = self.0.execute(line, PermissionLevel::Gamemasters, &mut Flat);
        assert!(o.error.is_none() && o.results.iter().any(|r| r.0), "{line}：{:?} {:?}", o.error, o.results);
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.0.tick(&mut Flat, &mut NoHost::default());
        }
    }

    /// 10 级、进度 13/27、总数和分数 173。
    fn ten_levels(&mut self) {
        // 0 到 9 级一共要 7 + 9 + … + 25 = 160 点
        self.ok("experience add @s 173");
        let x = &self.0.player.xp;
        assert_eq!((x.level, x.total, x.score), (10, 173, 173), "前提：10 级");
        assert!((x.progress - 13.0 / 27.0).abs() < 1e-5, "前提：{x:?}");
    }

    /// 死一次，重生，落地。
    fn die(&mut self) {
        self.ok("kill @s");
        assert!(!self.0.player.alive(), "前提：死了");
        assert_eq!(self.0.player.xp.score, 173, "重生以前分数还在，死亡界面要写");
        self.0.respawn();
        assert!(self.0.ready(&Flat) && self.0.player.alive(), "应已落地");
    }

    /// (等级, 进度的位, 总数, 分数)。
    fn xp(&self) -> (i32, u32, i32, i32) {
        let x = &self.0.player.xp;
        (x.level, x.progress.to_bits(), x.total, x.score)
    }
}

// ---------------- 场景 ----------------

// player-experience / 玩家的经验 / 重生
#[test]
fn 重生() {
    let mut p = Play::new();
    p.ten_levels();
    p.die();
    assert_eq!(p.xp(), (0, 0, 0, 0), "都清零");
    p.ticks(5);
    assert_eq!(p.xp(), (0, 0, 0, 0), "走了几刻以后");

    p.ok("gamerule keep_inventory true");
    p.ten_levels();
    let before = p.xp();
    p.die();
    assert_eq!(p.xp(), before, "keep_inventory 开着，四个数都留着");
    p.ticks(5);
    assert_eq!(p.xp(), before, "走了几刻以后");
}

// player-experience / 玩家的经验 / 重生（需求里写的：旁观时留着）
#[test]
fn 旁观者重生() {
    let mut p = Play::new();
    p.ten_levels();
    p.ok("gamemode spectator @s");
    assert!(!p.0.lv.game_rules.on(Rule::KEEP_INVENTORY), "前提：规则关着");
    let before = p.xp();
    p.die();
    assert_eq!(p.0.player.mode, GameMode::Spectator, "前提：还是旁观");
    assert_eq!(p.xp(), before);
}

// player-experience / 玩家的经验 / 重生、升级的声音
// 原版重生是换一个新的 ServerPlayer：`tickCount` 和 `lastLevelUpTime` 都从 0 开始，restoreFrom 只搬等级、进度、总数、分数。
#[test]
fn 重生后升级照样响() {
    let dings = |p: &mut Play| {
        p.0.player.sounds.clear();
        p.ok("experience add @s 5 levels");
        p.0.player.sounds.iter().filter(|s| s.0 == "entity.player.levelup").count()
    };
    let mut p = Play::new();
    p.ok("gamerule keep_inventory true");
    p.ten_levels();
    p.ticks(1000);
    assert_eq!(dings(&mut p), 1, "前提：死以前响过一次");
    p.die();
    p.ticks(150);
    assert!((101..=200).contains(&p.0.player.tick_count), "前提：新身体过了 {} 刻", p.0.player.tick_count);
    assert_eq!(dings(&mut p), 1, "重生 150 刻以后到 20 级");
}

// ---------------- 死亡掉经验 ----------------

/// 各经验球点数乘个数的总和。
fn dropped(p: &Play) -> i32 {
    p.0.lv.orbs.iter().map(|o| o.value * o.count).sum()
}

/// 设成 `levels` 级，从 40 格高摔死，走到死的那一刻。球应在死的地方。
fn fall_to_death(p: &mut Play, levels: i32) {
    p.ok(&format!("experience set @s {levels} levels"));
    assert_eq!(p.0.player.xp.level, levels, "前提");
    assert!(p.0.lv.orbs.is_empty() && p.0.player.alive(), "前提：活着，没有别的球");
    let at = DVec3::new(0.5, 104.0, 0.5);
    let body = &mut p.0.player;
    (body.pos, body.old_pos, body.delta, body.on_ground, body.fall_distance) = (at, at, DVec3::ZERO, false, 0.0);
    for _ in 0..200 {
        p.ticks(1);
        if !p.0.player.alive() {
            let died = p.0.player.pos;
            assert!(died.y < 65.0, "前提：摔在地上死的：{died}");
            for o in &p.0.lv.orbs {
                assert!(o.pos.distance(died) < 2.5, "球应在死的位置 {died}：{}", o.pos);
            }
            return;
        }
    }
    panic!("200 刻没有摔死");
}

/// 清掉地上的球，重生落地。
fn come_back(p: &mut Play) {
    p.0.lv.orbs.clear();
    p.0.respawn();
    assert!(p.0.ready(&Flat) && p.0.player.alive(), "应已落地");
}

// player-experience / 玩家死亡掉经验 / 按等级掉
#[test]
fn 按等级掉() {
    let mut p = Play::new();
    fall_to_death(&mut p, 10);
    assert_eq!(dropped(&p), 70);
    p.ticks(5);
    assert_eq!(dropped(&p), 70, "一次死亡只掉一次");
    come_back(&mut p);
    assert_eq!(p.0.player.xp.level, 0, "重生后");
    p.ticks(100);

    fall_to_death(&mut p, 30);
    assert_eq!(dropped(&p), 100);
    come_back(&mut p);
    assert_eq!(p.0.player.xp.level, 0, "重生后");
}

// player-experience / 玩家死亡掉经验 / 按等级掉（需求里写的：规则 `mob_drops` 关着照掉）
#[test]
fn 生物掉落关着照掉() {
    let mut p = Play::new();
    p.ok("gamerule mob_drops false");
    fall_to_death(&mut p, 10);
    assert_eq!(dropped(&p), 70);
}

// player-experience / 玩家死亡掉经验 / 不掉（`keep_inventory` 开着）
#[test]
fn 保留物品栏时不掉() {
    let mut p = Play::new();
    p.ok("gamerule keep_inventory true");
    fall_to_death(&mut p, 10);
    p.ticks(5);
    assert!(p.0.lv.orbs.is_empty(), "{:?}", p.0.lv.orbs);
}

// player-experience / 玩家死亡掉经验 / 不掉（0 级）
#[test]
fn 零级不掉() {
    let mut p = Play::new();
    assert!(!p.0.lv.game_rules.on(Rule::KEEP_INVENTORY), "前提：规则关着");
    fall_to_death(&mut p, 0);
    p.ticks(5);
    assert!(p.0.lv.orbs.is_empty(), "{:?}", p.0.lv.orbs);
}

// player-experience / 玩家死亡掉经验 / 不掉（需求里写的：旁观）
#[test]
fn 旁观时不掉() {
    let mut p = Play::new();
    p.ten_levels();
    p.ok("gamemode spectator @s");
    p.ok("kill @s");
    assert!(!p.0.player.alive(), "前提：死了");
    p.ticks(5);
    assert!(p.0.lv.orbs.is_empty(), "{:?}", p.0.lv.orbs);
}
