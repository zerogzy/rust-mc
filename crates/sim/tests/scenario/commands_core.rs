//! 场景测试：commands-core 的前一半（openspec 变更 vanilla-commands，specs/commands-core/spec.md）。
//!
//! 管 5 条需求：命令树、execute 改执行者、execute 条件、execute store、目标选择器；一个场景一个测试。另外有「输出的命令」里
//! 的「粒子的参数」（openspec 变更 commands-items）。别的需求在别的文件。
//!
//! 用 `modtest::commandhost::CommandGame`：y < 64 是石头，其余空气，玩家在 (0.5, 64, 0.5)，生存模式，朝向 0。文字不翻译，
//! 反馈是 `键(参数…)`。出错的位置是第几个字，从 0 数，整行不带斜杠；规格没写数字的，照 26.3 源码里 `setCursor` 的地方数出来。

use glam::{DVec3, IVec3};
use modtest::commandhost::{CommandGame, text};
use modtest::{block, stack};
use sim::commands::Host;
use sim::hooks::command::{PLAYER_NAME, PermissionLevel};
use sim::level::Event;
use sim::mob::Kind;
use sim::particle::ParticleCmd;
use sim::player::GameMode;

// ---------------- 辅助 ----------------

fn pig(c: &mut CommandGame, x: f64, y: f64, z: f64) -> u32 {
    c.mob(Kind::Pig, DVec3::new(x, y, z))
}

fn near(a: DVec3, b: DVec3) -> bool {
    (a - b).abs().max_element() < 1e-6
}

/// 选择器选到的名字（生物是 [`CommandGame::mob_name`]），排过序。让选到的各自给自己加一分，看谁有分数。
fn pick(c: &mut CommandGame, selector: &str) -> Vec<String> {
    c.ok("scoreboard objectives add rmcpick dummy");
    let line = format!("execute as {selector} run scoreboard players add @s rmcpick 1");
    let o = c.run(&line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    let mut names: Vec<String> = c.commands.scoreboard.holders().filter(|n| c.score(n, "rmcpick").is_some()).cloned().collect();
    names.sort();
    assert!(names.iter().all(|n| c.score(n, "rmcpick") == Some(1)), "{selector} 把同一个选了几次");
    assert_eq!(o.results.len(), names.len(), "{selector} 执行的次数和选到的个数对不上");
    c.ok("scoreboard objectives remove rmcpick");
    names
}

/// 这几只生物的名字，排过序，和 [`pick`] 比。
fn names(c: &mut CommandGame, ids: &[u32]) -> Vec<String> {
    let mut v: Vec<String> = ids.iter().map(|id| c.mob_name(*id)).collect();
    v.sort();
    v
}

/// 执行一行，要报错，得到语言键和位置。
fn fail_at(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (String, Option<usize>) {
    let o = c.run_as(level, line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
    (e.key().unwrap_or("").to_string(), e.cursor())
}

const GM: PermissionLevel = PermissionLevel::Gamemasters;

// ---------------- 命令树 ----------------

/// 能力 commands-core / 需求：命令树 / 场景：重定向
#[test]
fn redirect_tp_is_teleport() {
    for name in ["tp", "teleport"] {
        let mut c = CommandGame::new();
        assert_eq!(c.ok(&format!("{name} @s 10 70 10")), 1, "{name}");
        let pos = c.host.game.player.pos;
        assert!(near(pos, DVec3::new(10.5, 70.0, 10.5)), "{name} 之后玩家在 {pos}");
    }
}

/// 能力 commands-core / 需求：命令树 / 场景：不认识的命令
#[test]
fn unknown_command() {
    let mut c = CommandGame::new();
    assert_eq!(fail_at(&mut c, GM, "nosuch 1"), ("command.unknown.command".to_string(), Some(0)));
}

/// 能力 commands-core / 需求：命令树 / 场景：参数不对
#[test]
fn bad_argument() {
    let mut c = CommandGame::new();
    // 先放一块别的：世界没变指它还在，不是碰巧是空气
    c.host.game.world.set(IVec3::new(0, 70, 0), block("gold_block"));
    assert_eq!(fail_at(&mut c, GM, "setblock 0 70 0 minecraft:nosuch"), ("argument.block.id.invalid".to_string(), Some(16)));
    assert_eq!(c.block(0, 70, 0), block("gold_block"));
}

/// 能力 commands-core / 需求：命令树 / 场景：权限不够
#[test]
fn no_permission() {
    let mut c = CommandGame::new();
    assert_eq!(fail_at(&mut c, PermissionLevel::All, "setblock 0 70 0 stone"), ("command.unknown.command".to_string(), Some(0)));
    assert!(c.is(0, 70, 0, "air"), "权限不够还是放了方块");
    // 同一行，2 级就行
    assert_eq!(c.ok("setblock 0 70 0 stone"), 1);
    assert!(c.is(0, 70, 0, "stone"));
}

/// 能力 commands-core / 需求：命令树 / 场景：补全
#[test]
fn suggestions() {
    let c = CommandGame::new();
    let execute = c.commands.suggest("execute ", GM);
    for word in ["as", "if", "run", "store"] {
        assert!(execute.iter().any(|s| s == word), "`execute ` 的补全里没有 {word}：{execute:?}");
    }
    let players = c.commands.suggest("scoreboard players ", GM);
    for word in ["set", "operation"] {
        assert!(players.iter().any(|s| s == word), "`scoreboard players ` 的补全里没有 {word}：{players:?}");
    }
    assert!(!players.iter().any(|s| s == "run"), "`scoreboard players ` 的补全里混进了 execute 的：{players:?}");
}

// ---------------- execute 改执行者 ----------------

/// 能力 commands-core / 需求：execute 改执行者 / 场景：分叉
#[test]
fn execute_as_forks() {
    let mut c = CommandGame::new();
    let pigs = [pig(&mut c, 3.5, 64.0, 0.5), pig(&mut c, 5.5, 64.0, 0.5), pig(&mut c, 7.5, 64.0, 0.5)];
    assert!(pick(&mut c, "@e[tag=x]").is_empty());
    let o = c.run("execute as @e[type=pig] run tag @s add x");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 1); 3]);
    // 不带 type：玩家没有被加上
    assert_eq!(pick(&mut c, "@e[tag=x]"), names(&mut c, &pigs));
}

