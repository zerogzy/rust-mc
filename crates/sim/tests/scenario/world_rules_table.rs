//! 场景测试：游戏规则表、难度、默认游戏模式、刻速的状态和存档
//! （openspec 变更 commands-rules，`specs/commands-world-rules/spec.md`）。
//!
//! 只测不用命令、不用跑世界就能测的场景：规则表对原版导出的清单、存档写法和读回、
//! 抄给玩家和生物的那一份、`TickRate` 自己的状态机。命令和规则起的作用在别的场景测试里。
//!
//! 对照数据是 `data/gamerules.txt`（`tools/命令导出/gamerules.py` 从原版 26.3 源码导出），
//! 每行 `名字 类型 默认值 最小 最大 分类`，布尔的最小、最大写 `-`。

use glam::DVec3;
use serde_json::{Value, json};
use sim::gamerules::{self, DEFS, Difficulty, ForMobs, ForPlayer, GameRules, Kind, Rule};
use sim::level::Level;
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use sim::tickrate::TickRate;
use world::log::Capture;

/// 原版导出的清单。
const EXPORT: &str = include_str!("../../data/gamerules.txt");

/// 清单的一行。
#[derive(Debug)]
struct Row {
    id: &'static str,
    /// 布尔是 `None`，整数是（最小，最大）。
    range: Option<(i32, i32)>,
    /// 布尔是 0、1。
    default: i32,
}

/// 把清单解析出来；格式不对就失败，不悄悄跳过。
fn export() -> Vec<Row> {
    EXPORT
        .lines()
        .map(|line| {
            let f: Vec<&'static str> = line.split(' ').collect();
            assert_eq!(f.len(), 6, "清单这一行不是 6 列：{line}");
            match f[1] {
                "bool" => {
                    assert_eq!((f[3], f[4]), ("-", "-"), "布尔规则不该有范围：{line}");
                    let default = match f[2] {
                        "true" => 1,
                        "false" => 0,
                        other => panic!("布尔规则的默认值 {other} 读不懂：{line}"),
                    };
                    Row { id: f[0], range: None, default }
                }
                "int" => {
                    let n = |s: &str| s.parse::<i32>().unwrap_or_else(|_| panic!("整数 {s} 读不懂：{line}"));
                    Row { id: f[0], range: Some((n(f[3]), n(f[4]))), default: n(f[2]) }
                }
                other => panic!("规则的类型 {other} 读不懂：{line}"),
            }
        })
        .collect()
}

fn level() -> Level {
    Level::new(1)
}

/// 存档再读回：存出来的东西经过一遍文字（和存档文件一样），读进一个新世界。
fn reload(lv: &Level) -> Level {
    let text = serde_json::to_string(&gamerules::save(lv)).expect("存档写不成文字");
    let v: Value = serde_json::from_str(&text).expect("存档的文字读不回来");
    let mut back = level();
    gamerules::restore(&mut back, &v);
    back
}

/// 全部规则都是默认值。
fn assert_all_default(rules: &GameRules, what: &str) {
    for r in Rule::all() {
        assert_eq!(rules.get(r), r.def().default, "{what}：{} 不是默认值", r.def().id);
    }
}

// ───────────────────────── 游戏规则表 ─────────────────────────

/// 场景「规则表和原版导出的清单一致」：条数、先后次序、名字、类型、默认值、最小值、最大值。
#[test]
fn 规则表和原版导出的清单逐条一致() {
    let rows = export();
    assert_eq!(rows.len(), 58, "原版 26.3 默认特性下是 58 条规则");
    assert_eq!(DEFS.len(), rows.len(), "引擎的规则表和清单条数不一样");
    assert_eq!(Rule::all().count(), rows.len(), "Rule::all() 的条数和清单不一样");

    for (i, (row, r)) in rows.iter().zip(Rule::all()).enumerate() {
        let d = r.def();
        assert_eq!(d.id, row.id, "第 {} 条的名字（先后次序）和清单不一样", i + 1);
        assert_eq!(DEFS[i].id, row.id, "DEFS 第 {} 条的名字和清单不一样", i + 1);
        match row.range {
            None => assert_eq!(d.kind, Kind::Bool, "{} 该是布尔", row.id),
            Some((min, max)) => assert_eq!(d.kind, Kind::Int(min, max), "{} 的类型或范围和清单不一样", row.id),
        }
        assert_eq!(d.default, row.default, "{} 的默认值和清单不一样", row.id);
        // 按名字找得到，带不带命名空间都是同一条
        assert_eq!(Rule::find(row.id), Some(r), "按名字找不到 {}", row.id);
        assert_eq!(Rule::find(&format!("minecraft:{}", row.id)), Some(r), "带 minecraft: 找不到 {}", row.id);
    }

    // 名字不重复
    let mut ids: Vec<&str> = DEFS.iter().map(|d| d.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), DEFS.len(), "规则表里有重名的规则");

    // 没有 max_minecart_speed（实验特性下才注册）
    assert!(DEFS.iter().all(|d| d.id != "max_minecart_speed"), "规则表里不该有 max_minecart_speed");
    assert_eq!(Rule::find("max_minecart_speed"), None);
    assert_eq!(Rule::find("minecraft:max_minecart_speed"), None);
    assert_eq!(Rule::find("no_such_rule"), None);
}

