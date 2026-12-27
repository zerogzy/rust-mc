//! 场景测试：commands-core 里存数据的几条需求（openspec 变更 vanilla-commands，specs/commands-core/spec.md）：
//! 「命令存储和 NBT 文字」「记分板」「实体标签」「引擎没有的内容」。一个场景一个测试。
//!
//! 用 `modtest::commandhost::CommandGame`：玩家以 2 级权限执行一行命令，再查存储的 SNBT、分数、物品栏、生物。
//! 错误的语言键和参数照原版 26.3 `net/minecraft/server/commands`、`commands/arguments`。

use glam::DVec3;
use modtest::commandhost::CommandGame;
use modtest::stack;
use sim::hooks::command::{CommandError, PLAYER_NAME, PermissionLevel};
use sim::item::{Stack, title_id};
use sim::mob::Kind;

/// 执行一行，要报错，得到错误。
fn error(g: &mut CommandGame, line: &str) -> CommandError {
    let o = g.run(line);
    assert!(o.results.iter().all(|r| !r.0), "{line} 报错的同时又算成功：{o:?}");
    o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results))
}

/// 错误的语言键和参数。
fn key_args(e: &CommandError) -> (&str, Vec<&str>) {
    (e.key().unwrap_or(""), e.args().iter().map(String::as_str).collect())
}

/// 解析一行，要解析得过，得到列出的缺的东西。
fn missing(g: &CommandGame, line: &str) -> Vec<String> {
    match g.commands.parse(line, PermissionLevel::Gamemasters) {
        Ok(p) => p.missing().to_vec(),
        Err(e) => panic!("{line} 解析不过：{e:?}"),
    }
}

// ---------------- 命令存储和 NBT 文字 ----------------