/// 能力 commands-core / 需求：execute 改执行者 / 场景：as 不换位置
#[test]
fn execute_as_keeps_position() {
    let mut c = CommandGame::new();
    pig(&mut c, 20.5, 64.0, 20.5);
    c.ok("execute as @e[type=pig] run setblock ~ 80 ~ stone");
    assert!(c.is(0, 80, 0, "stone"), "as 之后位置应该还是玩家的");
    assert!(c.is(20, 80, 20, "air"), "as 把位置换成了猪的");
    c.ok("execute as @e[type=pig] at @s run setblock ~ 81 ~ stone");
    assert!(c.is(20, 81, 20, "stone"), "at @s 之后位置应该是猪的");
    assert!(c.is(0, 81, 0, "air"), "at @s 没有换位置");
}

/// 能力 commands-core / 需求：execute 改执行者 / 场景：位置、对齐
#[test]
fn execute_positioned_align() {
    let mut c = CommandGame::new();
    c.ok("execute positioned 5.7 90.2 -3.3 align xz run summon pig ~ ~ ~");
    let all: Vec<(Kind, DVec3)> = c.host.game.mobs.list.iter().map(|m| (m.kind, m.pos)).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0].0, Kind::Pig);
    assert!(near(all[0].1, DVec3::new(5.0, 90.2, -4.0)), "猪在 {}", all[0].1);
}

/// 能力 commands-core / 需求：execute 改执行者 / 场景：朝向和局部坐标
#[test]
fn execute_rotation_and_local_coordinates() {
    let mut c = CommandGame::new();
    // 玩家朝别处：结果只能来自 rotated、facing
    c.host.game.player.y_rot = 180.0;
    c.ok("execute positioned 0.0 100.0 0.0 rotated 0 0 run setblock ^ ^ ^3 stone");
    assert!(c.is(0, 100, 3, "stone"), "rotated 0 0 的前方是 +z");
    c.ok("execute positioned 0.0 110.0 0.0 facing 10.0 110.0 0.0 run setblock ^ ^ ^3 stone");
    assert!(c.is(3, 110, 0, "stone"), "facing 10 110 0 的前方是 +x");
}