/// 规则常量指的就是同名的那一条（别的代码按常量读规则，指错了规则就串了）。
#[test]
fn 规则常量和名字对得上() {
    let pairs = [
        (Rule::ADVANCE_TIME, "advance_time"),
        (Rule::ADVANCE_WEATHER, "advance_weather"),
        (Rule::BLOCK_DROPS, "block_drops"),
        (Rule::DROWNING_DAMAGE, "drowning_damage"),
        (Rule::ENTITY_DROPS, "entity_drops"),
        (Rule::FALL_DAMAGE, "fall_damage"),
        (Rule::FIRE_DAMAGE, "fire_damage"),
        (Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, "fire_spread_radius_around_player"),
        (Rule::FREEZE_DAMAGE, "freeze_damage"),
        (Rule::IMMEDIATE_RESPAWN, "immediate_respawn"),
        (Rule::KEEP_INVENTORY, "keep_inventory"),
        (Rule::LAVA_SOURCE_CONVERSION, "lava_source_conversion"),
        (Rule::MAX_BLOCK_MODIFICATIONS, "max_block_modifications"),
        (Rule::MAX_COMMAND_FORKS, "max_command_forks"),
        (Rule::MAX_COMMAND_SEQUENCE_LENGTH, "max_command_sequence_length"),
        (Rule::MAX_SNOW_ACCUMULATION_HEIGHT, "max_snow_accumulation_height"),
        (Rule::MOB_DROPS, "mob_drops"),
        (Rule::MOB_GRIEFING, "mob_griefing"),
        (Rule::NATURAL_HEALTH_REGENERATION, "natural_health_regeneration"),
        (Rule::PLAYERS_SLEEPING_PERCENTAGE, "players_sleeping_percentage"),
        (Rule::RANDOM_TICK_SPEED, "random_tick_speed"),
        (Rule::RESPAWN_RADIUS, "respawn_radius"),
        (Rule::SEND_COMMAND_FEEDBACK, "send_command_feedback"),
        (Rule::SHOW_DEATH_MESSAGES, "show_death_messages"),
        (Rule::SPAWN_MOBS, "spawn_mobs"),
        (Rule::SPAWN_MONSTERS, "spawn_monsters"),
        (Rule::SPREAD_VINES, "spread_vines"),
        (Rule::TNT_EXPLODES, "tnt_explodes"),
        (Rule::TNT_EXPLOSION_DROP_DECAY, "tnt_explosion_drop_decay"),
        (Rule::BLOCK_EXPLOSION_DROP_DECAY, "block_explosion_drop_decay"),
        (Rule::MOB_EXPLOSION_DROP_DECAY, "mob_explosion_drop_decay"),
        (Rule::WATER_SOURCE_CONVERSION, "water_source_conversion"),
    ];
    for (r, id) in pairs {
        assert_eq!(r.def().id, id, "常量指的不是 {id}");
        assert_eq!(Rule::find(id), Some(r), "按名字 {id} 找到的不是这个常量");
    }
}

/// 场景「新世界是默认值」。
#[test]
fn 新世界的规则是默认值() {
    let lv = level();
    let r = &lv.game_rules;
    assert!(!r.on(Rule::KEEP_INVENTORY), "新世界的 keep_inventory 该是 false");
    assert_eq!(r.get(Rule::KEEP_INVENTORY), 0);
    assert_eq!(r.get(Rule::RANDOM_TICK_SPEED), 3, "新世界的 random_tick_speed 该是 3");
    assert_eq!(r.get(Rule::PLAYERS_SLEEPING_PERCENTAGE), 100, "新世界的 players_sleeping_percentage 该是 100");

    // 每一条都是清单里的默认值
    for (row, rule) in export().iter().zip(Rule::all()) {
        assert_eq!(r.get(rule), row.default, "新世界的 {} 不是清单里的默认值", row.id);
        if row.range.is_none() {
            assert_eq!(r.on(rule), row.default != 0, "新世界的 {} 开关和清单不一样", row.id);
        }
    }
    assert_eq!(*r, GameRules::default(), "新世界的规则该和 GameRules::default() 一样");
}

/// 需求「整数的取值范围都和原版一致」：每条规则设成范围两头的值成功，范围外一格失败且值不变。
/// 范围取清单里的，不取引擎自己表里的。
#[test]
fn 每条规则只收范围以内的值() {
    for (row, r) in export().iter().zip(Rule::all()) {
        let mut rules = GameRules::default();
        // (值, 该不该收)
        let mut tries: Vec<(i32, bool)> = Vec::new();
        match row.range {
            None => tries.extend([(1, true), (0, true), (-1, false), (2, false), (i32::MAX, false), (i32::MIN, false)]),
            Some((min, max)) => {
                tries.extend([(min, true), (max, true)]);
                // 最小是 i32::MIN、最大是 i32::MAX 时没有"外面一格"
                if let Some(below) = min.checked_sub(1) {
                    tries.push((below, false));
                }
                if let Some(above) = max.checked_add(1) {
                    tries.push((above, false));
                }
                if min > i32::MIN {
                    tries.push((i32::MIN, false));
                }
            }
        }
        for (v, ok) in tries {
            let before = rules.get(r);
            assert_eq!(rules.set(r, v), ok, "{} 设成 {v}：该{}", row.id, if ok { "成功" } else { "失败" });
            assert_eq!(rules.get(r), if ok { v } else { before }, "{} 设成 {v} 以后的值不对", row.id);
            assert_eq!(r.accepts(v), ok, "{} 的 accepts({v}) 不对", row.id);
            // 别的规则没被带着改
            for other in Rule::all().filter(|o| *o != r) {
                assert_eq!(rules.get(other), other.def().default, "改 {} 时 {} 也变了", row.id, other.def().id);
            }
        }
    }
}

/// 规格里点了名的三个范围（`gamerule` 命令场景用的那几个值），不经清单直接写死。
#[test]
fn 点名的几条范围() {
    let mut r = GameRules::default();
    assert!(!r.set(Rule::RANDOM_TICK_SPEED, -1), "random_tick_speed 不收 -1");
    assert_eq!(r.get(Rule::RANDOM_TICK_SPEED), 3);
    assert!(!r.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 9), "max_snow_accumulation_height 不收 9");
    assert_eq!(r.get(Rule::MAX_SNOW_ACCUMULATION_HEIGHT), 1);
    assert!(r.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 8) && r.set(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 0));
    assert!(r.set(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, -1), "fire_spread_radius_around_player 收 -1（不限）");
    assert!(!r.set(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, -2));
    assert_eq!(r.get(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER), -1);
    assert!(!r.set(Rule::MAX_BLOCK_MODIFICATIONS, 0), "max_block_modifications 最小是 1");
    assert!(r.set(Rule::PLAYERS_SLEEPING_PERCENTAGE, 101), "players_sleeping_percentage 能大于 100");
    assert!(!r.set(Rule::KEEP_INVENTORY, 3), "布尔规则不收 3");
    assert!(!r.on(Rule::KEEP_INVENTORY));
}

