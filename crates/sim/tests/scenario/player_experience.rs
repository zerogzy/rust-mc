//! 场景测试：玩家的经验、`experience` 命令、进度的经验奖励、`xp` 和 `level` 准则（openspec 变更 commands-experience，
//! specs/player-experience、specs/advancements、specs/commands-scoreboard）。
//!
//! 用 `modtest::commandhost::CommandGame`：玩家 `Player` 站在 (0.5, 64, 0.5)，生存模式。文字不翻译，反馈是 `键(参数1, 参数2)`。
//! 语言键和参数的次序照原版 26.3 `server/commands/ExperienceCommand.java`，算法照 `world/entity/player/Player.java`、
//! `server/level/ServerPlayer.java`。
//! `CommandGame::tick` 不走玩家自己的刻（`tick_count`），要过几刻的地方用 `Game::walk`。
//! 重生在 `crates/game/tests/scenario/player_experience.rs`，存读和画面在 `crates/client/src/scenario_player_experience.rs`。

use glam::DVec3;
use modtest::commandhost::{CommandGame, text};
use sim::experience::Xp;
use sim::hooks::command::{PLAYER_NAME, PermissionLevel};
use sim::mob::Kind;
use sim::player::Keys;

// ---------------- 辅助 ----------------

const LEVEL_UP: &str = "entity.player.levelup";

fn xp(g: &CommandGame) -> &Xp {
    &g.host.game.player.xp
}

/// 直接设成这个等级、进度、总数。
fn set(g: &mut CommandGame, level: i32, progress: f32, total: i32) {
    let x = &mut g.host.game.player.xp;
    (x.level, x.progress, x.total) = (level, progress, total);
}

#[track_caller]
fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-6, "是 {got}，应是 {want}");
}

/// 执行一行，要成功，返回 `want`，反馈正好是 `said` 一条。
#[track_caller]
fn says(g: &mut CommandGame, line: &str, want: i32, said: &str) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, want)], "{line}");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), [said], "{line}");
}

/// 玩家站着过 `n` 刻。
fn wait(g: &mut CommandGame, n: u32) {
    g.host.game.walk(Keys::default(), n);
}

/// 取出升级的声音：(音量, 音高, 散开)。
fn dings(g: &mut CommandGame) -> Vec<(f32, f32, f32)> {
    std::mem::take(&mut g.host.game.player.sounds).into_iter().filter(|s| s.0 == LEVEL_UP).map(|s| (s.1, s.2, s.3)).collect()
}

/// 照 `Player.java` 1503～1562 行的式子另写一份，拿来逐步比较。
#[derive(Default)]
struct Java {
    level: i32,
    progress: f32,
    total: i32,
}

impl Java {
    fn needed(&self) -> i32 {
        if self.level >= 30 {
            112 + (self.level - 30) * 9
        } else if self.level >= 15 {
            37 + (self.level - 15) * 5
        } else {
            7 + self.level * 2
        }
    }

    fn levels(&mut self, amount: i32) {
        self.level += amount;
        if self.level < 0 {
            self.level = 0;
            self.progress = 0.0;
            self.total = 0;
        }
    }

    fn points(&mut self, i: i32) {
        self.progress += i as f32 / self.needed() as f32;
        self.total = (self.total + i).max(0);
        while self.progress < 0.0 {
            let remaining = self.progress * self.needed() as f32;
            if self.level > 0 {
                self.levels(-1);
                self.progress = 1.0 + remaining / self.needed() as f32;
            } else {
                self.levels(-1);
                self.progress = 0.0;
            }
        }
        while self.progress >= 1.0 {
            self.progress = (self.progress - 1.0) * self.needed() as f32;
            self.levels(1);
            self.progress /= self.needed() as f32;
        }
    }

    /// 加 `n` 点，引擎的也加，三个数要一样（进度按位）。
    #[track_caller]
    fn step(&mut self, g: &mut CommandGame, n: i32) {
        self.points(n);
        g.host.game.player.give_xp(n);
        let x = xp(g);
        assert_eq!((x.level, x.progress.to_bits(), x.total), (self.level, self.progress.to_bits(), self.total), "加 {n} 以后，引擎 {x:?}，原版进度 {}", self.progress);
    }
}

// ---------------- 玩家的经验 ----------------

