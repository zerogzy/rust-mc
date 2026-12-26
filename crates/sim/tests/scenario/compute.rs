//! 场景测试：`compute` 命令和数值提供器（openspec 变更 commands-chat，specs/commands-chat/spec.md，design.md D5）。
//!
//! 管 2 条需求：「compute 命令」「数值提供器」。
//!
//! 用 `modtest::commandhost::CommandGame`：文字不翻译，是 `键(参数…)`。期望的数照 26.3 的 `ComputeCommand`、`LootContextSources`、
//! `world/level/storage/loot/providers/number`、`world/level/storage/loot/predicates`、`Mth` 手算，不照引擎的输出抄。
//! 场景「原版自带的」要读本机的官方 jar，在 `integration_mods/jar_vanilla_providers.rs`。

use glam::DVec3;
use modtest::commandhost::{CommandGame, text};
use sim::hooks::command::{CommandError, Feedback, PermissionLevel};
use sim::mob::Kind;
use std::collections::BTreeSet;
use world::log::Capture;

// ---------------- 辅助 ----------------

const NAMED: &str = "command.compute.result.named";
const UNNAMED: &str = "command.compute.result.unnamed";

/// 执行一行，要成功：没有错误，正好一个成功的结果、一条反馈。得到返回值和反馈的字。
fn go(g: &mut CommandGame, line: &str) -> (i32, String) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 的结果不是正好一个：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    assert_eq!(o.feedback.len(), 1, "{line} 的反馈不是正好一条：{:?}", o.feedback);
    (o.results[0].1, text(&o.feedback[0]))
}

/// 执行一行，要报错，不能有成功的结果和成功的反馈。
fn bad(g: &mut CommandGame, line: &str) -> CommandError {
    let o = g.run(line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?} {:?}", o.results, o.feedback));
    assert!(o.results.iter().all(|r| *r == (false, 0)), "{line} 报了错还有结果：{:?}", o.results);
    // 错误本身也是反馈（`sendFailure`），不能有成功的
    assert!(o.feedback.iter().all(|f| matches!(f, Feedback::Failure(_))), "{line} 报了错还有成功的反馈：{:?}", o.feedback);
    e
}

/// 直接写的提供器算不出来，得到 `invalid` 里写的原因。
fn invalid(g: &mut CommandGame, line: &str) -> String {
    let e = bad(g, line);
    assert_eq!(e.key(), Some("command.compute.result.unnamed.invalid"), "{line}：{e:?}");
    assert_eq!(e.args().len(), 1, "{line}：{e:?}");
    e.args()[0].clone()
}

fn exact(n: i32) -> (i32, String) {
    (n, format!("{UNNAMED}.exact({n})"))
}

fn rounded(from: &str, n: i32) -> (i32, String) {
    (n, format!("{UNNAMED}.rounded({from}, {n})"))
}

/// 谓词 `cond` 成不成立：成立是 1，不成立是 2。`source` 是 `default`、`block …`、`entity …`。
fn holds(g: &mut CommandGame, source: &str, cond: &str) -> bool {
    match go(g, &format!("compute {source} integer {{type:\"minecraft:conditional\",condition:{cond},on_true:1,on_false:2}}")).0 {
        1 => true,
        2 => false,
        n => panic!("{cond} 得到 {n}"),
    }
}

/// 一定成立、一定不成立的谓词。
const YES: &str = r#"{type:"minecraft:int_value_check",value:1,test:1}"#;
const NO: &str = r#"{type:"minecraft:int_value_check",value:1,test:2}"#;

// ---------------- compute 命令 ----------------

// commands-chat / compute 命令 / 直接写整数
#[test]
fn inline_integer() {
    let mut g = CommandGame::new();
    for p in [r#"{type:"minecraft:constant",value:7}"#, "+7"] {
        assert_eq!(go(&mut g, &format!("compute default integer {p}")), exact(7), "{p}");
    }
}

// commands-chat / compute 命令 / 单写一个数是名字
#[test]
fn bare_number_is_a_name() {
    let mut g = CommandGame::new();
    for (line, registry) in [("compute default integer 7", "minecraft:context_int_provider"), ("compute default float 7", "minecraft:context_float_provider")] {
        let e = bad(&mut g, line);
        assert_eq!(e.key(), Some("argument.resource_or_id.no_such_element"), "{line}");
        assert_eq!(e.args(), ["minecraft:7", registry], "{line}");
    }
}