/// 场景「存档再读回」。
#[test]
fn 规则存档再读回() {
    let mut lv = level();
    assert!(lv.game_rules.set(Rule::KEEP_INVENTORY, 1));
    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 7));

    let back = reload(&lv);
    assert!(back.game_rules.on(Rule::KEEP_INVENTORY), "读回的 keep_inventory 该是 true");
    assert_eq!(back.game_rules.get(Rule::RANDOM_TICK_SPEED), 7, "读回的 random_tick_speed 该是 7");
    for r in Rule::all().filter(|r| ![Rule::KEEP_INVENTORY, Rule::RANDOM_TICK_SPEED].contains(r)) {
        assert_eq!(back.game_rules.get(r), r.def().default, "读回以后 {} 不是默认值", r.def().id);
    }
    assert_eq!(back.game_rules, lv.game_rules);
}

/// 每条规则单独改成一个不是默认的值，存档读回都还在（防着存和读对某一条规则的名字不一致）。
#[test]
fn 每条规则都能存档读回() {
    let mut lv = level();
    let mut want = Vec::new();
    for (row, r) in export().iter().zip(Rule::all()) {
        let v = match row.range {
            None => 1 - row.default,
            Some((min, max)) => {
                if row.default < max {
                    row.default + 1
                } else {
                    assert!(min < row.default, "{} 的范围只有一个值，测不了", row.id);
                    row.default - 1
                }
            }
        };
        assert_ne!(v, row.default);
        assert!(lv.game_rules.set(r, v), "{} 设不成 {v}", row.id);
        want.push(v);
    }
    let back = reload(&lv);
    for (r, v) in Rule::all().zip(want) {
        assert_eq!(back.game_rules.get(r), v, "{} 存档读回以后不对", r.def().id);
    }

    // 范围两头的值也存得回来（i32::MAX 不能在存档里走样）
    let mut lv = level();
    for (row, r) in export().iter().zip(Rule::all()) {
        if let Some((_, max)) = row.range {
            assert!(lv.game_rules.set(r, max));
        }
    }
    assert!(lv.game_rules.set(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, -1));
    let back = reload(&lv);
    assert_eq!(back.game_rules, lv.game_rules, "范围两头的值存档读回以后走样了");
    assert_eq!(back.game_rules.get(Rule::RANDOM_TICK_SPEED), i32::MAX);
    assert_eq!(back.game_rules.get(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER), -1);
}

/// 存档的写法（design.md D7，照原版 `level.dat`）：三项；规则是 `{"minecraft:名字": 值}`，
/// 布尔写 `true`/`false`，整数写数，每条规则都写。
#[test]
fn 存档的写法() {
    let mut lv = level();
    assert!(lv.game_rules.set(Rule::KEEP_INVENTORY, 1));
    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 7));
    lv.difficulty = Difficulty::Hard;
    lv.default_mode = GameMode::Creative;

    let v = gamerules::save(&lv);
    let top = v.as_object().expect("存档该是一个对象");
    let mut keys: Vec<&str> = top.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["difficulty", "game_rules", "game_type"], "存档里该正好是这三项（刻速不存）");
    assert_eq!(v["difficulty"], json!("hard"));
    assert_eq!(v["game_type"], json!("creative"));

    let map = v["game_rules"].as_object().expect("game_rules 该是一个对象");
    assert_eq!(map.len(), 58, "58 条规则都要写进存档");
    for (row, r) in export().iter().zip(Rule::all()) {
        let key = format!("minecraft:{}", row.id);
        let got = map.get(&key).unwrap_or_else(|| panic!("存档里没有 {key}"));
        let want = match row.range {
            None => json!(lv.game_rules.on(r)),
            Some(_) => json!(lv.game_rules.get(r)),
        };
        assert_eq!(*got, want, "存档里 {key} 的写法不对");
    }
    assert_eq!(map["minecraft:keep_inventory"], json!(true));
    assert_eq!(map["minecraft:immediate_respawn"], json!(false));
    assert_eq!(map["minecraft:random_tick_speed"], json!(7));
    assert_eq!(map["minecraft:max_snow_accumulation_height"], json!(1));

    // 三种模式、四种难度的名字
    for (m, name) in [(GameMode::Survival, "survival"), (GameMode::Creative, "creative"), (GameMode::Spectator, "spectator")] {
        lv.default_mode = m;
        assert_eq!(gamerules::save(&lv)["game_type"], json!(name));
        assert_eq!(gamerules::mode_name(m), name);
    }
    for (d, name) in [(Difficulty::Peaceful, "peaceful"), (Difficulty::Easy, "easy"), (Difficulty::Normal, "normal"), (Difficulty::Hard, "hard")] {
        lv.difficulty = d;
        assert_eq!(gamerules::save(&lv)["difficulty"], json!(name));
    }
}

/// 读存档时规则的名字带不带 `minecraft:` 都认（和 `/gamerule` 的两种写法一致）。
#[test]
fn 读存档时名字带不带命名空间都认() {
    let mut lv = level();
    gamerules::restore(&mut lv, &json!({ "game_rules": { "minecraft:keep_inventory": true, "random_tick_speed": 9 } }));
    assert!(lv.game_rules.on(Rule::KEEP_INVENTORY));
    assert_eq!(lv.game_rules.get(Rule::RANDOM_TICK_SPEED), 9);
}

/// 场景「旧存档没有规则」：世界能打开，全部规则是默认值，难度是普通。
#[test]
fn 旧存档没有规则这一项() {
    // 读之前世界里是别的值：读完得是默认值，不是留着原来的
    let dirty = || {
        let mut lv = level();
        assert!(lv.game_rules.set(Rule::KEEP_INVENTORY, 1));
        assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 7));
        lv.difficulty = Difficulty::Hard;
        lv.default_mode = GameMode::Creative;
        lv
    };
    for (what, save) in [("空对象", json!({})), ("空值", Value::Null), ("只有别的项", json!({ "别的": 1 }))] {
        let mut lv = dirty();
        gamerules::restore(&mut lv, &save);
        assert_all_default(&lv.game_rules, what);
        assert_eq!(lv.difficulty, Difficulty::Normal, "{what}：难度该是普通");
        // 没记默认游戏模式的旧存档：默认模式还是建世界时选的
        assert_eq!(lv.default_mode, GameMode::Creative, "{what}：默认游戏模式不该被改");
    }

    // 有规则这一项、但里面是空的
    let mut lv = dirty();
    gamerules::restore(&mut lv, &json!({ "game_rules": {} }));
    assert_all_default(&lv.game_rules, "规则是空对象");
    assert_eq!(lv.difficulty, Difficulty::Normal);

    // 只记了一部分规则：没记的是默认值
    let mut lv = dirty();
    gamerules::restore(&mut lv, &json!({ "game_rules": { "minecraft:respawn_radius": 5 } }));
    assert_eq!(lv.game_rules.get(Rule::RESPAWN_RADIUS), 5);
    for r in Rule::all().filter(|r| *r != Rule::RESPAWN_RADIUS) {
        assert_eq!(lv.game_rules.get(r), r.def().default, "只记了一部分规则时 {} 不是默认值", r.def().id);
    }
}