// player-experience / 玩家的经验 / 加点数
#[test]
fn add_points() {
    let mut g = CommandGame::new();
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total, xp(&g).score), (0, 0.0, 0, 0), "前提：从 0 开始");
    g.host.game.player.give_xp(7);
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total), (1, 0.0, 7));
    g.host.game.player.give_xp(10);
    assert_eq!((xp(&g).level, xp(&g).total), (2, 17));
    near(xp(&g).progress, 1.0 / 11.0);
    assert_eq!(xp(&g).score, 17, "分数跟着加（increaseScore）");
}

// player-experience / 玩家的经验 / 减到上一级
#[test]
fn remove_points() {
    let mut g = CommandGame::new();
    set(&mut g, 2, 0.0, 16);
    g.host.game.player.give_xp(-5);
    assert_eq!((xp(&g).level, xp(&g).total), (1, 11));
    near(xp(&g).progress, 4.0 / 9.0);
    g.host.game.player.give_xp(-1000);
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total), (0, 0.0, 0));
}

// player-experience / 玩家的经验（需求里写的：升一级要的点数）
// 从 0 级一点一点加到 40 级，再一大把一大把地减、加，每一步都和照 Java 式子另写的一份一样
#[test]
fn same_as_java_step_by_step() {
    let mut g = CommandGame::new();
    let mut j = Java::default();
    let mut steps = 0;
    while j.level < 40 {
        j.step(&mut g, 1);
        steps += 1;
        assert!(steps < 5000, "加了 {steps} 点还没到 40 级");
    }
    // 0～14 级 315 点，15～29 级 1080 点，30～39 级 1525 点；单精度累加可能差一两点
    assert!((2915..=2925).contains(&steps), "用了 {steps} 点");
    for n in [-1, -300, 7, 1234, -999, 50, -1, 3, -2500, 100_000, -54_321, -1_000_000, 16, 1] {
        j.step(&mut g, n);
    }
}

// player-experience / 玩家的经验（需求里写的：照 giveExperienceLevels 增减）
#[test]
fn add_and_remove_levels() {
    let mut g = CommandGame::new();
    set(&mut g, 3, 0.25, 40);
    g.host.game.player.give_xp_levels(4);
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total, xp(&g).score), (7, 0.25, 40, 0), "只动等级");
    g.host.game.player.give_xp_levels(-2);
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total), (5, 0.25, 40));
    // IntMath.saturatedAdd：加不过头
    g.host.game.player.give_xp_levels(i32::MAX);
    assert_eq!((xp(&g).level, xp(&g).progress), (i32::MAX, 0.25));
    // 减到 0 以下全清
    g.host.game.player.give_xp_levels(i32::MIN);
    assert_eq!((xp(&g).level, xp(&g).progress, xp(&g).total), (0, 0.0, 0));
}

// player-experience / 玩家的经验 / 升级的声音
#[test]
fn level_up_sound() {
    let mut g = CommandGame::new();
    wait(&mut g, 200);
    set(&mut g, 4, 0.0, 0);
    dings(&mut g);

    g.host.game.player.give_xp_levels(1);
    let first = dings(&mut g);
    assert_eq!(first.len(), 1, "第一次：{first:?}");
    near(first[0].0, 0.125);
    assert_eq!((first[0].1, first[0].2), (1.0, 0.0), "音高是 1，不散开");

    wait(&mut g, 5);
    g.host.game.player.give_xp_levels(-1);
    g.host.game.player.give_xp_levels(1);
    assert_eq!(xp(&g).level, 5);
    assert_eq!(dings(&mut g), [], "才过 5 刻");

    wait(&mut g, 101);
    g.host.game.player.give_xp_levels(5);
    assert_eq!(xp(&g).level, 10);
    let third = dings(&mut g);
    assert_eq!(third.len(), 1, "第三次：{third:?}");
    near(third[0].0, 0.25);
}