// commands-chat / compute 命令 / 浮点取整
#[test]
fn float_is_floored() {
    let mut g = CommandGame::new();
    assert_eq!(go(&mut g, "compute default float +2.5"), rounded("2.5", 2));
    // 2.5 × 2 正好是 5，但比的是没乘倍数的 2.5
    assert_eq!(go(&mut g, "compute default float +2.5 2"), rounded("2.5", 5));
    assert_eq!(go(&mut g, "compute default float +3"), exact(3));
    // 往下取整，不是往 0（单写 `-2.5` 也是合格的名字，所以写成内容）
    assert_eq!(go(&mut g, r#"compute default float {type:"minecraft:constant",value:-2.5}"#), rounded("-2.5", -3));
}

// commands-chat / compute 命令 / 写名字
#[test]
fn named_provider() {
    let mut g = CommandGame::new();
    g.write("data/t/context_int_provider/n.json", r#"{"type":"minecraft:add","inputs":[3,4]}"#);
    g.write("data/t/context_float_provider/half.json", "2.5");
    g.write("data/t/context_int_provider/zero.json", r#"{"type":"minecraft:div","left":1,"right":0}"#);
    g.reload();
    assert_eq!(go(&mut g, "compute default integer t:n"), (7, format!("{NAMED}.exact(t:n, 7)")));
    assert_eq!(go(&mut g, "compute default float t:half"), (2, format!("{NAMED}.rounded(t:half, 2.5, 2)")));
    let e = bad(&mut g, "compute default integer t:zero");
    assert_eq!(e.key(), Some("command.compute.result.named.invalid"));
    assert_eq!(e.args(), ["t:zero", "/ by zero"]);
    // 两张表分开：整数的名字在浮点里没有
    assert_eq!(bad(&mut g, "compute default float t:n").key(), Some("argument.resource_or_id.no_such_element"));
    // 直接写的内容里也能引用名字
    assert_eq!(go(&mut g, r#"compute default integer {type:"minecraft:mul",inputs:["t:n",2]}"#), exact(14));
}

// commands-chat / compute 命令 / 算不出来
#[test]
fn invalid_result() {
    let mut g = CommandGame::new();
    let line = r#"compute default integer {type:"minecraft:div",left:1,right:0}"#;
    assert_eq!(invalid(&mut g, line), "/ by zero");
    // 返回 0：`store result` 把原来的 99 换成 0
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard players set #r a 99");
    g.run(&format!("execute store result score #r a run {line}"));
    assert_eq!(g.score("#r", "a"), Some(0));
}

// commands-chat / compute 命令 / 没有这个名字
#[test]
fn unknown_name() {
    let mut g = CommandGame::new();
    let e = bad(&mut g, "compute default integer t:nosuch");
    assert_eq!(e.key(), Some("argument.resource_or_id.no_such_element"));
    assert_eq!(e.args(), ["t:nosuch", "minecraft:context_int_provider"]);
}

// commands-chat / compute 命令 / 读分数
#[test]
fn reads_score() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard players set @s a 5");
    assert_eq!(go(&mut g, r#"compute entity @s integer {type:"minecraft:score",target:"this",score:"a"}"#), exact(5));
}

// commands-chat / compute 命令 / 边界：要 2 级
#[test]
fn needs_gamemaster() {
    let mut g = CommandGame::new();
    let o = g.run_as(PermissionLevel::Moderators, "compute default integer +7");
    assert_eq!(o.error.as_ref().and_then(|e| e.key()), Some("command.unknown.command"), "{o:?}");
    assert_eq!(go(&mut g, "compute default integer +7").0, 7);
}

// commands-chat / compute 命令 / 边界：default 来源
#[test]
fn source_default() {
    let mut g = CommandGame::new();
    assert_eq!(go(&mut g, "compute default integer +7"), exact(7));
    // 没有方块：`match_block` 不成立，不报错
    assert!(!holds(&mut g, "default", r#"{type:"minecraft:match_block"}"#));
    // 写坏的内容在解析时就报
    for p in [r#"{type:"minecraft:nosuch"}"#, r#"{type:"minecraft:add",inputs:[]}"#, r#"{type:"minecraft:abs"}"#, r#"{type:"minecraft:abs",input:"t:nosuch"}"#] {
        assert_eq!(bad(&mut g, &format!("compute default integer {p}")).key(), Some("argument.resource_or_id.failed_to_parse"), "{p}");
    }
}

// commands-chat / compute 命令 / 边界：block 来源
#[test]
fn source_block() {
    let mut g = CommandGame::new();
    let stone = r#"{type:"minecraft:match_block",blocks:"minecraft:stone"}"#;
    // 玩家站在 y 64，脚下是石头，自己那一格是空气
    assert!(holds(&mut g, "block ~ ~-1 ~", stone));
    assert!(!holds(&mut g, "block ~ ~ ~", stone));
    assert_eq!(go(&mut g, "compute block 0 63 0 float +2.5 2"), rounded("2.5", 5));
    assert_eq!(bad(&mut g, "compute block 0 100000 0 integer +7").key(), Some("argument.pos.outofworld"));
}

// commands-chat / compute 命令 / 边界：entity 来源
#[test]
fn source_entity() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add a dummy");
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let name = g.mob_name(pig);
    g.ok(&format!("scoreboard players set {name} a 9"));
    g.ok("scoreboard players set @s a 5");
    // `this` 是执行者，选到的那个是 `target_entity`
    let score = |who: &str| format!(r#"compute entity @e[type=minecraft:pig,limit=1] integer {{type:"minecraft:score",target:"{who}",score:"a"}}"#);
    assert_eq!(go(&mut g, &score("target_entity")), exact(9));
    assert_eq!(go(&mut g, &score("this")), exact(5));
    // 别的来源没有 `target_entity`，用 `fallback`
    assert_eq!(go(&mut g, r#"compute default integer {type:"minecraft:score",target:"target_entity",score:"a",fallback:3}"#), exact(3));

    assert_eq!(bad(&mut g, "compute entity @e[type=minecraft:cow,limit=1] integer +7").key(), Some("argument.entity.notfound.entity"));
    assert_eq!(bad(&mut g, "compute entity @e integer +7").key(), Some("argument.entity.toomany"));
}

// ---------------- 数值提供器 ----------------

/// `ContextFloatProviderTypes` 的 28 种。
const FLOATS: [&str; 28] = [
    "abs", "avg", "ceil", "conditional", "constant", "cos", "sub", "enchantment_level", "environment_attribute", "floor", "from_int", "length", "max", "min", "mod",
    "negate", "number_dispatcher", "pow", "mul", "div", "round", "sin", "sqrt", "storage", "add", "truncate", "uniform", "weighted_list",
];

/// `ContextIntProviderTypes` 的 23 种。
const INTS: [&str; 23] = [
    "abs", "avg", "binomial", "conditional", "constant", "sub", "environment_attribute", "from_float", "max", "min", "floor_mod", "floor_div", "mod", "div", "negate",
    "number_dispatcher", "pow", "mul", "score", "storage", "add", "uniform", "weighted_list",
];

/// 逐行算一遍：(种类, 别的字段, 期望的返回值和反馈)。每种都要有；维度属性单独测。
fn table(g: &mut CommandGame, kind: &str, all: &[&str], rows: &[(&str, String, (i32, String))]) {
    let mut wrong = Vec::new();
    for (ty, body, want) in rows {
        let p = format!("{{type:\"minecraft:{ty}\",{body}}}");
        let o = g.run(&format!("compute default {kind} {p}"));
        let got = (o.results.first().map_or(0, |r| r.1), o.feedback.first().map(text).unwrap_or_default());
        if o.error.is_some() || got != *want {
            wrong.push(format!("{kind} {p}：期望 {want:?}，实际 {got:?}，错误 {:?}", o.error.map(|e| e.message)));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
    let seen: BTreeSet<&str> = rows.iter().map(|r| r.0).chain(["environment_attribute"]).collect();
    assert_eq!(seen, all.iter().copied().collect(), "表里的种类和 26.3 的对不上");
}

// commands-chat / 数值提供器 / 边界：28 种浮点的算法
#[test]
fn every_float_provider() {
    let mut g = CommandGame::new();
    g.ok("data merge storage t:s {f:2.5f,i:3,text:\"x\",list:[1,2]}");
    let row = |ty: &'static str, body: &str, want: (i32, String)| (ty, body.to_string(), want);
    let rows = [
        row("abs", "input:-2.5", rounded("2.5", 2)),
        // 7.5 / 3
        row("avg", "inputs:[1,2,4.5]", rounded("2.5", 2)),
        row("ceil", "input:2.1", exact(3)),
        row("ceil", "input:-2.5", exact(-2)),
        row("conditional", &format!("condition:{YES},on_true:4.5,on_false:9"), rounded("4.5", 4)),
        row("conditional", &format!("condition:{NO},on_true:4.5,on_false:9"), exact(9)),
        // `on_false` 不写是 0
        row("conditional", &format!("condition:{NO},on_true:4.5"), exact(0)),
        row("constant", "value:-2.5", rounded("-2.5", -3)),
        // 表的第 16384 格是 sin(π/2)
        row("cos", "input:0", exact(1)),
        row("sub", "left:5.5,right:2", rounded("3.5", 3)),
        // 命令里没有附魔等级，当 0 级：3 + 0.5 × (0 − 1)
        row("enchantment_level", r#"amount:{type:"minecraft:linear",base:3,per_level_above_first:0.5}"#, rounded("2.5", 2)),
        row("enchantment_level", "amount:4", exact(4)),
        // 0² + 1.5
        row("enchantment_level", r#"amount:{type:"minecraft:levels_squared",added:1.5}"#, rounded("1.5", 1)),
        row("enchantment_level", r#"amount:{type:"minecraft:fraction",numerator:3,denominator:2}"#, rounded("1.5", 1)),
        row("enchantment_level", r#"amount:{type:"minecraft:fraction",numerator:3,denominator:0}"#, exact(0)),
        row("enchantment_level", r#"amount:{type:"minecraft:clamped",value:9,min:0,max:4.5}"#, rounded("4.5", 4)),
        row("enchantment_level", r#"amount:{type:"minecraft:exponent",base:2,power:-1}"#, rounded("0.5", 0)),
        row("floor", "input:-2.5", exact(-3)),
        row("from_int", r#"input:{type:"minecraft:div",left:7,right:2}"#, exact(3)),
        row("length", "inputs:[3,4]", exact(5)),
        row("max", "inputs:[1.5,-2,2.5]", rounded("2.5", 2)),
        row("min", "inputs:[1.5,-2,2.5]", exact(-2)),
        // Java 的 %：符号跟左边
        row("mod", "left:-7.5,right:2", rounded("-1.5", -2)),
        row("negate", "input:2.5", rounded("-2.5", -3)),
        // 第一个满足的
        row("number_dispatcher", &format!("cases:[{{condition:{NO},value:1}},{{condition:{YES},value:2.5}},{{condition:{YES},value:3}}],default:4"), rounded("2.5", 2)),
        row("number_dispatcher", &format!("cases:[{{condition:{NO},value:1}}],default:4"), exact(4)),
        row("number_dispatcher", "cases:[]", exact(0)),
        row("pow", "base:2,exponent:-1", rounded("0.5", 0)),
        row("mul", "inputs:[1.5,2,-1]", exact(-3)),
        row("div", "left:7,right:2", rounded("3.5", 3)),
        // `Math.round`：正好一半的往上
        row("round", "input:2.5", exact(3)),
        row("round", "input:-2.5", exact(-2)),
        row("sin", "input:0", exact(0)),
        row("sqrt", "input:6.25", rounded("2.5", 2)),
        row("storage", r#"storage:"t:s",path:"f""#, rounded("2.5", 2)),
        row("storage", r#"storage:"t:s",path:"i""#, exact(3)),
        // 没有、不是数、不止一个：用 `fallback`，不写是 0
        row("storage", r#"storage:"t:s",path:"nosuch",fallback:1.5"#, rounded("1.5", 1)),
        row("storage", r#"storage:"t:s",path:"text",fallback:1.5"#, rounded("1.5", 1)),
        row("storage", r#"storage:"t:s",path:"list[]",fallback:1.5"#, rounded("1.5", 1)),
        row("storage", r#"storage:"t:nosuch",path:"f""#, exact(0)),
        row("add", "inputs:[1.5,2]", rounded("3.5", 3)),
        row("truncate", "input:-2.7", exact(-2)),
        row("truncate", "input:2.7", exact(2)),
        // 最小的不比最大的小：就是最小的
        row("uniform", "min:3,max:3", exact(3)),
        row("uniform", "min:5,max:1", exact(5)),
        row("weighted_list", "distribution:[{data:9,weight:0},{data:2.5,weight:1}]", rounded("2.5", 2)),
    ];
    table(&mut g, "float", &FLOATS, &rows);
}

// commands-chat / 数值提供器 / 边界：23 种整数的算法
#[test]
fn every_int_provider() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard players set #x a 11");
    g.ok("scoreboard players set @s a 5");
    g.ok("data merge storage t:s {d:-2.9d,big:4294967303L}");
    let row = |ty: &'static str, body: &str, want: i32| (ty, body.to_string(), exact(want));
    let rows = [
        row("abs", "input:-7", 7),
        // 往 0 取整：7/3、−5/2
        row("avg", "inputs:[1,2,4]", 2),
        row("avg", "inputs:[-7,2]", -2),
        // 加起来超出 int 也没事，用的是 long
        row("avg", "inputs:[2147483647,2147483647]", i32::MAX),
        // 随机数在 0（含）到 1（不含）
        row("binomial", "n:5,p:1", 5),
        row("binomial", "n:5,p:0", 0),
        row("binomial", "n:-1,p:1", 0),
        row("conditional", &format!("condition:{YES},on_true:4,on_false:9"), 4),
        row("conditional", &format!("condition:{NO},on_true:4"), 0),
        row("constant", "value:-7", -7),
        row("sub", "left:3,right:10", -7),
        // 往 0 取整
        row("from_float", "input:2.9", 2),
        row("from_float", "input:-2.9", -2),
        row("max", "inputs:[1,-2,3]", 3),
        row("min", "inputs:[1,-2,3]", -2),
        // 符号跟右边
        row("floor_mod", "left:7,right:-2", -1),
        row("floor_mod", "left:6,right:-2", 0),
        row("floor_div", "left:7,right:-2", -4),
        row("floor_div", "left:-6,right:2", -3),
        row("mod", "left:7,right:-2", 1),
        row("div", "left:7,right:-2", -3),
        // Java 的 /：最小的数除以 −1 绕回来，不报错
        row("div", "left:-2147483648,right:-1", i32::MIN),
        row("negate", "input:7", -7),
        row("number_dispatcher", &format!("cases:[{{condition:{NO},value:1}},{{condition:{YES},value:2}}],default:4"), 2),
        row("number_dispatcher", &format!("cases:[{{condition:{NO},value:1}}],default:4"), 4),
        row("number_dispatcher", "cases:[]", 0),
        row("pow", "base:2,exponent:10", 1024),
        row("pow", "base:-2,exponent:31", i32::MIN),
        row("mul", "inputs:[3,-4,5]", -60),
        row("score", r##"target:{type:"minecraft:fixed",name:"#x"},score:"a""##, 11),
        row("score", r#"target:{type:"minecraft:context",target:"this"},score:"a""#, 5),
        row("score", r##"target:{type:"minecraft:fixed",name:"#nosuch"},score:"a",fallback:8"##, 8),
        row("score", r#"target:"this",score:"nosuch""#, 0),
        // `Number.intValue`：双精度往 0 取整，长整数截掉高位（2^32 + 7）
        row("storage", r#"storage:"t:s",path:"d""#, -2),
        row("storage", r#"storage:"t:s",path:"big""#, 7),
        row("storage", r#"storage:"t:s",path:"nosuch",fallback:6"#, 6),
        row("add", "inputs:[3,4,-1]", 6),
        // 中间超出 int 没事，最后的放得下就行
        row("add", "inputs:[2147483647,1,-1]", i32::MAX),
        row("uniform", "min:3,max:3", 3),
        row("uniform", "min:5,max:1", 5),
        row("weighted_list", "distribution:[{data:9,weight:0},{data:2,weight:1}]", 2),
    ];
    table(&mut g, "integer", &INTS, &rows);
}

// commands-chat / 数值提供器 / 边界：维度属性。浮点的只认能变成浮点的，引擎还没有值，算到时是算不出来（design.md D5）；
// 26.3 没有整数的属性，整数的一律解析不了（`ints/EnvironmentAttributeValue.ATTRIBUTE_CODEC`）
#[test]
fn environment_attribute() {
    let mut g = CommandGame::new();
    let line = |kind: &str, id: &str| format!(r#"compute default {kind} {{type:"minecraft:environment_attribute",attribute:"minecraft:{id}"}}"#);
    for id in ["gameplay/sky_light_level", "visual/sun_angle"] {
        invalid(&mut g, &line("float", id));
        assert_eq!(bad(&mut g, &line("integer", id)).key(), Some("argument.resource_or_id.failed_to_parse"), "{id}");
    }
    // 没有的、是真假的、是颜色的
    for id in ["gameplay/nosuch", "gameplay/fast_lava", "visual/fog_color"] {
        assert_eq!(bad(&mut g, &line("float", id)).key(), Some("argument.resource_or_id.failed_to_parse"), "{id}");
    }
}

// commands-chat / 数值提供器 / 边界：正弦、余弦查 65536 格的表
#[test]
fn sine_uses_the_table() {
    let mut g = CommandGame::new();
    // 1 弧度是第 10430 格，sin(10430 / 10430.378350470453) = 0.84145139；真的 sin(1) = 0.84147098，会得到 841470
    assert_eq!(go(&mut g, r#"compute default float {type:"minecraft:sin",input:1} 1000000"#).0, 841451);
    // 第 26814 格，0.54033283；真的 cos(1) = 0.54030231，会得到 540302
    assert_eq!(go(&mut g, r#"compute default float {type:"minecraft:cos",input:1} 1000000"#).0, 540332);
}

// commands-chat / 数值提供器 / 边界：很大的浮点往下取整、去掉小数时不经过 int，往上取整和四舍五入经过
#[test]
fn big_floats() {
    let mut g = CommandGame::new();
    let run = |g: &mut CommandGame, ty: &str| go(g, &format!(r#"compute default float {{type:"minecraft:{ty}",input:3000000000.0}}"#));
    // `Mth.ceil`、`Math.round` 得到 int：2147483647 变成浮点是 2147483648，和结果变成的浮点相等
    for ty in ["ceil", "round"] {
        assert_eq!(run(&mut g, ty), exact(i32::MAX), "{ty}");
    }
    // `Truncate`、`Floor` 是 (float)Math.floor；命令最后的 Mth.floor 才夹到 int 的最大值
    for ty in ["truncate", "floor"] {
        assert_eq!(run(&mut g, ty), rounded("3.0E9", i32::MAX), "{ty}");
    }
}

// commands-chat / 数值提供器 / 整数溢出
#[test]
fn int_overflow() {
    let mut g = CommandGame::new();
    let mut why = |p: &str| invalid(&mut g, &format!("compute default integer {p}"));
    // `longToIntSafe`
    assert_eq!(why(r#"{type:"minecraft:add",inputs:[2147483647,1]}"#), "Value 2147483648 can't be safely converted to int");
    assert_eq!(why(r#"{type:"minecraft:mul",inputs:[65536,65536]}"#), "Value 4294967296 can't be safely converted to int");
    assert_eq!(why(r#"{type:"minecraft:from_float",input:3000000000.0}"#), "Value 3000000000 can't be safely converted to int");
    // `Math.…Exact`
    for p in [
        r#"{type:"minecraft:sub",left:-2147483648,right:1}"#,
        r#"{type:"minecraft:negate",input:-2147483648}"#,
        r#"{type:"minecraft:pow",base:2,exponent:31}"#,
        r#"{type:"minecraft:floor_div",left:-2147483648,right:-1}"#,
    ] {
        assert_eq!(why(p), "integer overflow", "{p}");
    }
    assert_eq!(why(r#"{type:"minecraft:abs",input:-2147483648}"#), "Overflow to represent absolute value of Integer.MIN_VALUE");
}

// commands-chat / 数值提供器 / 边界：除以 0、0 的 0 次方、负的次方
#[test]
fn int_arithmetic_errors() {
    let mut g = CommandGame::new();
    let mut why = |p: &str| invalid(&mut g, &format!("compute default integer {p}"));
    for ty in ["div", "mod", "floor_div", "floor_mod"] {
        assert_eq!(why(&format!(r#"{{type:"minecraft:{ty}",left:7,right:0}}"#)), "/ by zero", "{ty}");
    }
    assert_eq!(why(r#"{type:"minecraft:pow",base:0,exponent:0}"#), "Result of 0 to the power of 0 is undefined");
    why(r#"{type:"minecraft:pow",base:2,exponent:-1}"#);
    // 里层算不出来，外层也算不出来
    assert_eq!(why(r#"{type:"minecraft:max",inputs:[5,{type:"minecraft:div",left:1,right:0}]}"#), "/ by zero");
}

// commands-chat / 数值提供器 / 边界：浮点结果不是有限数
#[test]
fn float_not_finite() {
    let mut g = CommandGame::new();
    let zero_div = r#"{type:"minecraft:div",left:1,right:0}"#;
    for (p, want) in [
        (zero_div.to_string(), "Infinity"),
        (r#"{type:"minecraft:div",left:-1,right:0}"#.to_string(), "-Infinity"),
        (r#"{type:"minecraft:div",left:0,right:0}"#.to_string(), "NaN"),
        (r#"{type:"minecraft:mod",left:1,right:0}"#.to_string(), "NaN"),
        (r#"{type:"minecraft:pow",base:0,exponent:0}"#.to_string(), "NaN"),
        (r#"{type:"minecraft:sqrt",input:-1}"#.to_string(), "NaN"),
        // `Math.max`：有 NaN 就是 NaN
        (r#"{type:"minecraft:max",inputs:[1,{type:"minecraft:sqrt",input:-1}]}"#.to_string(), "NaN"),
        // 整数那边算不出来，换成浮点也算不出来
        (format!(r#"{{type:"minecraft:from_int",input:{zero_div}}}"#), "/ by zero"),
    ] {
        assert_eq!(invalid(&mut g, &format!("compute default float {p}")), want, "{p}");
    }
    // 中间是无穷、最后有限的照样算：1 / ∞ = 0
    assert_eq!(go(&mut g, &format!(r#"compute default float {{type:"minecraft:div",left:1,right:{zero_div}}}"#)), exact(0));
    // 换成整数、当概率用时要是有限数
    assert_eq!(invalid(&mut g, &format!(r#"compute default integer {{type:"minecraft:from_float",input:{zero_div}}}"#)), "Value Infinity can't be safely converted to int");
    assert_eq!(invalid(&mut g, &format!(r#"compute default integer {{type:"minecraft:binomial",n:3,p:{zero_div}}}"#)), "Invalid value: Infinity");
}

// commands-chat / 数值提供器 / 向下取整的除和余
#[test]
fn floor_div_and_mod() {
    let mut g = CommandGame::new();
    let got = ["floor_div", "floor_mod", "div", "mod"].map(|ty| go(&mut g, &format!(r#"compute default integer {{type:"minecraft:{ty}",left:-7,right:2}}"#)).0);
    assert_eq!(got, [-4, 1, -3, -1]);
}

// commands-chat / 数值提供器 / 随机的范围
#[test]
fn uniform_int_range() {
    let mut g = CommandGame::new();
    let seen: BTreeSet<i32> = (0..1000).map(|_| go(&mut g, r#"compute default integer {type:"minecraft:uniform",min:0,max:3}"#).0).collect();
    assert_eq!(seen, BTreeSet::from([0, 1, 2, 3]));
}

// commands-chat / 数值提供器 / 边界：别的随机：均匀的浮点、二项分布、按权重抽
#[test]
fn other_random_ranges() {
    let mut g = CommandGame::new();
    let mut many = |line: &str| -> Vec<i32> { (0..1000).map(|_| go(&mut g, line).0).collect() };
    // [2, 4) 乘 1000：不到 4000，两半都出现
    let v = many(r#"compute default float {type:"minecraft:uniform",min:2,max:4} 1000"#);
    assert!(v.iter().all(|v| (2000..4000).contains(v)), "{v:?}");
    assert!(v.iter().any(|v| *v < 3000) && v.iter().any(|v| *v >= 3000));
    // 2 次、一半：0、1、2 都出现
    let v: BTreeSet<i32> = many(r#"compute default integer {type:"minecraft:binomial",n:2,p:0.5}"#).into_iter().collect();
    assert_eq!(v, BTreeSet::from([0, 1, 2]));
    // 权重 3 比 1：平均 750 次，标准差 13.7，留 7 倍以上
    let v = many(r#"compute default integer {type:"minecraft:weighted_list",distribution:[{data:1,weight:3},{data:2,weight:1}]}"#);
    assert!(v.iter().all(|v| matches!(v, 1 | 2)));
    let ones = v.iter().filter(|v| **v == 1).count();
    assert!((650..850).contains(&ones), "1 出现 {ones} 次");
}

// commands-chat / 数值提供器 / 引用自己
#[test]
fn cycles_are_not_loaded() {
    let mut g = CommandGame::new();
    let file = |g: &CommandGame, name: &str, text: &str| g.write(&format!("data/t/context_int_provider/{name}.json"), text);
    file(&g, "a", r#"{"type":"minecraft:negate","input":"t:b"}"#);
    file(&g, "b", r#"{"type":"minecraft:negate","input":"t:a"}"#);
    file(&g, "c", r#"{"type":"minecraft:negate","input":-7}"#);
    // 另外几种坏的：直接引用自己、经过谓词绕回来、引用没有的、不是 json、内容不对
    file(&g, "self", r#"{"type":"minecraft:negate","input":"t:self"}"#);
    file(&g, "by_cond", r#"{"type":"minecraft:conditional","condition":"t:p","on_true":1}"#);
    g.write("data/t/predicate/p.json", r#"{"type":"minecraft:int_value_check","value":"t:by_cond","test":1}"#);
    file(&g, "missing", r#"{"type":"minecraft:negate","input":"t:nosuch"}"#);
    file(&g, "broken", "{");
    file(&g, "wrong", r#"{"type":"minecraft:nosuch"}"#);
    let log = Capture::start();
    g.reload();
    for name in ["a", "b", "self", "by_cond", "missing", "broken", "wrong"] {
        assert_eq!(bad(&mut g, &format!("compute default integer t:{name}")).key(), Some("argument.resource_or_id.no_such_element"), "{name}");
        assert!(log.has(&format!("t:{name} ")), "没有写 t:{name} 的日志：{:?}", log.lines());
    }
    assert_eq!(go(&mut g, "compute default integer t:c"), (7, format!("{NAMED}.exact(t:c, 7)")));
    assert_eq!(g.commands.providers(), [Vec::<&str>::new(), vec!["t:c"]]);
}

// commands-chat / 数值提供器 / 边界：后面的包盖掉前面的，名字能带目录
#[test]
fn later_pack_wins() {
    let mut g = CommandGame::new();
    g.write_pack("a", "data/t/context_int_provider/dir/n.json", "1");
    g.write_pack("b", "data/t/context_int_provider/dir/n.json", "2");
    g.reload();
    assert_eq!(go(&mut g, "compute default integer t:dir/n").0, 2);
}

// ---------------- 数值提供器里的谓词 ----------------

// commands-chat / 数值提供器 / 边界：谓词 all_of、any_of、inverted
#[test]
fn predicate_logic() {
    let mut g = CommandGame::new();
    for (a, b) in [(true, true), (true, false), (false, true), (false, false)] {
        let [x, y] = [a, b].map(|v| if v { YES } else { NO });
        assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:all_of",terms:[{x},{y}]}}"#)), a && b, "all_of {a} {b}");
        assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:any_of",terms:[{x},{y}]}}"#)), a || b, "any_of {a} {b}");
    }
    assert!(!holds(&mut g, "default", &format!(r#"{{type:"minecraft:inverted",term:{YES}}}"#)));
    assert!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:inverted",term:{NO}}}"#)));
}

// commands-chat / 数值提供器 / 边界：谓词写名字，和 random_chance
#[test]
fn predicate_by_name_and_chance() {
    let mut g = CommandGame::new();
    g.write("data/t/predicate/always.json", r#"{"type":"minecraft:random_chance","chance":1}"#);
    g.write("data/t/predicate/never.json", r#"{"type":"minecraft:random_chance","chance":0}"#);
    g.reload();
    for _ in 0..50 {
        assert!(holds(&mut g, "default", r#""t:always""#));
        assert!(!holds(&mut g, "default", r#""t:never""#));
    }
}

// commands-chat / 数值提供器 / 边界：谓词 match_block
#[test]
fn predicate_match_block() {
    let mut g = CommandGame::new();
    g.ok("setblock 2 64 2 minecraft:composter[level=3]");
    let at = "block 2 64 2";
    for (body, want) in [
        (r#"blocks:"minecraft:composter""#, true),
        (r#"blocks:"minecraft:furnace""#, false),
        (r#"blocks:["minecraft:furnace","minecraft:composter"]"#, true),
        (r#"state:{level:"3"}"#, true),
        (r#"state:{level:"4"}"#, false),
        (r#"blocks:"minecraft:furnace",state:{level:"3"}"#, false),
        // 范围两头都含，按数比
        (r#"state:{level:{min:"3",max:"3"}}"#, true),
        (r#"state:{level:{min:"4"}}"#, false),
        (r#"state:{level:{max:"2"}}"#, false),
        // 没有这个属性
        (r#"state:{lit:"true"}"#, false),
    ] {
        assert_eq!(holds(&mut g, at, &format!(r#"{{type:"minecraft:match_block",{body}}}"#)), want, "{body}");
    }
}

// commands-chat / 数值提供器 / 边界：谓词 time_check
#[test]
fn predicate_time_check() {
    let mut g = CommandGame::new();
    g.host.game.lv.clock = 30000;
    for (body, want) in [
        ("value:30000", true),
        ("value:6000", false),
        // 30000 % 24000
        ("period:24000L,value:6000", true),
        ("period:24000L,value:{min:0,max:6000}", true),
        ("period:24000L,value:{min:6001}", false),
    ] {
        assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:time_check",clock:"minecraft:overworld",{body}}}"#)), want, "{body}");
    }
}

// commands-chat / 数值提供器 / 边界：谓词 weather_check
#[test]
fn predicate_weather_check() {
    let mut g = CommandGame::new();
    // (雨的强度, 雷的强度) → 在下雨、在打雷（`Level.isRaining` 是大于 0.2，`isThundering` 是大于 0.9）
    for (rain, thunder, raining, thundering) in [(0.0, 0.0, false, false), (1.0, 0.0, true, false), (1.0, 1.0, true, true)] {
        let w = &mut g.host.game.lv.weather;
        (w.rain, w.thunder) = (rain, thunder);
        for want in [true, false] {
            assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:weather_check",raining:{want}}}"#)), raining == want, "raining:{want}，雨 {rain} 雷 {thunder}");
            assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:weather_check",thundering:{want}}}"#)), thundering == want, "thundering:{want}，雨 {rain} 雷 {thunder}");
        }
        // 两个都不写，什么天气都行
        assert!(holds(&mut g, "default", r#"{type:"minecraft:weather_check"}"#));
        // 两个都写，都要对
        assert_eq!(holds(&mut g, "default", r#"{type:"minecraft:weather_check",raining:true,thundering:false}"#), raining && !thundering);
    }
}

// commands-chat / 数值提供器 / 边界：谓词 int_value_check、float_value_check
#[test]
fn predicate_value_checks() {
    let mut g = CommandGame::new();
    let zero_div = r#"{type:"minecraft:div",left:1,right:0}"#;
    for (ty, value, test, want) in [
        ("int", "5", "5", true),
        ("int", "5", "4", false),
        // 两头都含
        ("int", "5", "{min:5,max:5}", true),
        ("int", "5", "{min:6}", false),
        ("int", "5", "{max:4}", false),
        ("int", "5", "{}", true),
        // 范围也是提供器
        ("int", "5", r#"{type:"minecraft:add",inputs:[2,3]}"#, true),
        ("int", "5", r#"{min:{type:"minecraft:add",inputs:[2,4]}}"#, false),
        ("float", "2.5", "2.5", true),
        ("float", "2.5", "2", false),
        ("float", "2.5", "{min:2.5,max:2.5}", true),
        ("float", "2.5", "{min:2.6}", false),
        ("float", "2.5", "{max:2.4}", false),
        // 谓词里用 `getInt`、`getFloat`：算不出来当 0
        ("int", zero_div, "0", true),
        ("float", zero_div, "0", true),
    ] {
        assert_eq!(holds(&mut g, "default", &format!(r#"{{type:"minecraft:{ty}_value_check",value:{value},test:{test}}}"#)), want, "{ty} {value} {test}");
    }
}

// commands-chat / 数值提供器 / 边界：谓词 entity_scores
#[test]
fn predicate_entity_scores() {
    let mut g = CommandGame::new();
    g.ok("scoreboard objectives add a dummy");
    g.ok("scoreboard objectives add b dummy");
    g.ok("scoreboard players set @s a 5");
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let name = g.mob_name(pig);
    g.ok(&format!("scoreboard players set {name} a 9"));
    let on_pig = "entity @e[type=minecraft:pig,limit=1]";
    for (source, who, scores, want) in [
        ("default", "this", "{a:5}", true),
        ("default", "this", "{a:{min:6}}", false),
        ("default", "this", "{}", true),
        // `b` 上没有分、没有 `c` 这一项
        ("default", "this", "{a:5,b:0}", false),
        ("default", "this", "{c:0}", false),
        (on_pig, "target_entity", "{a:9}", true),
        (on_pig, "this", "{a:9}", false),
        // 没有这个实体，`scores` 是空的也不成立
        ("default", "target_entity", "{}", false),
    ] {
        assert_eq!(holds(&mut g, source, &format!(r#"{{type:"minecraft:entity_scores",entity:"{who}",scores:{scores}}}"#)), want, "{source} {who} {scores}");
    }
}