/// 场景「存档里的坏值」：不认识的名字、`random_tick_speed` 是 `-5`、`keep_inventory` 是 `3`。
#[test]
fn 存档里的坏值用默认值并写警告() {
    let log = Capture::start();
    let mut lv = level();
    // 读之前是别的值：坏值不能让它留着
    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 7));
    assert!(lv.game_rules.set(Rule::KEEP_INVENTORY, 1));
    gamerules::restore(
        &mut lv,
        &json!({
            "game_rules": {
                "minecraft:rmc_test_no_such_rule": true,
                "minecraft:random_tick_speed": -5,
                "minecraft:keep_inventory": 3,
                "minecraft:respawn_radius": 5,
                "minecraft:immediate_respawn": true
            },
            "difficulty": "easy"
        }),
    );
    assert_eq!(lv.game_rules.get(Rule::RANDOM_TICK_SPEED), 3, "random_tick_speed 写成 -5 时该用默认值");
    assert!(!lv.game_rules.on(Rule::KEEP_INVENTORY), "keep_inventory 写成 3 时该用默认值");
    assert_eq!(lv.game_rules.get(Rule::KEEP_INVENTORY), 0);
    // 同一份存档里好的值照读
    assert_eq!(lv.game_rules.get(Rule::RESPAWN_RADIUS), 5, "坏值不该连累别的规则");
    assert!(lv.game_rules.on(Rule::IMMEDIATE_RESPAWN));
    assert_eq!(lv.difficulty, Difficulty::Easy, "坏的规则不该连累难度");
    for r in Rule::all().filter(|r| ![Rule::RESPAWN_RADIUS, Rule::IMMEDIATE_RESPAWN].contains(r)) {
        assert_eq!(lv.game_rules.get(r), r.def().default, "{} 该是默认值", r.def().id);
    }
    // 日志里各有一条警告
    assert!(log.has("rmc_test_no_such_rule"), "不认识的规则名该有警告：{:?}", log.lines());
    assert!(log.lines().iter().any(|l| l.contains("random_tick_speed") && l.contains("-5")), "random_tick_speed 的坏值该有警告：{:?}", log.lines());
    assert!(log.lines().iter().any(|l| l.contains("keep_inventory") && l.contains('3')), "keep_inventory 的坏值该有警告：{:?}", log.lines());
    // 好的值不写警告
    assert!(!log.has("respawn_radius") && !log.has("immediate_respawn"), "好的值不该有警告：{:?}", log.lines());
}

/// 需求「类型不对或超出范围的值被忽略并写一条警告」：各种写错的类型，一种一种来。
#[test]
fn 存档里类型不对的值() {
    let cases: [(&str, Rule, Value); 9] = [
        ("布尔写成数 1", Rule::KEEP_INVENTORY, json!(1)),
        ("布尔写成字符串", Rule::KEEP_INVENTORY, json!("true")),
        ("布尔写成空值", Rule::KEEP_INVENTORY, Value::Null),
        ("整数写成布尔", Rule::RANDOM_TICK_SPEED, json!(true)),
        ("整数写成字符串", Rule::RANDOM_TICK_SPEED, json!("7")),
        ("整数写成小数", Rule::RANDOM_TICK_SPEED, json!(7.5)),
        ("整数超出 32 位", Rule::RANDOM_TICK_SPEED, json!(2_147_483_648_i64)),
        ("整数比最大值大一格", Rule::MAX_SNOW_ACCUMULATION_HEIGHT, json!(9)),
        ("整数比最小值小一格", Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, json!(-2)),
    ];
    for (what, r, bad) in cases {
        let log = Capture::start();
        let id = r.def().id;
        let mut lv = level();
        let mut rules = serde_json::Map::new();
        rules.insert(format!("minecraft:{id}"), bad.clone());
        gamerules::restore(&mut lv, &json!({ "game_rules": rules }));
        assert_all_default(&lv.game_rules, what);
        assert!(log.has(id), "{what}（{id} = {bad}）该有警告：{:?}", log.lines());
    }

    // 规则这一项整个不是对象：世界照样能打开，全是默认值，有警告
    let log = Capture::start();
    let mut lv = level();
    assert!(lv.game_rules.set(Rule::KEEP_INVENTORY, 1));
    gamerules::restore(&mut lv, &json!({ "game_rules": [1, 2, 3] }));
    assert_all_default(&lv.game_rules, "规则这一项是数组");
    assert!(log.has("游戏规则"), "规则这一项读不懂时该有警告：{:?}", log.lines());
}

// ───────────────────────── 难度 ─────────────────────────

/// 需求「难度」：四种，编号 0～3，名字照原版 `Difficulty`；新世界是普通。
#[test]
fn 难度的编号和名字() {
    assert_eq!(level().difficulty, Difficulty::Normal, "新世界的难度该是普通");
    assert_eq!(Difficulty::default(), Difficulty::Normal);

    // 原版 Difficulty.java：PEACEFUL(0, "peaceful")、EASY(1, "easy")、NORMAL(2, "normal")、HARD(3, "hard")
    let table = [(Difficulty::Peaceful, 0, "peaceful"), (Difficulty::Easy, 1, "easy"), (Difficulty::Normal, 2, "normal"), (Difficulty::Hard, 3, "hard")];
    assert_eq!(Difficulty::ALL, table.map(|t| t.0), "ALL 该按编号从小到大");
    for (d, id, name) in table {
        assert_eq!(d.id(), id, "{name} 的编号");
        assert_eq!(d.name(), name);
        assert_eq!(Difficulty::by_name(name), Some(d), "按名字 {name} 找难度");
        assert_eq!(d.key(), format!("options.difficulty.{name}"), "{name} 的显示名语言键");
    }
    // 不认识的名字；名字区分大小写
    for bad in ["", "hardcore", "Hard", "NORMAL", "2", "minecraft:easy"] {
        assert_eq!(Difficulty::by_name(bad), None, "{bad:?} 不是难度的名字");
    }
}

