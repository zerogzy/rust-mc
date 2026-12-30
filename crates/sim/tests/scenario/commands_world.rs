//! 场景测试：原版命令里改世界、改玩家、输出的命令（openspec 变更 vanilla-commands，specs/commands-core/spec.md 的
//! 「改世界的命令」「改玩家的命令」「输出的命令」三条需求，一个场景一个测试）。钟的快慢、末地的钟、随机序列是
//! openspec 变更 commands-scoreboard 加的。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气；玩家在 (0.5, 64, 0.5)，生存模式，偏航 0，物品栏是空的。
//! 测试宿主不翻译文字：`translate` 得到 `键(参数1, 参数2)`。

use glam::DVec3;
use modtest::commandhost::CommandGame;
use modtest::stack;
use sim::commands::TitleCmd;
use sim::level::Event;
use sim::mob::Kind;
use sim::player::GameMode;
use sim::vitals::Effect;

// ---------------- 辅助 ----------------

/// 主栏里这种物品一共几个。
fn count(g: &CommandGame, name: &str) -> u32 {
    let id = stack(name, 1).id;
    g.host.items.iter().flatten().filter(|s| s.id == id).map(|s| s.count as u32).sum()
}

/// 活着的这种生物：(编号, 位置)。
fn alive(g: &CommandGame, kind: Kind) -> Vec<(u32, DVec3)> {
    g.host.game.mobs.list.iter().filter(|m| m.kind == kind && m.alive()).map(|m| (m.id, m.pos)).collect()
}

/// 5×5×5 的区域 (0,70,0)..(4,74,4) 的每一格，和它在不在外壳上。
fn cube() -> impl Iterator<Item = ([i32; 3], bool)> {
    (0..125).map(|i| {
        let p = [i % 5, i / 5 % 5, i / 25];
        ([p[0], 70 + p[1], p[2]], p.iter().any(|&v| v == 0 || v == 4))
    })
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

// ---------------- 改世界的命令 ----------------

/// 能力 commands-core / 需求「改世界的命令」/ 场景「setblock」
#[test]
fn setblock() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("setblock 0 70 0 oak_log[axis=x]"), 1);
    let log = g.block(0, 70, 0);
    assert!(g.is(0, 70, 0, "oak_log"));
    assert_eq!(world::blocks::reg().get(log, "axis"), Some("x"), "原木要是横着的");

    assert_eq!(g.fail("setblock 0 70 0 oak_log[axis=x]"), "commands.setblock.failed");
    assert_eq!(g.fail("setblock 0 70 0 stone keep"), "commands.setblock.failed");
    assert_eq!(g.block(0, 70, 0), log, "报错的两条不能动方块");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「fill 的几种方式」