/// 能力 commands-core / 需求：execute 改执行者 / 场景：一个都没选到
#[test]
fn execute_as_nobody() {
    let mut c = CommandGame::new();
    let line = "execute as @e[type=pig] run say hi";
    let o = c.run(line);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(o.results.is_empty(), "{:?}", o.results);
    assert!(o.feedback.is_empty(), "{:?}", o.feedback);
    assert!(c.host.chat.is_empty(), "{:?}", c.host.chat);
    // 有猪时同一行会执行
    pig(&mut c, 3.5, 64.0, 0.5);
    assert_eq!(c.run(line).results.len(), 1);
    assert_eq!(c.host.chat.len(), 1, "{:?}", c.host.chat);
}

// ---------------- execute 条件 ----------------

const PASS: &str = "commands.execute.conditional.pass";
const FAIL: &str = "commands.execute.conditional.fail";

/// 条件在行尾、通过：返回 1，反馈 `pass`。
fn passes(c: &mut CommandGame, line: &str) {
    let o = c.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, 1)], "{line}");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), [PASS], "{line}");
}

/// 能力 commands-core / 需求：execute 条件 / 场景：当场看到上一条命令的改动
#[test]
fn condition_sees_previous_command() {
    let mut c = CommandGame::new();
    c.write_function(
        "t:f",
        "execute if block 0 70 0 gold_block run setblock 0 72 0 stone\n\
         setblock 0 70 0 gold_block\n\
         execute if block 0 70 0 gold_block run setblock 0 71 0 stone\n",
    );
    c.reload();
    let o = c.run("function t:f");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(c.is(0, 70, 0, "gold_block"));
    assert!(c.is(0, 71, 0, "stone"), "后一行没看到前一行放的方块");
    assert!(c.is(0, 72, 0, "air"), "放金块之前条件就通过了");
}

/// 能力 commands-core / 需求：execute 条件 / 场景：方块状态和标签
#[test]
fn condition_block_state_and_tag() {
    let mut c = CommandGame::new();
    let furnace = world::blocks::reg().with(block("furnace"), "facing", "north");
    assert!(world::blocks::reg().is(furnace, "facing", "north"));
    c.host.game.world.set(IVec3::new(0, 70, 0), furnace);
    c.host.game.world.set(IVec3::new(0, 71, 0), block("oak_log"));
    passes(&mut c, "execute if block 0 70 0 furnace[facing=north]");
    assert_eq!(c.fail("execute if block 0 70 0 furnace[facing=south]"), FAIL);
    passes(&mut c, "execute if block 0 71 0 #minecraft:logs");
    // 标签真的在查：熔炉不是原木
    assert_eq!(c.fail("execute if block 0 70 0 #minecraft:logs"), FAIL);
}

/// 能力 commands-core / 需求：execute 条件 / 场景：分数
#[test]
fn condition_score() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    c.commands.scoreboard.set("a", "t", 5);
    c.commands.scoreboard.set("b", "t", 7);
    passes(&mut c, "execute if score a t < b t");
    assert_eq!(c.fail("execute if score a t matches 6.."), FAIL);
    passes(&mut c, "execute unless score nobody t matches 0..");
    assert_eq!(c.score("nobody", "t"), None, "查分数不该建出分数");
}

/// 能力 commands-core / 需求：execute 条件 / 场景：行尾计数
#[test]
fn condition_count_at_end() {
    let mut c = CommandGame::new();
    for x in [3.5, 5.5, 7.5] {
        pig(&mut c, x, 64.0, 0.5);
    }
    let o = c.run("execute if entity @e[type=pig]");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 3)]);
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), ["commands.execute.conditional.pass_count(3)"]);

    let e = c.run("execute unless entity @e[type=pig]").error.expect("有猪，unless 要报错");
    assert_eq!(e.key(), Some("commands.execute.conditional.fail_count"));
    assert_eq!(e.args(), ["3"]);
}