/// 场景「难度存档」，四种难度都存一遍。
#[test]
fn 难度存档再读回() {
    let mut lv = level();
    lv.difficulty = Difficulty::Easy;
    assert_eq!(reload(&lv).difficulty, Difficulty::Easy, "改成简单、存档、读回，该是简单");
    for d in Difficulty::ALL {
        lv.difficulty = d;
        let back = reload(&lv);
        assert_eq!(back.difficulty, d, "{} 存档读回以后不对", d.name());
        assert_all_default(&back.game_rules, "只改难度");
    }
}

/// 需求「没有记难度的旧存档是普通」，以及存档里难度读不懂时用普通并写警告。
#[test]
fn 存档里没有难度或难度是坏值() {
    // 没记难度：读之前是困难，读完是普通
    let mut lv = level();
    lv.difficulty = Difficulty::Hard;
    gamerules::restore(&mut lv, &json!({ "game_rules": { "minecraft:keep_inventory": true } }));
    assert_eq!(lv.difficulty, Difficulty::Normal, "没记难度的旧存档该是普通");
    assert!(lv.game_rules.on(Rule::KEEP_INVENTORY));

    for (what, bad) in [("不认识的名字", json!("rmc-test-nightmare")), ("写成编号", json!(1)), ("空值", Value::Null), ("大写", json!("EASY"))] {
        let log = Capture::start();
        let mut lv = level();
        lv.difficulty = Difficulty::Hard;
        gamerules::restore(&mut lv, &json!({ "difficulty": bad, "game_rules": { "minecraft:random_tick_speed": 7 } }));
        assert_eq!(lv.difficulty, Difficulty::Normal, "难度是坏值（{what}）时该用普通");
        assert_eq!(lv.game_rules.get(Rule::RANDOM_TICK_SPEED), 7, "坏的难度不该连累规则");
        assert!(log.has("难度"), "难度是坏值（{what}）时该有警告：{:?}", log.lines());
    }
}

// ───────────────────────── 默认游戏模式 ─────────────────────────

/// 场景「默认模式存档」，三种模式都存一遍。
#[test]
fn 默认游戏模式存档再读回() {
    let mut lv = level();
    lv.default_mode = GameMode::Spectator;
    assert_eq!(reload(&lv).default_mode, GameMode::Spectator, "改成旁观、存档、读回，该是旁观");
    for m in [GameMode::Survival, GameMode::Creative, GameMode::Spectator] {
        lv.default_mode = m;
        // 读进去的世界原来是另一种模式
        let mut back = level();
        back.default_mode = if m == GameMode::Creative { GameMode::Survival } else { GameMode::Creative };
        gamerules::restore(&mut back, &gamerules::save(&lv));
        assert_eq!(back.default_mode, m, "{} 存档读回以后不对", gamerules::mode_name(m));
    }
}

/// 存档里的默认游戏模式读不懂：世界能打开，默认模式不变，写警告。
#[test]
fn 存档里默认游戏模式是坏值() {
    for bad in [json!("hardcore"), json!(1), Value::Null] {
        let log = Capture::start();
        let mut lv = level();
        lv.default_mode = GameMode::Creative;
        gamerules::restore(&mut lv, &json!({ "game_type": bad, "difficulty": "hard" }));
        assert_eq!(lv.default_mode, GameMode::Creative, "默认游戏模式是坏值 {bad} 时不该变");
        assert_eq!(lv.difficulty, Difficulty::Hard, "坏的默认游戏模式不该连累难度");
        assert!(log.has("默认游戏模式"), "默认游戏模式是坏值 {bad} 时该有警告：{:?}", log.lines());
    }
}

// ───────────────────────── 抄给玩家和生物的那一份 ─────────────────────────

fn player() -> Player {
    Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival)
}

/// `Level::brief`：默认值下抄出来的和 `ForPlayer::default()` 一样；每条规则单独翻一次，只有对应的那一项变。
#[test]
fn 抄给玩家的规则和难度对得上() {
    let on = ForPlayer { drowning: true, fall: true, fire: true, freeze: true, regen: true, difficulty: Difficulty::Normal };
    assert_eq!(ForPlayer::default(), on, "ForPlayer 的默认值该和规则的默认值一样");

    let mut lv = level();
    let mut p = player();
    assert_eq!(p.world, on, "新玩家身上的那一份该是默认值");
    // 先弄乱，确认 brief 是整份照世界的抄
    p.world = ForPlayer { drowning: false, fall: false, fire: false, freeze: false, regen: false, difficulty: Difficulty::Hard };
    lv.brief(&mut p);
    assert_eq!(p.world, on, "默认规则下抄出来的不对");

    let flips: [(Rule, ForPlayer); 5] = [
        (Rule::DROWNING_DAMAGE, ForPlayer { drowning: false, ..on }),
        (Rule::FALL_DAMAGE, ForPlayer { fall: false, ..on }),
        (Rule::FIRE_DAMAGE, ForPlayer { fire: false, ..on }),
        (Rule::FREEZE_DAMAGE, ForPlayer { freeze: false, ..on }),
        (Rule::NATURAL_HEALTH_REGENERATION, ForPlayer { regen: false, ..on }),
    ];
    for (r, want) in flips {
        let mut lv = level();
        assert!(lv.game_rules.set(r, 0));
        let mut p = player();
        lv.brief(&mut p);
        assert_eq!(p.world, want, "只关 {} 时抄出来的不对", r.def().id);
        // 再开回来
        assert!(lv.game_rules.set(r, 1));
        lv.brief(&mut p);
        assert_eq!(p.world, on, "{} 开回来以后抄出来的不对", r.def().id);
    }
    for d in Difficulty::ALL {
        let mut lv = level();
        lv.difficulty = d;
        let mut p = player();
        lv.brief(&mut p);
        assert_eq!(p.world, ForPlayer { difficulty: d, ..on }, "只改难度成 {} 时抄出来的不对", d.name());
    }

    // 不相干的规则不影响这一份
    let mut lv = level();
    for r in Rule::all().filter(|r| flips.iter().all(|f| f.0 != *r)) {
        if r.def().kind == Kind::Bool {
            assert!(lv.game_rules.set(r, 1 - r.def().default));
        }
    }
    let mut p = player();
    lv.brief(&mut p);
    assert_eq!(p.world, on, "不相干的规则翻了以后，玩家的那一份不该变");
}