// player-experience / 玩家的经验 / 升级的声音（`lastLevelUpTime < tickCount - 100`；5 的倍数才响；过了 30 级音量不再涨）
#[test]
fn level_up_sound_edges() {
    let mut g = CommandGame::new();
    // 进世界满 100 刻还不响，101 刻响
    wait(&mut g, 100);
    assert_eq!(g.host.game.player.tick_count, 100, "前提：过了 100 刻");
    g.host.game.player.give_xp_levels(5);
    assert_eq!(dings(&mut g), [], "第 100 刻");
    wait(&mut g, 1);
    g.host.game.player.give_xp_levels(5);
    assert_eq!(dings(&mut g).len(), 1, "第 101 刻");

    wait(&mut g, 101);
    g.host.game.player.give_xp_levels(1);
    g.host.game.player.give_xp_levels(-6);
    assert_eq!((xp(&g).level, dings(&mut g)), (5, vec![]), "11 级不响，减到 5 级也不响");

    set(&mut g, 34, 0.0, 0);
    g.host.game.player.give_xp_levels(1);
    let high = dings(&mut g);
    assert_eq!(high.len(), 1);
    near(high[0].0, 0.75);
}

// ---------------- experience 命令 ----------------

// player-experience / experience 命令 / 加和查（加，和查等级）
#[test]
fn command_add_and_query_levels() {
    let mut g = CommandGame::new();
    says(&mut g, "experience add @s 20", 1, "commands.experience.add.points.success.single(20, Player)");
    assert_eq!((xp(&g).level, xp(&g).total), (2, 20));
    says(&mut g, "xp add @s 3 levels", 1, "commands.experience.add.levels.success.single(3, Player)");
    assert_eq!(xp(&g).total, 20, "加等级不动总数");
    says(&mut g, "experience query @s levels", 5, "commands.experience.query.levels(Player, 5)");
}

// player-experience / experience 命令 / 加和查（查点数）
// 最后的 6 照 `ExperienceCommand.java` 的 `Mth.floor(progress * getXpNeededForNextLevel())` 手算：
// 加等级不动进度，5 级要 17 点，0.36363634 × 17 = 6.18。
#[test]
fn command_query_points() {
    let mut g = CommandGame::new();
    g.ok("experience add @s 20");
    // 2 级 4/11，单精度算出来是 0.36363634 × 11 = 3.9999998，去掉小数是 3
    says(&mut g, "experience query @s points", 3, "commands.experience.query.points(Player, 3)");
    g.ok("xp add @s 3 levels");
    says(&mut g, "experience query @s points", 6, "commands.experience.query.points(Player, 6)");
}

// player-experience / experience 命令 / 加和查（`xp` 是别名，单位写不写都行，减也用 add，四种写法都通）
#[test]
fn command_alias_and_units() {
    for name in ["experience", "xp"] {
        let mut g = CommandGame::new();
        says(&mut g, &format!("{name} add @s 7 points"), 1, "commands.experience.add.points.success.single(7, Player)");
        assert_eq!(g.ok(&format!("{name} query @s levels")), 1);
        says(&mut g, &format!("{name} set @s 5"), 1, "commands.experience.set.points.success.single(5, Player)");
        assert_eq!(g.ok(&format!("{name} query @s points")), 5);
        says(&mut g, &format!("{name} add @a -12"), 1, "commands.experience.add.points.success.single(-12, Player)");
        assert_eq!((xp(&g).level, xp(&g).total), (0, 0));
        // 要 2 级权限
        let o = g.run_as(PermissionLevel::Moderators, &format!("{name} add @s 1"));
        assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("command.unknown.command"));
    }
}

// player-experience / experience 命令 / 设
#[test]
fn command_set() {
    let mut g = CommandGame::new();
    says(&mut g, "experience set @s 10 levels", 1, "commands.experience.set.levels.success.single(10, Player)");
    says(&mut g, "experience set @s 26 points", 1, "commands.experience.set.points.success.single(26, Player)");
    near(xp(&g).progress, 26.0 / 27.0);
    assert_eq!(g.fail("experience set @s 27 points"), "commands.experience.set.points.invalid");
    near(xp(&g).progress, 26.0 / 27.0);
    assert_eq!((xp(&g).level, xp(&g).total, xp(&g).score), (10, 0, 0), "设不动总数和分数");
    // 设成一样的也算成功
    assert_eq!(g.ok("experience set @s 26 points"), 1);
    assert_eq!(g.ok("experience set @s 0 points"), 1);
    assert_eq!(xp(&g).progress, 0.0);
}