/// 能力 commands-core / 需求：execute 条件 / 场景：主手物品
#[test]
fn condition_mainhand_items() {
    let mut c = CommandGame::new();
    let slot = c.host.selected();
    c.host.set_slot(slot, Some(stack("diamond", 3)));
    // 别的格子里的不算
    c.host.set_slot(slot + 1, Some(stack("diamond", 5)));
    let o = c.run("execute if items entity @s weapon.mainhand diamond");
    assert!(o.error.is_none(), "{:?}", o.error);
    assert_eq!(o.results, [(true, 3)]);
    assert_eq!(c.fail("execute if items entity @s weapon.mainhand stone"), FAIL);
}

/// 能力 commands-core / 需求：execute 条件 / 场景：箱子里的物品
#[test]
fn condition_chest_items() {
    let mut c = CommandGame::new();
    c.ok(r#"setblock 2 70 2 chest{Items:[{Slot:0b,id:"minecraft:stone",count:5},{Slot:7b,id:"minecraft:dirt",count:2}]}"#);
    assert_eq!(c.ok("execute if items block 2 70 2 container.* stone"), 5);
    assert_eq!(c.ok("execute if items block 2 70 2 container.* *"), 7);
    assert_eq!(c.fail("execute if items block 2 70 2 container.* diamond"), FAIL);
    let e = c.run("execute if items block 0 60 0 container.* *").error.expect("石头不是容器");
    assert_eq!((e.key(), e.args()), (Some("commands.item.source.not_a_container"), &["0", "60", "0"].map(String::from)[..]));
}

/// 能力 commands-core / 需求：execute 条件 / 场景：谓词
#[test]
fn condition_predicate() {
    let mut c = CommandGame::new();
    c.write("data/t/predicate/wet.json", r##"{"type":"minecraft:location_check","predicate":{"fluid":{"fluids":"#minecraft:water"}}}"##);
    c.reload();
    // 玩家站在 (0, 64, 0) 这一格
    assert_eq!(c.fail("execute if predicate t:wet"), FAIL, "在空气里");
    c.host.game.world.set(IVec3::new(0, 64, 0), block("water"));
    passes(&mut c, "execute if predicate t:wet");
    assert_eq!(c.fail("execute unless predicate t:wet"), FAIL);
    assert_eq!(c.fail("execute positioned 0 80 0 if predicate t:wet"), FAIL, "看的是执行的位置");

    passes(&mut c, r#"execute if predicate {type:"random_chance",chance:1}"#);
    assert_eq!(c.fail(r#"execute if predicate {type:"random_chance",chance:0}"#), FAIL);
    assert_eq!(c.fail("execute if predicate t:nosuch"), "argument.resource_or_id.no_such_element");
    assert_eq!(c.fail(r#"execute if predicate {type:"nosuch"}"#), "argument.resource_or_id.failed_to_parse");
}

// ---------------- execute store ----------------

/// 能力 commands-core / 需求：execute store / 场景：存进记分板
#[test]
fn store_into_score() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    // 先给别的数：0 要是写进去的，不是本来就没有
    c.commands.scoreboard.set("s", "t", 9);
    c.ok("execute store result score n t run fill 0 70 0 2 70 0 stone");
    assert_eq!(c.score("n", "t"), Some(3));
    assert!((0..3).all(|x| c.is(x, 70, 0, "stone")));

    let o = c.run("execute store success score s t run setblock 0 70 0 stone");
    assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("commands.setblock.failed"));
    assert_eq!(c.score("s", "t"), Some(0));
}

/// 能力 commands-core / 需求：execute store / 场景：存进命令存储
#[test]
fn store_into_storage() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    c.commands.scoreboard.set("a", "t", 7);
    assert_eq!(c.storage("x:y"), None);
    c.ok("execute store result storage x:y v.w double 0.5 run scoreboard players get a t");
    assert_eq!(c.storage("x:y").as_deref(), Some("{v:{w:3.5d}}"));
}

// ---------------- 目标选择器 ----------------

/// 能力 commands-core / 需求：目标选择器 / 场景：距离、个数、次序
#[test]
fn selector_distance_limit_sort() {
    let mut c = CommandGame::new();
    // 放的次序和远近不一样：不能靠次序碰对
    let p5 = pig(&mut c, 5.5, 64.0, 0.5);
    let p9 = pig(&mut c, 9.5, 64.0, 0.5);
    let p2 = pig(&mut c, 2.5, 64.0, 0.5);
    assert_eq!(pick(&mut c, "@e[type=pig,distance=..6]"), names(&mut c, &[p2, p5]));
    assert_eq!(pick(&mut c, "@e[type=pig,sort=furthest,limit=1]"), names(&mut c, &[p9]));
    assert_eq!(pick(&mut c, "@n[type=pig]"), names(&mut c, &[p2]));
    assert_eq!(pick(&mut c, "@e[type=pig,distance=4..6]"), names(&mut c, &[p5]));
}

/// 能力 commands-core / 需求：目标选择器 / 场景：标签和取反
#[test]
fn selector_tags_and_negation() {
    let mut c = CommandGame::new();
    let a = pig(&mut c, 3.5, 64.0, 0.5);
    let ab = pig(&mut c, 6.5, 64.0, 0.5);
    let none = pig(&mut c, 9.5, 64.0, 0.5);
    assert_eq!(c.ok("tag @e[type=pig,distance=..7] add a"), 2);
    assert_eq!(c.ok("tag @e[type=pig,distance=5..7] add b"), 1);
    assert_eq!(pick(&mut c, "@e[type=pig,tag=a,tag=!b]"), names(&mut c, &[a]));
    assert_eq!(pick(&mut c, "@e[type=pig,tag=]"), names(&mut c, &[none]));
    assert!(pick(&mut c, "@e[type=!pig,type=!player]").is_empty());
    assert_eq!(c.fail("tag @e[type=!pig,type=!player] add z"), "argument.entity.notfound.entity");
    // 对照：有两个标签的那头选得到；多一头牛，取反的就选到它
    assert_eq!(pick(&mut c, "@e[tag=a,tag=b]"), names(&mut c, &[ab]));
    let cow = c.mob(Kind::Cow, DVec3::new(12.5, 64.0, 0.5));
    assert_eq!(pick(&mut c, "@e[type=!pig,type=!player]"), names(&mut c, &[cow]));
}

/// 能力 commands-core / 需求：目标选择器 / 场景：体积
#[test]
fn selector_volume() {
    let mut c = CommandGame::new();
    let inside = pig(&mut c, 3.5, 64.0, 3.5);
    let outside = pig(&mut c, 8.5, 64.0, 3.5);
    assert_eq!(pick(&mut c, "@e[type=pig]"), names(&mut c, &[inside, outside]));
    assert_eq!(pick(&mut c, "@e[type=pig,x=2,y=64,z=2,dx=3,dy=1,dz=3]"), names(&mut c, &[inside]));
}

/// 能力 commands-core / 需求：目标选择器 / 场景：分数条件
#[test]
fn selector_scores() {
    let mut c = CommandGame::new();
    c.ok("scoreboard objectives add t dummy");
    c.commands.scoreboard.set(PLAYER_NAME, "t", 5);
    assert_eq!(pick(&mut c, "@a[scores={t=3..}]"), [PLAYER_NAME]);
    assert!(pick(&mut c, "@a[scores={t=..4}]").is_empty());
}

/// 能力 commands-core / 需求：目标选择器 / 场景：模式
#[test]
fn selector_gamemode() {
    let mut c = CommandGame::new();
    assert_eq!(pick(&mut c, "@a[gamemode=survival]"), [PLAYER_NAME]);
    assert!(pick(&mut c, "@a[gamemode=!survival]").is_empty());
    // 要玩家的命令选不到时报的是 player 那个键
    assert_eq!(c.fail("gamemode creative @a[gamemode=!survival]"), "argument.entity.notfound.player");
    assert_eq!(c.host.game.player.mode, GameMode::Survival);
    // 换了模式，两个结果对调
    c.host.game.player.mode = GameMode::Creative;
    assert!(pick(&mut c, "@a[gamemode=survival]").is_empty());
    assert_eq!(pick(&mut c, "@a[gamemode=!survival]"), [PLAYER_NAME]);
}

/// 能力 commands-core / 需求：目标选择器 / 场景：队伍条件
#[test]
fn selector_team_without_teams() {
    let mut c = CommandGame::new();
    assert_eq!(c.ok("execute if entity @a[team=]"), 1);
    assert_eq!(c.fail("execute if entity @a[team=r]"), "commands.execute.conditional.fail");
    // 取反对调；没有这个队不是错误
    assert_eq!(c.fail("execute if entity @a[team=!]"), "commands.execute.conditional.fail");
    assert_eq!(c.ok("execute if entity @a[team=!r]"), 1);
    assert_eq!(pick(&mut c, "@a[team=]"), [PLAYER_NAME]);
}

/// 能力 commands-core / 需求：目标选择器 / 场景：写错
#[test]
fn selector_errors() {
    let mut c = CommandGame::new();
    let p = pig(&mut c, 3.5, 64.0, 0.5);
    let health = c.host.game.player.vitals.health;
    // 位置照 EntitySelectorParser、EntitySelectorOptions：`@` 之后、条件名开头、值开头、第二个 type 的开头、行尾
    for (selector, key, at) in [
        ("@x", "argument.entity.selector.unknown", 6),
        ("@e[foo=1]", "argument.entity.options.unknown", 8),
        ("@e[limit=0]", "argument.entity.options.limit.toosmall", 14),
        ("@e[type=pig,type=cow]", "argument.entity.options.inapplicable", 17),
        ("@e[type=pig", "argument.entity.options.unterminated", 16),
    ] {
        assert_eq!(fail_at(&mut c, GM, &format!("kill {selector}")), (key.to_string(), Some(at)), "{selector}");
    }
    assert!(c.host.game.mobs.get(p).is_some_and(|m| m.alive()), "写错了还是杀了猪");
    assert_eq!(c.host.game.player.vitals.health, health);
}

// ---------------- 输出的命令：粒子的参数 ----------------

/// 执行一行 `particle`，正好放出一次粒子。
fn puff(c: &mut CommandGame, line: &str) -> ParticleCmd {
    c.events();
    assert_eq!(c.ok(line), 1, "{line}");
    let all: Vec<_> = c.events().into_iter().filter_map(|e| if let Event::Particles(p) = e { Some(p) } else { None }).collect();
    let [p] = all[..] else { panic!("{line} 应该正好放一次：{all:?}") };
    p
}

/// 能力 commands-core / 需求：输出的命令 / 场景：粒子的参数
#[test]
fn particle_options() {
    let mut c = CommandGame::new();
    let p = puff(&mut c, r#"particle block{block_state:"stone"} ~ ~ ~"#);
    assert_eq!((p.particle.as_str(), p.thing, p.color), ("minecraft:block", Some(block("stone")), None));
    // 带属性的方块状态（`BlockState.CODEC`）
    let p = puff(&mut c, r#"particle block{block_state:{id:"oak_log",properties:{axis:"x"}}} ~ ~ ~"#);
    assert_eq!(p.thing, Some(world::blocks::reg().with(block("oak_log"), "axis", "x")));
    let p = puff(&mut c, r#"particle item{item:"stone"} ~ ~ ~"#);
    assert_eq!((p.particle.as_str(), p.thing), ("minecraft:item", Some(stack("stone", 1).id)));

    // 颜色是一列 0..1 的数，或者一个整数；`ARGB.as8BitChannel` 是乘 255 往下取整
    let p = puff(&mut c, "particle dust{color:[1.0,0.5,0.0],scale:2} ~ ~ ~");
    assert_eq!((p.particle.as_str(), p.color, p.scale, p.thing), ("minecraft:dust", Some(0xFF_7F00), 2.0, None));
    let p = puff(&mut c, "particle dust{color:255,scale:0.5} ~ ~ ~");
    assert_eq!((p.color, p.scale), (Some(0x00_00FF), 0.5));

    // 少写、写错
    for bad in [
        "block",
        r#"block{block_state:"nosuch"}"#,
        "item",
        r#"item{item:"nosuch"}"#,
        "dust",
        "dust{color:[1.0,0.5,0.0]}",
        "dust{color:[1.0,0.5],scale:1}",
        "dust{color:[1.0,0.5,0.0],scale:5}",
    ] {
        c.events();
        assert_eq!(c.fail(&format!("particle {bad} ~ ~ ~")), "particle.invalidOptions", "{bad}");
        assert!(c.events().is_empty(), "{bad} 报了错还放了粒子");
    }
    assert_eq!(c.fail("particle nosuch ~ ~ ~"), "particle.notFound");
}