/// `Level::brief_mobs`：同上，对 `Mobs::world`。
#[test]
fn 抄给生物的规则和难度对得上() {
    let on = ForMobs { spawn: true, monsters: true, griefing: true, drops: true, pvp: true, universal_anger: false, forgive_dead_players: true, difficulty: Difficulty::Normal };
    assert_eq!(ForMobs::default(), on, "ForMobs 的默认值该和规则的默认值一样");

    let mut lv = level();
    let mut mobs = Mobs::new(1);
    assert_eq!(mobs.world, on, "新的 Mobs 身上的那一份该是默认值");
    mobs.world = ForMobs { spawn: false, monsters: false, griefing: false, drops: false, pvp: false, universal_anger: true, forgive_dead_players: false, difficulty: Difficulty::Hard };
    lv.brief_mobs(&mut mobs);
    assert_eq!(mobs.world, on, "默认规则下抄出来的不对");

    // 只有 universal_anger 默认关着：都是翻过去、再翻回默认值
    let flips: [(Rule, ForMobs); 7] = [
        (Rule::SPAWN_MOBS, ForMobs { spawn: false, ..on }),
        (Rule::SPAWN_MONSTERS, ForMobs { monsters: false, ..on }),
        (Rule::MOB_GRIEFING, ForMobs { griefing: false, ..on }),
        (Rule::MOB_DROPS, ForMobs { drops: false, ..on }),
        (Rule::PVP, ForMobs { pvp: false, ..on }),
        (Rule::UNIVERSAL_ANGER, ForMobs { universal_anger: true, ..on }),
        (Rule::FORGIVE_DEAD_PLAYERS, ForMobs { forgive_dead_players: false, ..on }),
    ];
    for (r, want) in flips {
        let mut lv = level();
        assert!(lv.game_rules.set(r, 1 - r.def().default));
        let mut mobs = Mobs::new(1);
        lv.brief_mobs(&mut mobs);
        assert_eq!(mobs.world, want, "只翻 {} 时抄出来的不对", r.def().id);
        assert!(lv.game_rules.set(r, r.def().default));
        lv.brief_mobs(&mut mobs);
        assert_eq!(mobs.world, on, "{} 翻回来以后抄出来的不对", r.def().id);
    }
    for d in Difficulty::ALL {
        let mut lv = level();
        lv.difficulty = d;
        let mut mobs = Mobs::new(1);
        lv.brief_mobs(&mut mobs);
        assert_eq!(mobs.world, ForMobs { difficulty: d, ..on }, "只改难度成 {} 时抄出来的不对", d.name());
    }

    let mut lv = level();
    for r in Rule::all().filter(|r| flips.iter().all(|f| f.0 != *r)) {
        if r.def().kind == Kind::Bool {
            assert!(lv.game_rules.set(r, 1 - r.def().default));
        }
    }
    let mut mobs = Mobs::new(1);
    lv.brief_mobs(&mut mobs);
    assert_eq!(mobs.world, on, "不相干的规则翻了以后，生物的那一份不该变");
}

/// 需求「和平时怪物分类的生物不生成」「`spawn_mobs`、`spawn_monsters` 是 false 时不生成」合起来的那个判断。
#[test]
fn 生成不生成怪物() {
    let on = ForMobs::default();
    assert!(on.spawns_monsters(), "默认值下生成怪物");
    assert!(!ForMobs { spawn: false, ..on }.spawns_monsters(), "spawn_mobs 关了不生成怪物");
    assert!(!ForMobs { monsters: false, ..on }.spawns_monsters(), "spawn_monsters 关了不生成怪物");
    assert!(!ForMobs { difficulty: Difficulty::Peaceful, ..on }.spawns_monsters(), "和平不生成怪物");
    for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
        assert!(ForMobs { difficulty: d, ..on }.spawns_monsters(), "{} 生成怪物", d.name());
    }
    // 不相干的两项不影响
    assert!(ForMobs { griefing: false, drops: false, ..on }.spawns_monsters());
}

// ───────────────────────── 刻速 ─────────────────────────

/// 走 `n` 个服务端刻，数世界动了几刻。
fn run(t: &mut TickRate, n: usize) -> usize {
    (0..n)
        .filter(|_| {
            t.tick();
            t.runs()
        })
        .count()
}

/// 需求「每秒几刻（默认 20，最小 1）」。
#[test]
fn 刻速默认二十最小一() {
    let mut t = TickRate::default();
    assert_eq!(t.rate(), 20.0, "默认每秒 20 刻");
    assert!(!t.is_frozen() && !t.is_sprinting() && !t.is_stepping(), "新的刻速状态：没冻结、没冲刺、没走刻");
    assert_eq!(level().tick.rate(), 20.0, "新世界每秒 20 刻");
    assert!(!level().tick.is_frozen(), "新世界没冻结");

    for (set, want) in [(0.5_f32, 1.0_f32), (0.0, 1.0), (-3.0, 1.0), (1.0, 1.0), (1.5, 1.5), (40.0, 40.0), (10000.0, 10000.0)] {
        t.set_rate(set);
        assert_eq!(t.rate(), want, "刻速设成 {set} 以后");
    }
}