// player-experience / experience 命令 / 写错的
#[test]
fn command_malformed() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 3.5));
    for (line, key) in [
        ("experience set @s -1", "argument.integer.low"),
        ("experience set @s -1 levels", "argument.integer.low"),
        ("experience query @s nosuch", "command.unknown.argument"),
        ("experience query @s", "command.unknown.command"),
        ("experience add @s 1 nosuch", "command.unknown.argument"),
        ("experience add @e[type=pig] 1", "argument.player.entities"),
    ] {
        let o = g.run(line);
        assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some(key), "{line}");
        assert!(o.results.is_empty() || o.results.iter().all(|r| !r.0), "{line}：{:?}", o.results);
    }
    assert!(xp(&g).is_empty(), "什么都没动");
}

// player-experience / experience 命令 / NBT
#[test]
fn nbt() {
    let mut g = CommandGame::new();
    set(&mut g, 10, 0.5, 173);
    g.host.game.player.xp.score = 201;
    assert_eq!(g.ok("data get entity @s XpLevel"), 10);
    assert_eq!(g.ok("data get entity @s XpP 100"), 50);
    assert_eq!(g.ok("data get entity @s XpTotal"), 173);
    assert_eq!(g.ok("data get entity @s Score"), 201);
}

// player-experience / experience 命令 / 按等级选
#[test]
fn select_by_level() {
    const IF_FAIL: &str = "commands.execute.conditional.fail";
    let mut g = CommandGame::new();
    for (name, min) in [("ten", 10), ("eleven", 11)] {
        g.write(
            &format!("data/t/predicate/{name}.json"),
            &format!(r#"{{"type":"minecraft:entity_properties","entity":"this","predicate":{{"minecraft:type_specific/player":{{"level":{{"min":{min}}}}}}}}}"#),
        );
    }
    g.reload();
    assert!(g.commands.failed().is_empty(), "前提：写得对：{:?}", g.commands.failed());
    assert_eq!(g.fail("execute if entity @a[level=10]"), IF_FAIL, "前提：0 级");
    assert_eq!(g.fail("execute if predicate t:ten"), IF_FAIL, "前提：0 级");

    set(&mut g, 10, 0.0, 160);
    assert_eq!(g.ok("execute if entity @a[level=10]"), 1);
    assert_eq!(g.fail("execute if entity @a[level=..9]"), IF_FAIL);
    assert_eq!(g.ok("execute if predicate t:ten"), 1);
    assert_eq!(g.fail("execute if predicate t:eleven"), IF_FAIL, "至少 11 级就不成立");
}

// ---------------- 经验奖励 ----------------

// advancements / 经验奖励 / 给经验
#[test]
fn advancement_reward() {
    let mut g = CommandGame::new();
    g.write("data/t/advancement/a.json", r#"{"criteria":{"x":{"trigger":"minecraft:impossible"}},"rewards":{"experience":20}}"#);
    g.reload();
    assert!(g.commands.failed().is_empty(), "前提：写得对：{:?}", g.commands.failed());
    g.tick(1);
    assert_eq!(xp(&g).total, 0, "前提：还没有经验");

    g.ok("advancement grant @s only t:a");
    assert_eq!((xp(&g).level, xp(&g).total, xp(&g).score), (2, 20, 20));
    near(xp(&g).progress, 4.0 / 11.0);
    assert_eq!(g.fail("advancement grant @s only t:a"), "commands.advancement.grant.one.to.one.failure");
    g.tick(3);
    assert_eq!((xp(&g).level, xp(&g).total), (2, 20), "不再给");
}

// ---------------- 经验的准则 ----------------

// commands-scoreboard / 经验的准则 / 跟着变
#[test]
fn criteria() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add x xp");
    g.ok("scoreboard objectives add l level");
    g.ok("experience add @s 17");
    g.tick(1);
    assert_eq!((g.score(PLAYER_NAME, "x"), g.score(PLAYER_NAME, "l")), (Some(17), Some(2)));
    // `xp` 是总数：只加等级时它不变
    g.ok("experience add @s 3 levels");
    g.tick(1);
    assert_eq!((g.score(PLAYER_NAME, "x"), g.score(PLAYER_NAME, "l")), (Some(17), Some(5)));
    g.ok("experience add @s -1000");
    g.tick(1);
    assert_eq!((g.score(PLAYER_NAME, "x"), g.score(PLAYER_NAME, "l")), (Some(0), Some(0)), "减了也跟着变");
}