#[test]
fn fill_modes() {
    let mut g = CommandGame::new();
    let hollow = g.ok("fill 0 70 0 4 74 4 stone hollow");
    for ([x, y, z], shell) in cube() {
        assert!(g.is(x, y, z, if shell { "stone" } else { "air" }), "hollow 以后 ({x}, {y}, {z}) 不对");
    }
    let replaced = g.ok("fill 0 70 0 4 74 4 glass replace stone");
    for ([x, y, z], shell) in cube() {
        assert!(g.is(x, y, z, if shell { "glass" } else { "air" }), "replace 以后 ({x}, {y}, {z}) 不对");
    }
    assert!(g.is(5, 70, 0, "air") && g.is(0, 75, 0, "air"), "区域外面不能动");

    assert_eq!(g.fail("fill 0 0 0 40 40 40 stone"), "commands.fill.toobig");
    assert_eq!((hollow, replaced), (98, 98), "两条 fill 的返回值");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「召唤和杀死」
#[test]
fn summon_and_kill() {
    let mut g = CommandGame::new();
    // 不该被杀的
    let pig = g.mob(Kind::Pig, DVec3::new(8.5, 64.0, 8.5));
    assert!(alive(&g, Kind::Cow).is_empty());

    g.ok("summon cow 3 64 3");
    let cows = alive(&g, Kind::Cow);
    assert_eq!(cows.len(), 1);
    assert_eq!(cows[0].1, DVec3::new(3.5, 64.0, 3.5));

    assert_eq!(g.ok("kill @e[type=cow]"), 1);
    assert!(alive(&g, Kind::Cow).is_empty(), "牛要死了");
    assert_eq!(alive(&g, Kind::Pig).iter().map(|m| m.0).collect::<Vec<_>>(), [pig], "猪还活着");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「时间」
#[test]
fn time() {
    let mut g = CommandGame::new();
    assert_eq!(g.host.game.lv.clock, 6000);
    g.ok("time set 13000");
    assert_eq!(g.host.game.lv.clock, 13000);
    g.ok("time set noon");
    assert_eq!(g.host.game.lv.clock, 30000, "走到下一个正午");
    g.ok("time add 1d");
    assert_eq!(g.host.game.lv.clock, 54000);
    assert_eq!(g.ok("time query time"), 54000);
    assert_eq!(g.host.game.lv.clock, 54000, "查询不改时刻");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「天气」
#[test]
fn weather() {
    let mut g = CommandGame::new();
    let now = |g: &CommandGame| (g.host.game.lv.weather.raining, g.host.game.lv.weather.thundering);
    assert_eq!(now(&g), (false, false));

    g.ok("weather thunder 10s");
    assert_eq!(now(&g), (true, true));
    let w = &g.host.game.lv.weather;
    assert_eq!((w.rain_time, w.thunder_time), (200, 200));

    g.ok("weather clear");
    assert_eq!(now(&g), (false, false));
    // 上一条剩下的 200 刻不能再把天气翻回去（原版的晴至少 12000 刻，ServerLevel.RAIN_DELAY）
    g.tick(250);
    assert_eq!(now(&g), (false, false), "晴了以后要一直晴着");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「随机数」
#[test]
fn random() {
    let mut g = CommandGame::new();
    let mut seen = [0u32; 3];
    for _ in 0..100 {
        let v = g.ok("random value 3..5");
        assert!((3..=5).contains(&v), "{v} 不在 3 到 5 之间");
        seen[(v - 3) as usize] += 1;
    }
    assert!(seen.iter().all(|&n| n > 0), "3、4、5 各出现 {seen:?} 次");
    assert_eq!(g.fail("random value 5..5"), "commands.random.error.range_too_small");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「停住和快慢」
#[test]
fn time_pause_and_rate() {
    let mut g = CommandGame::new();
    let clock = g.ok("time query time");
    let game = g.ok("time query gametime");
    assert_eq!(g.ok("time pause"), 1);
    g.tick(20);
    assert_eq!(g.ok("time query time"), clock, "停着，时刻不变");
    assert_eq!(g.host.game.lv.clock, clock as i64);
    assert_eq!(g.fail("time pause"), "commands.time.pause.already_paused");

    assert_eq!(g.ok("time resume"), 1);
    assert_eq!(g.fail("time resume"), "commands.time.pause.already_running");
    assert_eq!(g.feedback("time rate 0.5"), ["commands.time.rate(minecraft:overworld, 0.5)"]);
    g.tick(20);
    assert_eq!(g.ok("time query time"), clock + 10, "走得慢一半");
    assert_eq!(g.ok("time query gametime"), game + 40, "世界时间照走");
    assert_eq!(g.fail("time rate 0.5"), "commands.time.rate.already_same");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「停住和快慢」（停着、快慢随存档）
#[test]
fn time_pause_and_rate_saved() {
    let mut g = CommandGame::new();
    g.ok("time rate 3");
    g.ok("time pause");
    g.save_and_load();
    g.tick(10);
    assert_eq!(g.host.game.lv.clock, 6000, "读档以后还停着");
    g.ok("time resume");
    g.tick(10);
    assert_eq!(g.host.game.lv.clock, 6030, "读档以后还是三倍");
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「末地的钟」
#[test]
fn time_of_the_end() {
    let mut g = CommandGame::new();
    let overworld = g.host.game.lv.clock;
    assert_eq!(g.ok("time of minecraft:the_end set 100"), 100);
    assert_eq!(g.host.game.lv.clock, overworld, "主世界的时刻不变");
    assert_eq!(g.fail("time of minecraft:the_end set day"), "commands.time.no_time_marker_found");
    assert_eq!(g.fail("time of minecraft:nosuch pause"), "argument.resource.not_found");
    assert_eq!(g.ok("time of minecraft:the_end query time"), 100, "报错的不动钟");

    // 两个钟各停各的
    g.ok("time pause");
    g.tick(20);
    assert_eq!((g.ok("time query time"), g.ok("time of minecraft:the_end query time")), (overworld as i32, 120));
    g.ok("time resume");
    g.ok("time of minecraft:the_end pause");
    g.save_and_load();
    g.tick(20);
    assert_eq!((g.ok("time query time"), g.ok("time of minecraft:the_end query time")), (overworld as i32 + 20, 120));
    // 写明主世界的和不写一样
    assert_eq!(g.ok("time of minecraft:overworld query time"), overworld as i32 + 20);

    // 规则 advance_time 关着，两个都不走
    g.ok("time of minecraft:the_end resume");
    g.ok("gamerule advance_time false");
    g.tick(20);
    assert_eq!((g.ok("time query time"), g.ok("time of minecraft:the_end query time")), (overworld as i32 + 20, 120));
}

/// 官方 26.3 的 `RandomSequences` 抽出来的数（`tools/命令导出/随机序列.sh`）。
struct Drawn {
    seed: i64,
    name: &'static str,
    salt: i32,
    world_seed: bool,
    sequence_id: bool,
    /// `下限..上限`
    range: String,
    numbers: Vec<i32>,
}

fn drawn() -> Vec<Drawn> {
    let parse = |line: &'static str| {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 8, "一行该有 8 列：{line}");
        let numbers: Vec<i32> = f[7].split(' ').map(|n| n.parse().unwrap()).collect();
        assert_eq!(numbers.len(), 20, "一行该有 20 个数：{line}");
        Drawn {
            seed: f[0].parse().unwrap(),
            name: f[1],
            salt: f[2].parse().unwrap(),
            world_seed: f[3].parse().unwrap(),
            sequence_id: f[4].parse().unwrap(),
            range: format!("{}..{}", f[5], f[6]),
            numbers,
        }
    };
    let all: Vec<Drawn> = include_str!("../data/random_sequences.tsv").lines().map(parse).collect();
    // 规格点名的：种子 1 和 -7 各有两个以上的序列名，默认的和 `5 false true` 的，范围 1..100
    for seed in [1, -7] {
        for mode in [(0, true, true), (5, false, true)] {
            let n = all.iter().filter(|d| d.seed == seed && (d.salt, d.world_seed, d.sequence_id) == mode && d.range == "1..100").count();
            assert!(n >= 2, "种子 {seed}、{mode:?} 只有 {n} 个序列名");
        }
    }
    all
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「随机序列和原版一样」
#[test]
fn random_sequences_match_vanilla() {
    let mut g = CommandGame::new();
    for d in drawn() {
        g.host.game.lv.seed = d.seed as u64;
        let what = format!("种子 {}、{}、盐 {}、{} {}、{}", d.seed, d.name, d.salt, d.world_seed, d.sequence_id, d.range);
        let line = format!("random value {} {}", d.range, d.name);
        if (d.salt, d.world_seed, d.sequence_id) == (0, true, true) {
            // 默认的：忘掉全部序列，用到时再建
            g.run("random reset *");
        } else {
            assert_eq!(g.ok(&format!("random reset {} {} {} {}", d.name, d.salt, d.world_seed, d.sequence_id)), 1);
        }
        let mut got = Vec::new();
        for i in 0..20 {
            if i == 10 {
                // 中间存档再读，接着抽
                g.save_and_load();
            }
            got.push(g.ok(&line));
        }
        assert_eq!(got, d.numbers, "{what}");
    }
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「随机序列和原版一样」（`reset *` 换的默认：以后新建的序列都用它，也随存档）
#[test]
fn random_sequence_defaults_match_vanilla() {
    let mut g = CommandGame::new();
    for d in drawn() {
        g.host.game.lv.seed = d.seed as u64;
        // 先建几个，`reset *` 要全忘掉
        g.ok("random value 1..100 t:other");
        g.ok(&format!("random value 1..100 {}", d.name));
        assert_eq!(g.ok(&format!("random reset * {} {} {}", d.salt, d.world_seed, d.sequence_id)), 2, "返回去掉了几个");
        g.save_and_load();
        let got: Vec<i32> = (0..20).map(|_| g.ok(&format!("random value {} {}", d.range, d.name))).collect();
        assert_eq!(got, d.numbers, "种子 {}、{}、盐 {}、{} {}、{}", d.seed, d.name, d.salt, d.world_seed, d.sequence_id, d.range);
        g.ok("random reset *");
    }
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「随机序列和原版一样」（两个序列各走各的；`roll` 和 `value` 用同一个序列）
#[test]
fn random_sequences_are_independent() {
    let all = drawn();
    let row = |name: &str| all.iter().find(|d| d.seed == 1 && d.name == name && d.salt == 0 && d.range == "1..100").expect("没有这一行");
    let (a, b) = (row("minecraft:a"), row("demo:x"));
    let mut g = CommandGame::new();
    g.host.game.lv.seed = 1;
    for i in 0..20 {
        // 没写命名空间的是 minecraft
        let first = if i % 2 == 0 { g.ok("random value 1..100 a") } else { g.ok("random roll 1..100 minecraft:a") };
        assert_eq!((first, g.ok("random value 1..100 demo:x")), (a.numbers[i], b.numbers[i]), "第 {i} 次");
        // 没写序列的不动它们
        g.ok("random value 1..100");
    }
}

/// 能力 commands-core / 需求「改世界的命令」/ 场景「随机序列和原版一样」（design.md Migration Plan：旧存档的状态是一个数，丢掉重来）
#[test]
fn random_sequences_from_old_save() {
    let all = drawn();
    let d = all.iter().find(|d| d.seed == 1 && d.name == "minecraft:a" && d.salt == 0 && d.range == "1..100").expect("没有这一行");
    let mut g = CommandGame::new();
    g.host.game.lv.seed = 1;
    g.ok("random value 1..100 a");
    let mut saved = g.commands.save(&[], &[], 0);
    let state = &mut saved["random"]["states"]["minecraft:a"];
    assert!(state.is_array(), "前提：新存档存两个数，现在是 {state}");
    *state = 12345u64.into();
    g.commands.restore(&saved, &[], &[], 0);
    assert_eq!(g.ok("random value 1..100 a"), d.numbers[0]);
}

// ---------------- 改玩家的命令 ----------------

/// 能力 commands-core / 需求「改玩家的命令」/ 场景「给和清」
#[test]
fn give_and_clear() {
    let mut g = CommandGame::new();
    assert!(g.host.items.iter().all(|s| s.is_none()));
    g.ok("give @s stone 70");
    assert_eq!(count(&g, "stone"), 70);

    assert_eq!(g.ok("clear @s stone 0"), 70);
    assert_eq!(count(&g, "stone"), 70, "个数 0 只数不拿");

    g.ok("clear @s stone 10");
    assert_eq!(count(&g, "stone"), 60);

    assert_eq!(g.fail("clear @s dirt"), "clear.failed.single");
    assert_eq!(count(&g, "stone"), 60);
}

/// 能力 commands-core / 需求「改玩家的命令」/ 场景「相对传送和朝向」
#[test]
fn relative_teleport_and_facing() {
    let mut g = CommandGame::new();
    assert_eq!(g.host.game.player.pos, DVec3::new(0.5, 64.0, 0.5));
    g.ok("tp @s ~1 ~2 ~ 90 0");
    assert_eq!(g.host.game.player.pos, DVec3::new(1.5, 66.0, 0.5));
    assert_eq!(g.host.game.player.y_rot, 90.0);

    g.ok("tp @s ~ ~ ~ facing 100.5 66 0.5");
    let p = &g.host.game.player;
    assert_eq!(p.pos, DVec3::new(1.5, 66.0, 0.5), "只转头，不动");
    assert!(near(p.y_rot as f64, -90.0), "偏航是 {}", p.y_rot);
}

/// 能力 commands-core / 需求「改玩家的命令」/ 场景「传送生物」
#[test]
fn teleport_mob() {
    let mut g = CommandGame::new();
    let pig = g.mob(Kind::Pig, DVec3::new(9.5, 64.0, 5.5));
    // 选择器没选到的
    let cow = g.mob(Kind::Cow, DVec3::new(-6.5, 64.0, 3.5));
    g.ok("tp @e[type=pig] @s");
    assert_eq!(alive(&g, Kind::Pig), [(pig, DVec3::new(0.5, 64.0, 0.5))]);
    assert_eq!(alive(&g, Kind::Cow), [(cow, DVec3::new(-6.5, 64.0, 3.5))], "牛不动");
    assert_eq!(g.host.game.player.pos, DVec3::new(0.5, 64.0, 0.5), "玩家不动");
}

/// 能力 commands-core / 需求「改玩家的命令」/ 场景「效果」
#[test]
fn effects() {
    let mut g = CommandGame::new();
    g.ok("effect give @s speed 10 1 true");
    let v = &g.host.game.player.vitals;
    // 等级从 0 数：二级是 1
    assert_eq!(v.effects, [(Effect::Speed, 200, 1)]);
    assert!(!v.effect_flags(Effect::Speed).visible, "不冒粒子");

    g.ok("effect clear @s speed");
    assert!(g.host.game.player.vitals.effects.is_empty());
    assert_eq!(g.fail("effect clear @s speed"), "commands.effect.clear.specific.failed");
}

/// 能力 commands-core / 需求「改玩家的命令」/ 场景「模式」
#[test]
fn gamemode() {
    let mut g = CommandGame::new();
    assert_eq!(g.host.game.player.mode, GameMode::Survival);
    assert_eq!(g.ok("gamemode creative"), 1);
    assert_eq!(g.host.game.player.mode, GameMode::Creative);

    let again = g.run("gamemode creative");
    assert!(again.error.is_none(), "第二次不是报错：{:?}", again.error);
    assert_eq!(again.results.iter().map(|r| r.1).collect::<Vec<_>>(), [0]);
    assert_eq!(g.host.game.player.mode, GameMode::Creative);
}

// ---------------- 输出的命令 ----------------

/// 能力 commands-core / 需求「输出的命令」/ 场景「文字组件」
#[test]
fn text_components() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    g.ok("scoreboard players set @s t 5");
    g.ok(r#"data merge storage x:y {n:"z"}"#);
    assert!(g.host.chat.is_empty());

    let n = g.ok(r#"tellraw @s ["a",{text:"b",color:"red"},{score:{name:"@s",objective:"t"}},{nbt:"n",storage:"x:y"},{selector:"@s"}]"#);
    assert_eq!(n, 1);
    let lines: Vec<&str> = g.host.chat.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(lines, [r#"ab5"z"Player"#]);
}

/// `interpret` 走 `Codec.BOOL`（`NbtContents`）：不等于 0 就是真，取到的当文字组件用，不带引号
#[test]
fn interpret_takes_any_nonzero_number() {
    let mut g = CommandGame::new();
    g.ok(r#"data merge storage x:y {n:"z"}"#);
    for on in ["0", "1", "2", "0.5d"] {
        g.ok(&format!(r#"tellraw @s {{nbt:"n",storage:"x:y",interpret:{on}}}"#));
    }
    let lines: Vec<&str> = g.host.chat.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(lines, [r#""z""#, "z", "z", "z"]);
}

/// 能力 commands-core / 需求「输出的命令」/ 场景「say」
#[test]
fn say() {
    let mut g = CommandGame::new();
    g.ok("say hello @s");
    assert_eq!(g.host.chat.len(), 1, "只多一行：{:?}", g.host.chat);
    // 原版这一行是 `chat.type.announcement`（英文 `[%s] %s`）。测试宿主不翻译，走语言键时看到的是键和两个参数
    let line = g.host.chat[0].0.replace("chat.type.announcement(Player, hello Player)", "[Player] hello Player");
    assert_eq!(line, "[Player] hello Player");
}

/// 能力 commands-core / 需求「输出的命令」/ 场景「标题」
#[test]
fn titles() {
    let mut g = CommandGame::new();
    g.ok("title @s times 5 20 5");
    g.ok(r#"title @s subtitle "s""#);
    g.ok(r#"title @s title {text:"T"}"#);
    let shown = [TitleCmd::Times(5, 20, 5), TitleCmd::Subtitle("s".into(), None), TitleCmd::Title("T".into(), None)];
    assert_eq!(g.host.titles, shown);

    g.ok("title @s clear");
    assert_eq!(g.host.titles[3..], [TitleCmd::Clear]);
}

/// 能力 commands-core / 需求「输出的命令」/ 场景「声音和粒子」
#[test]
fn sound_and_particles() {
    /// 放出的 `block` 类（第 4 个类别）的声音：(名字, 位置, 音量, 音高)。引擎里原版声音的 `minecraft:` 可写可不写。
    fn sounds<'a>(events: &'a [Event]) -> Vec<(&'a str, DVec3, f32, f32)> {
        let f = |e: &'a Event| if let Event::Play { pos, name, volume, pitch, source: 4 } = e { Some((name.trim_start_matches("minecraft:"), *pos, *volume, *pitch)) } else { None };
        events.iter().filter_map(f).collect()
    }
    let mut g = CommandGame::new();
    g.events();

    g.ok("playsound minecraft:block.anvil.land block @s ~ ~ ~ 1 0.5");
    assert_eq!(sounds(&g.events()), [("block.anvil.land", DVec3::new(0.5, 64.0, 0.5), 1.0, 0.5)]);

    // 音量 1 能听到 16 格
    assert_eq!(g.fail("playsound minecraft:block.anvil.land block @s ~100 ~ ~"), "commands.playsound.failed");
    assert!(sounds(&g.events()).is_empty(), "听不到的不放");

    g.ok("particle flame ~ ~1 ~ 0.1 0.2 0.3 0.05 10");
    let puffs: Vec<_> = g.events().into_iter().filter_map(|e| if let Event::Particles(p) = e { Some(p) } else { None }).collect();
    assert_eq!(puffs.len(), 1, "{puffs:?}");
    let p = puffs[0];
    assert_eq!((p.particle.as_str(), p.count, p.pos), ("minecraft:flame", 10, DVec3::new(0.5, 65.0, 0.5)));
    assert!(near(p.dist.x, 0.1) && near(p.dist.y, 0.2) && near(p.dist.z, 0.3), "散布是 {}", p.dist);
    assert!(near(p.speed, 0.05), "速度是 {}", p.speed);
}