/// 需求「一刻的长度是 `max(50 ms, 1000/刻速 ms)`」。
#[test]
fn 一刻的时长不短于五十毫秒() {
    let mut t = TickRate::default();
    assert_eq!(t.seconds_per_tick(), 0.05, "20 刻每秒时一刻 50 ms");
    assert_eq!(t.nanos_per_tick(), 50_000_000);
    assert_eq!(t.millis_per_tick(), 50.0);

    // (刻速, 一刻几毫秒)
    for (rate, ms) in [(1.0_f32, 1000.0_f64), (5.0, 200.0), (10.0, 100.0), (16.0, 62.5), (20.0, 50.0), (25.0, 50.0), (40.0, 50.0), (100.0, 50.0), (10000.0, 50.0)] {
        t.set_rate(rate);
        let got = t.seconds_per_tick() * 1000.0;
        assert!((got - ms).abs() < 1e-6, "刻速 {rate} 时一刻该是 {ms} ms，实际 {got} ms");
        assert!(t.seconds_per_tick() >= 0.05, "刻速 {rate} 时一刻短于 50 ms");
    }
    // 世界部分的一刻不受 50 ms 的下限管（刻速高于 20 时世界补跑）
    t.set_rate(100.0);
    assert_eq!(t.nanos_per_tick(), 10_000_000, "刻速 100 时世界的一刻是 10 ms");
    // 低于最小值的刻速按 1 算
    t.set_rate(0.2);
    assert_eq!(t.seconds_per_tick(), 1.0);
}

/// 场景「冻结时世界不动」里刻速状态的那一半：冻结且不在走刻时，每一刻世界都不动；解冻以后照常。
#[test]
fn 冻结时世界不动() {
    let mut t = TickRate::default();
    assert_eq!(run(&mut t, 100), 100, "没冻结时每一刻世界都动");

    t.set_frozen(true);
    assert!(t.is_frozen());
    assert_eq!(run(&mut t, 100), 0, "冻结以后 100 刻里世界一刻都不该动");
    assert!(t.is_frozen() && !t.is_stepping());

    t.set_frozen(false);
    assert_eq!(run(&mut t, 100), 100, "解冻以后世界照常动");
}

/// 场景「冻结时走几刻」：冻结以后要求走 5 刻，再过 100 刻的时间，世界正好动 5 刻。
#[test]
fn 冻结时走几刻() {
    let mut t = TickRate::default();
    t.set_frozen(true);
    t.tick();
    assert!(!t.runs());

    assert!(t.step_if_paused(5), "冻结时走刻该成功");
    assert!(t.is_stepping());
    assert_eq!(t.steps(), 5);
    // 逐刻看：前 5 刻动，后面不动
    let ran: Vec<bool> = (0..100)
        .map(|_| {
            t.tick();
            t.runs()
        })
        .collect();
    assert_eq!(ran.iter().filter(|r| **r).count(), 5, "世界该正好动 5 刻");
    assert!(ran[..5].iter().all(|r| *r) && ran[5..].iter().all(|r| !*r), "动的该是紧接着的 5 刻");
    assert!(t.is_frozen(), "走完以后还是冻结的");
    assert!(!t.is_stepping());
    assert_eq!(t.steps(), 0);
}

/// 需求「`step` 只在冻结时能用」「`step stop` 停止走刻」在状态上的那一半。
#[test]
fn 没冻结不能走刻以及停止走刻() {
    let mut t = TickRate::default();
    assert!(!t.step_if_paused(5), "没冻结时走刻该失败");
    assert!(!t.is_stepping(), "没冻结时走刻不该记下刻数");
    assert_eq!(run(&mut t, 10), 10);

    t.set_frozen(true);
    assert!(!t.stop_stepping(), "没在走刻时停止走刻该失败");
    assert!(t.step_if_paused(60));
    assert_eq!(run(&mut t, 2), 2);
    assert!(t.stop_stepping(), "走刻当中停止走刻该成功");
    assert!(!t.is_stepping());
    assert_eq!(run(&mut t, 100), 0, "停止走刻以后世界不再动");
    assert!(!t.stop_stepping(), "再停一次该失败");
    assert!(t.is_frozen());
}

/// 走完一次冲刺（照 `MinecraftServer` 的循环），每刻花 `nanos`；返回冲刺了几刻。
fn sprint(t: &mut TickRate, nanos: u64) -> u64 {
    let mut n = 0;
    loop {
        t.tick();
        if !t.sprint_this_tick() {
            return n;
        }
        t.end_sprint_tick(nanos);
        n += 1;
        assert!(n <= 1_000_000, "冲刺停不下来");
    }
}

/// 场景「冲刺」：冻结着的世界冲刺 200 刻，正好走 200 刻，结束后还是冻结的，有一条报告。
#[test]
fn 冻结时冲刺走完恢复冻结并给报告() {
    let mut t = TickRate::default();
    t.set_frozen(true);
    t.tick();
    assert!(!t.runs());

    assert!(!t.request_sprint(200), "没有上一次冲刺可打断");
    assert!(t.is_sprinting(), "开始冲刺以后在冲刺");
    assert!(!t.is_frozen(), "冲刺当中不冻结");
    assert!(t.report.is_none(), "冲刺没结束时没有报告");

    // 每刻 2 ms
    assert_eq!(sprint(&mut t, 2_000_000), 200, "冲刺该正好走 200 刻");
    assert!(!t.is_sprinting(), "走完以后不在冲刺");
    assert!(t.is_frozen(), "冲刺结束后该恢复冲刺前的冻结");
    // 200 刻用了 400 ms：每秒 500 刻，每刻 2.00 ms（`finishTickSprint`）
    assert_eq!(t.report.take(), Some((500, "2.00".to_string())), "冲刺的报告");
    // 结束以后世界又不动了
    assert_eq!(run(&mut t, 100), 0, "冲刺结束后世界该是冻结的");
    assert!(t.report.is_none(), "报告只给一条");
    assert!(!t.stop_sprinting(), "冲刺已经结束，再停该失败");
}

/// 需求「冲刺结束，恢复冲刺前的冻结状态」：冲刺前没冻结的，结束后也没冻结。
#[test]
fn 没冻结时冲刺走完还是没冻结() {
    let mut t = TickRate::default();
    assert!(!t.request_sprint(50));
    assert_eq!(sprint(&mut t, 1_000_000), 50);
    assert!(!t.is_sprinting() && !t.is_frozen());
    // 50 刻用了 50 ms：每秒 1000 刻，每刻 1.00 ms
    assert_eq!(t.report.take(), Some((1000, "1.00".to_string())));
    assert_eq!(run(&mut t, 20), 20, "冲刺结束后世界照常动");
}