/// 能力 commands-core / 命令存储和 NBT 文字 / 数字后缀和转义
#[test]
fn snbt_suffixes_and_escapes() {
    let mut g = CommandGame::new();
    assert_eq!(g.storage("x:y"), None);
    let line = r#"data merge storage x:y {a:1b,b:2s,c:3L,d:1.5f,e:2.5,f:true,g:'q"\'',h:[I;1,2],i:0x10}"#;
    assert_eq!(g.ok(line), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some(r#"{a:1b,b:2s,c:3L,d:1.5f,e:2.5d,f:1b,g:'q"\'',h:[I;1,2],i:16}"#));
    // 转义读成了一个字，不是把原文照抄回来：q、"、' 一共 3 个字。
    assert_eq!(g.ok("data get storage x:y g"), 3);
}

/// 能力 commands-core / 命令存储和 NBT 文字 / 路径改写
#[test]
fn path_modifications() {
    let mut g = CommandGame::new();
    g.ok("data merge storage x:y {l:[{id:1,n:5},{id:2,n:6}]}");
    assert_eq!(g.ok("data modify storage x:y l[{id:2}].n set value 9"), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[{id:1,n:5},{id:2,n:9}]}"));
    assert_eq!(g.ok("data modify storage x:y l append value {id:3}"), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[{id:1,n:5},{id:2,n:9},{id:3}]}"));
    assert_eq!(g.ok("data remove storage x:y l[0]"), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some("{l:[{id:2,n:9},{id:3}]}"));
}

/// 能力 commands-core / 命令存储和 NBT 文字 / 从别处取
#[test]
fn copy_from_other_storage() {
    let mut g = CommandGame::new();
    g.ok(r#"data merge storage x:a {s:"hello"}"#);
    g.ok("data modify storage x:b t set from storage x:a s");
    g.ok("data modify storage x:b u set string storage x:a s 1 3");
    assert_eq!(g.storage("x:b").as_deref(), Some(r#"{t:"hello",u:"el"}"#));
    // 来源不变。
    assert_eq!(g.storage("x:a").as_deref(), Some(r#"{s:"hello"}"#));
}

/// 能力 commands-core / 命令存储和 NBT 文字 / 读数
#[test]
fn get_returns_numbers() {
    let mut g = CommandGame::new();
    g.ok(r#"data merge storage x:y {v:2.7,l:[1,2,3],s:"abcd"}"#);
    assert_eq!(g.ok("data get storage x:y v"), 2);
    assert_eq!(g.ok("data get storage x:y v 10"), 27);
    assert_eq!(g.ok("data get storage x:y l"), 3);
    assert_eq!(g.ok("data get storage x:y s"), 4);
    let e = error(&mut g, "data get storage x:y nope");
    assert_eq!(key_args(&e), ("arguments.nbtpath.nothing_found", vec!["nope"]));
}

/// 能力 commands-core / 命令存储和 NBT 文字 / 没有改变
#[test]
fn unchanged_data_fails() {
    let mut g = CommandGame::new();
    g.ok("data merge storage x:y {a:1}");
    let e = error(&mut g, "data modify storage x:y a set value 1");
    assert_eq!(key_args(&e), ("commands.data.merge.failed", vec![]));
    assert_eq!(g.storage("x:y").as_deref(), Some("{a:1}"));
    // 值一样、类型不一样算改变。
    assert_eq!(g.ok("data modify storage x:y a set value 1b"), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some("{a:1b}"));
}

// ---------------- data modify 的 compute 来源 ----------------
// openspec 变更 commands-online。「没加载的位置」要有没加载的区块，在 `crates/game/tests/scenario/commands_online.rs`。

/// 能力 commands-core / data modify 的 compute 来源 / 写进存储
///
/// 直接写的数前面带 `+`：单写 `7` 是名字 `minecraft:7`（`ResourceOrIdArgument`），见 `compute.rs` 的 `bare_number_is_a_name`。
#[test]
fn compute_source_writes_int_and_float() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("data modify storage x:y a set compute default integer +7"), 1);
    assert_eq!(g.feedback("data modify storage x:y b set compute default float +1.5"), ["commands.data.storage.modified(x:y)"]);
    assert_eq!(g.storage("x:y").as_deref(), Some("{a:7,b:1.5f}"));
    // 写的是哪种就是哪种：整的浮点数还是 float
    g.ok("data modify storage x:y b set compute default float +2");
    assert_eq!(g.storage("x:y").as_deref(), Some("{a:7,b:2.0f}"));

    // 别的操作也能用；`merge` 要的是复合标签
    g.ok("data merge storage x:l {l:[1]}");
    g.ok("data modify storage x:l l append compute default integer +3");
    g.ok("data modify storage x:l l insert 0 compute default integer +2");
    assert_eq!(g.storage("x:l").as_deref(), Some("{l:[2,1,3]}"));
    let e = error(&mut g, "data modify storage x:l l merge compute default integer +7");
    assert_eq!(key_args(&e), ("commands.data.modify.expected_object", vec!["7"]));
}

/// 能力 commands-core / data modify 的 compute 来源 / 算不出来
#[test]
fn compute_source_falls_back_to_zero() {
    let mut g = CommandGame::new();
    g.ok("data merge storage x:y {c:5,d:5.0f}");
    assert_eq!(g.ok(r#"data modify storage x:y c set compute default integer {type:"minecraft:div",left:1,right:0}"#), 1);
    // 浮点除以 0 是无穷大，不是有限数
    assert_eq!(g.ok(r#"data modify storage x:y d set compute default float {type:"minecraft:div",left:1,right:0}"#), 1);
    assert_eq!(g.storage("x:y").as_deref(), Some("{c:0,d:0.0f}"));
}

/// 能力 commands-core / data modify 的 compute 来源（需求正文：`block <位置>`、`entity <目标>`）
#[test]
fn compute_source_block_and_entity() {
    let mut g = CommandGame::new();
    // 玩家站在 y 64，脚下是石头，自己那一格是空气
    let stone = r#"{type:"minecraft:conditional",condition:{type:"minecraft:match_block",blocks:"minecraft:stone"},on_true:4,on_false:9}"#;
    g.ok(&format!("data modify storage x:y a set compute block ~ ~-1 ~ integer {stone}"));
    g.ok(&format!("data modify storage x:y b set compute block ~ ~ ~ float {stone}"));
    assert_eq!(g.storage("x:y").as_deref(), Some("{a:4,b:9.0f}"));

    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let name = g.mob_name(pig);
    g.ok("scoreboard objectives add t dummy");
    g.ok(&format!("scoreboard players set {name} t 9"));
    g.ok("scoreboard players set @s t 5");
    // `this` 是执行者，选到的那个是 `target_entity`
    for (key, who) in [("t", "target_entity"), ("m", "this")] {
        g.ok(&format!(r#"data modify storage x:e {key} set compute entity @e[type=pig,limit=1] integer {{type:"minecraft:score",target:"{who}",score:"t"}}"#));
    }
    assert_eq!(g.storage("x:e").as_deref(), Some("{m:5,t:9}"));

    let e = error(&mut g, "data modify storage x:e t set compute entity @e[type=cow,limit=1] integer +7");
    assert_eq!(key_args(&e), ("argument.entity.notfound.entity", vec![]));
    assert_eq!(g.storage("x:e").as_deref(), Some("{m:5,t:9}"), "报错时存储不变");
}

// ---------------- 记分板 ----------------

/// 能力 commands-core / 记分板 / 建、改、读
#[test]
fn scoreboard_add_change_get() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    assert_eq!(g.commands.scoreboard.objective("t").map(|o| o.criteria.as_str()), Some("dummy"));
    assert_eq!(g.score("a", "t"), None);
    g.ok("scoreboard players set a t 5");
    assert_eq!(g.score("a", "t"), Some(5));
    g.ok("scoreboard players add a t 3");
    assert_eq!(g.score("a", "t"), Some(8));
    g.ok("scoreboard players remove a t 1");
    assert_eq!(g.ok("scoreboard players get a t"), 7);

    let e = error(&mut g, "scoreboard objectives add t dummy");
    assert_eq!(key_args(&e), ("commands.scoreboard.objectives.add.duplicate", vec![]));
    // 报错的那次没有把分数清掉。
    assert_eq!(g.score("a", "t"), Some(7));
}

/// 能力 commands-core / 记分板 / 运算
#[test]
fn scoreboard_operations() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    // (运算, 之后的 a, 之后的 b)
    for (op, a, b) in [("/=", -4, 2), ("%=", 1, 2), ("*=", -14, 2), ("<", -7, 2), (">", 2, 2), ("><", 2, -7)] {
        g.ok("scoreboard players set a t -7");
        g.ok("scoreboard players set b t 2");
        assert_eq!(g.ok(&format!("scoreboard players operation a t {op} b t")), a, "{op} 的返回值");
        assert_eq!((g.score("a", "t"), g.score("b", "t")), (Some(a), Some(b)), "{op} 之后的 a、b");
    }

    g.ok("scoreboard players set a t -7");
    g.ok("scoreboard players set b t 0");
    let e = error(&mut g, "scoreboard players operation a t /= b t");
    assert_eq!(key_args(&e), ("arguments.operation.div0", vec![]));
    assert_eq!(g.score("a", "t"), Some(-7));
}

/// 能力 commands-core / 记分板 / 没有这个记分项、没有分数
#[test]
fn scoreboard_unknown_objective_and_score() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add t dummy");
    let e = error(&mut g, "scoreboard players set a nope 1");
    assert_eq!(key_args(&e), ("arguments.objective.notFound", vec!["nope"]));
    assert!(g.commands.scoreboard.objective("nope").is_none());
    // 参数的次序是记分项、名字（`ERROR_NO_VALUE`）。
    let e = error(&mut g, "scoreboard players get nobody t");
    assert_eq!(key_args(&e), ("commands.scoreboard.players.get.null", vec!["t", "nobody"]));
    // 读一次不会记下 0 分。
    assert_eq!(g.score("nobody", "t"), None);
}

/// 能力 commands-core / 记分板 / 实体的分数
#[test]
fn scoreboard_entity_scores() {
    let mut g = CommandGame::new();
    let pigs = [g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5)), g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5))];
    let cow = g.mob(Kind::Cow, DVec3::new(-3.5, 64.0, 0.5));
    g.ok("scoreboard objectives add t dummy");
    g.ok("scoreboard players set @e[type=pig] t 4");
    let (pig_names, cow_name) = (pigs.map(|p| g.mob_name(p)), g.mob_name(cow));
    assert_eq!(pig_names.each_ref().map(|p| g.score(p, "t")), [Some(4), Some(4)]);
    g.ok("execute as @e[type=pig,limit=1] run scoreboard players add @s t 1");
    let mut scores = pig_names.each_ref().map(|p| g.score(p, "t"));
    scores.sort();
    assert_eq!(scores, [Some(4), Some(5)]);
    assert_eq!(g.score(&cow_name, "t"), None);
    assert_eq!(g.score(PLAYER_NAME, "t"), None);
}

// ---------------- 实体标签 ----------------

/// 能力 commands-core / 实体标签 / 加、减、列
#[test]
fn tag_add_remove_list() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("tag @s add a"), 1);
    let e = error(&mut g, "tag @s add a");
    assert_eq!(key_args(&e), ("commands.tag.add.failed", vec![]));
    assert_eq!(g.ok("tag @s list"), 1);
    assert_eq!(g.feedback("tag @s list"), [format!("commands.tag.list.single.success({PLAYER_NAME}, 1, a)")]);
    assert_eq!(g.ok("tag @s remove a"), 1);
    let e = error(&mut g, "tag @s remove a");
    assert_eq!(key_args(&e), ("commands.tag.remove.failed", vec![]));
    // 一个标签也不剩：成功，返回 0。
    assert_eq!(g.run("tag @s list").results, [(true, 0)]);
}

/// 能力 commands-core / 实体标签 / 召唤时带标签
#[test]
fn summon_with_tags() {
    let mut g = CommandGame::new();
    // 没有标签的、只有一个标签的都不该选到。
    let plain = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let half = g.mob(Kind::Pig, DVec3::new(6.5, 64.0, 0.5));
    g.ok("tag @e[type=pig,x=6.5,y=64,z=0.5,distance=..1] add m");

    g.ok(r#"summon pig ~ ~ ~ {Tags:["m","n"]}"#);
    let new: Vec<(u32, Kind)> = g.host.game.mobs.list.iter().filter(|m| m.id != plain && m.id != half).map(|m| (m.id, m.kind)).collect();
    let [(pig, Kind::Pig)] = new[..] else { panic!("召唤出来的不是一头猪：{new:?}") };

    g.ok("scoreboard objectives add t dummy");
    g.ok("execute as @e[tag=m,tag=n] run scoreboard players add @s t 1");
    let mob_names = [pig, plain, half].map(|m| g.mob_name(m));
    assert_eq!(mob_names.each_ref().map(|m| g.score(m, "t")), [Some(1), None, None]);
    assert_eq!(g.score(PLAYER_NAME, "t"), None);
    assert_eq!(g.ok("tag @e[tag=m,tag=n] list"), 2);
    // 实体的 NBT 里的 Tags 就是这些标签。这里还有一头只带 m 的猪，所以两个标签都写上才选得准。
    assert_eq!(g.feedback("data get entity @e[tag=m,tag=n,limit=1] Tags"), [r#"commands.data.entity.query(entity.minecraft.pig, ["m", "n"])"#]);
}

// ---------------- 引擎没有的内容 ----------------

/// 能力 commands-core / 引擎没有的内容 / 列为缺
#[test]
fn missing_content_is_listed() {
    let g = CommandGame::new();
    for line in ["summon zombie ~ ~ ~", "give @s enchanted_book", "setblock ~ ~ ~ grindstone", "fill ~ ~ ~ ~ ~ ~ grindstone"] {
        let m = missing(&g, line);
        assert!(!m.is_empty(), "{line} 没有列出缺的东西");
        assert!(m.iter().all(|s| !s.trim().is_empty()), "{line} 列出的是空字：{m:?}");
    }
    let m = missing(&g, "summon zombie ~ ~ ~");
    assert!(m.iter().any(|s| s.contains("zombie")), "没写缺的是哪种实体：{m:?}");
    // 对照：去掉缺的那部分，就什么也不缺。
    for line in [r#"summon pig ~ ~ ~ {Tags:["a"]}"#, "data get storage x:y Pos", "give @s stone", "execute if block ~ ~ ~ chest"] {
        assert_eq!(missing(&g, line), Vec::<String>::new(), "{line} 不该缺东西");
    }
    // commands-entity-data 以后引擎有了的：命令实体、实体的 NBT、方块条件里的 NBT。
    // commands-items 以后：物品的组件，引擎用不上的也不算缺。
    for line in [
        r#"summon item_display ~ ~ ~ {Tags:["a"]}"#,
        "data get entity @s Pos",
        "execute if block ~ ~ ~ chest{Items:[]}",
        r#"give @s stone[custom_name="x"]"#,
        r#"give @s stone[item_model="a:b"]"#,
    ] {
        assert_eq!(missing(&g, line), Vec::<String>::new(), "{line} 不该缺东西");
    }
}

/// 能力 commands-core / 引擎没有的内容 / 执行时
#[test]
fn missing_content_when_executed() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(r#"give @s stone[custom_name="x"] 2"#), 1);
    let got: Vec<_> = g.host.items.iter().flatten().copied().collect();
    // 组件原样带上：叫 x。
    assert_eq!(got, [Stack { title: title_id("x"), ..stack("stone", 2) }]);

    for line in ["summon zombie ~ ~ ~", "setblock ~ ~ ~ grindstone"] {
        let what = missing(&g, line);
        assert!(!what.is_empty(), "{line} 没有列出缺的东西");
        let e = error(&mut g, line);
        let text = e.message.render(&|key, args| format!("{key} {}", args.join(" ")));
        assert!(what.iter().any(|w| text.contains(w.as_str())), "说明 {text:?} 里没有缺的东西 {what:?}");
    }
}

/// 能力 commands-core / 引擎没有的内容 / 原版也没有
#[test]
fn unknown_even_in_vanilla() {
    let g = CommandGame::new();
    let e = g.commands.parse("summon minecraft:nosuch", PermissionLevel::Gamemasters).err().expect("解析过了");
    assert_eq!(key_args(&e), ("argument.resource.not_found", vec!["minecraft:nosuch", "minecraft:entity_type"]));
}