/// 冲刺报告的数照 `ServerTickRateManager.finishTickSprint`：
/// 每秒几刻 = `(int)(1000 × 走完的刻数 / 毫秒数)`，每刻几毫秒是两位小数；毫秒数从 `max(1, 纳秒)` 算。
#[test]
fn 冲刺报告的数() {
    // (刻数, 每刻纳秒, 每秒几刻, 每刻几毫秒)
    let cases: [(i32, u64, i32, &str); 5] = [
        // 3 刻 × 2 ms = 6 ms
        (3, 2_000_000, 500, "2.00"),
        // 7 刻 × 3 ms = 21 ms：1000×7/21 = 333.33 → 333
        (7, 3_000_000, 333, "3.00"),
        // 4 刻 × 1.234567 ms：每刻 1.23；1000×4/4.938268 = 810.0 → 810
        (4, 1_234_567, 810, "1.23"),
        // 2 刻 × 12.346 ms：每刻 12.35；1000×2/24.692 = 80.997 → 80（截掉小数，不四舍五入）
        (2, 12_346_000, 80, "12.35"),
        // 10 刻 × 50 ms = 500 ms：每秒 20 刻
        (10, 50_000_000, 20, "50.00"),
    ];
    for (ticks, nanos, per_second, per_tick) in cases {
        let mut t = TickRate::default();
        t.request_sprint(ticks);
        assert_eq!(sprint(&mut t, nanos), ticks as u64);
        assert_eq!(t.report.take(), Some((per_second, per_tick.to_string())), "冲刺 {ticks} 刻、每刻 {nanos} 纳秒的报告");
    }

    // 一点时间都没花：纳秒数按 1 算（毫秒数 1e-6），5 刻 → 每秒 5×10⁹ 刻，转成 int 时封顶在 i32::MAX（Java 的 (int) 也是封顶）
    let mut t = TickRate::default();
    t.request_sprint(5);
    assert_eq!(sprint(&mut t, 0), 5);
    assert_eq!(t.report.take(), Some((i32::MAX, "0.00".to_string())), "没花时间的冲刺");
}

/// 需求「`sprint stop` 停止冲刺」「打断上一次冲刺」在状态上的那一半；
/// 一刻都没走就停时，报告里每刻几毫秒用现在刻速的一刻（`completedTicks == 0` 那一支）。
#[test]
fn 停止冲刺和打断冲刺() {
    let mut t = TickRate::default();
    assert!(!t.stop_sprinting(), "没在冲刺时停止冲刺该失败");
    assert!(t.report.is_none(), "停止失败时没有报告");

    // 冻结着开始冲刺，走 3 刻以后停下：恢复冻结，报告只算走完的 3 刻
    t.set_frozen(true);
    assert!(!t.request_sprint(24000));
    for _ in 0..3 {
        t.tick();
        assert!(t.sprint_this_tick());
        t.end_sprint_tick(4_000_000);
    }
    assert!(t.stop_sprinting(), "冲刺当中停止冲刺该成功");
    assert!(!t.is_sprinting(), "停下以后不在冲刺");
    assert!(t.is_frozen(), "停下以后恢复冲刺前的冻结");
    // 3 刻用了 12 ms：每秒 250 刻，每刻 4.00 ms
    assert_eq!(t.report.take(), Some((250, "4.00".to_string())), "停下时的报告");
    assert!(!t.stop_sprinting(), "再停一次该失败");
    assert!(t.report.is_none());

    // 一刻没走就停：每秒 0 刻，每刻几毫秒是现在刻速的一刻
    let mut t = TickRate::default();
    assert!(!t.request_sprint(100));
    assert!(t.stop_sprinting());
    assert_eq!(t.report.take(), Some((0, "50.00".to_string())), "一刻没走就停时的报告（刻速 20）");
    t.set_rate(40.0);
    assert!(!t.request_sprint(100));
    assert!(t.stop_sprinting());
    assert_eq!(t.report.take(), Some((0, "25.00".to_string())), "一刻没走就停时的报告（刻速 40）");

    // 冲刺当中再要一次：返回"打断了"，刻数重新算
    let mut t = TickRate::default();
    assert!(!t.request_sprint(10));
    for _ in 0..4 {
        t.tick();
        assert!(t.sprint_this_tick());
        t.end_sprint_tick(1_000_000);
    }
    assert!(t.request_sprint(6), "冲刺当中再要一次该报告打断了");
    assert!(t.is_sprinting());
    assert_eq!(sprint(&mut t, 1_000_000), 6, "打断以后按新的刻数走");
    // 花的时间也重新算：6 刻 6 ms
    assert_eq!(t.report.take(), Some((1000, "1.00".to_string())));
}

/// 场景「冻结时停掉冲刺」在状态上的那一半（`TickCommand.setFreeze`：冻结时先停冲刺，再冻结）。
#[test]
fn 冲刺当中冻结() {
    let mut t = TickRate::default();
    assert!(!t.request_sprint(1000));
    t.tick();
    assert!(t.sprint_this_tick());
    t.end_sprint_tick(1_000_000);

    assert!(t.stop_sprinting());
    t.set_frozen(true);
    assert!(!t.is_sprinting(), "冲刺该结束了");
    assert!(t.is_frozen(), "世界该冻结了");
    assert!(t.report.take().is_some(), "停掉冲刺时有报告");
    assert_eq!(run(&mut t, 50), 0, "冻结以后世界不动");
    // 冻结、不在走刻的时候问"这一刻冲刺吗"：不冲刺，也不再给报告
    t.tick();
    assert!(!t.sprint_this_tick());
    assert!(t.report.is_none(), "冻结着的时候不该凭空多出一条冲刺报告");
}

/// 场景「刻速不存档」：把刻速改成 40 并冻结，存档，再读回，刻速是 20，没有冻结。
#[test]
fn 刻速不存档() {
    let mut lv = level();
    lv.tick.set_rate(40.0);
    lv.tick.set_frozen(true);
    lv.tick.step_if_paused(5);

    let back = reload(&lv);
    assert_eq!(back.tick.rate(), 20.0, "读回以后刻速该是 20");
    assert!(!back.tick.is_frozen(), "读回以后不该冻结");
    assert!(!back.tick.is_stepping() && !back.tick.is_sprinting());

    // 存档里就没有刻速这一项：最外层只有规则、难度、默认游戏模式
    let saved = gamerules::save(&lv);
    let mut keys: Vec<&str> = saved.as_object().expect("存档该是一个对象").keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["difficulty", "game_rules", "game_type"], "存档里不该有刻速的状态");
}
