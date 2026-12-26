//! 场景测试：commands-items 的「物品组件」「物品条件」（openspec 变更 commands-items，specs/commands-items/spec.md）。
//! 一个场景一个测试；「物品组件 / 随存档」要存世界，在客户端测。
//!
//! 用 `modtest::commandhost::CommandGame`：物品栏是空的，拿着的是 0 号格，文字不翻译。错误的语言键、参数和位置照原版 26.3
//! `commands/arguments/item/{ItemParser,ItemPredicateArgument,ComponentPredicateParser}`；位置从 0 数，整行不带斜杠。

use modtest::commandhost::{CommandGame, text};
use modtest::stack;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components::{get, of_stack};
use sim::hooks::command::{CommandError, PLAYER_NAME, PermissionLevel};
use sim::item::{Stack, title_text};

// ---------------- 辅助 ----------------

fn tag(s: &str) -> Tag {
    snbt::parse(s).unwrap_or_else(|e| panic!("{s} 不是 SNBT：{e:?}"))
}

/// 主栏里有东西的格子：(第几格, 东西)。
fn filled(g: &CommandGame) -> Vec<(usize, Stack)> {
    g.host.items.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i, s))).collect()
}

/// 主栏里有东西的格子：(第几格, 个数)。
fn counts(g: &CommandGame) -> Vec<(usize, u8)> {
    filled(g).iter().map(|(i, s)| (*i, s.count)).collect()
}

/// 解析一行，要报错。
fn parse_error(g: &CommandGame, line: &str) -> CommandError {
    g.commands.parse(line, PermissionLevel::Gamemasters).err().unwrap_or_else(|| panic!("{line} 解析过了"))
}

/// 解析一行，要过。
fn parses(g: &CommandGame, line: &str) {
    if let Err(e) = g.commands.parse(line, PermissionLevel::Gamemasters) {
        panic!("{line} 解析不过：{e:?}");
    }
}

/// 手里的东西符合条件：返回手里的个数 `n`。
fn holds(g: &mut CommandGame, test: &str, n: i32) {
    let line = format!("execute if items entity @s weapon {test}");
    let o = g.run(&line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, n)], "{line}");
    assert_eq!(o.feedback.iter().map(text).collect::<Vec<_>>(), [format!("commands.execute.conditional.pass_count({n})")], "{line}");
}

/// 手里的东西不符合条件。
fn holds_not(g: &mut CommandGame, test: &str) {
    let line = format!("execute if items entity @s weapon {test}");
    assert_eq!(g.fail(&line), "commands.execute.conditional.fail", "{line}");
}

// ---------------- 物品组件 ----------------

/// 能力 commands-items / 物品组件 / 给带组件的物品
#[test]
fn give_with_components() {
    let mut g = CommandGame::new();
    g.ok(r#"give @s stone[custom_name="x",lore=["a","b"],custom_data={k:1}] 2"#);
    let [(0, held)] = filled(&g)[..] else { panic!("应该只有手里那一格：{:?}", filled(&g)) };
    assert_eq!((held.name(), held.count, title_text(held.title)), ("stone", 2, "x"));

    // 正好三项，值和写的一样
    let want = r#"{"minecraft:custom_data": {k: 1}, "minecraft:custom_name": "x", "minecraft:lore": ["a", "b"]}"#;
    let line = "data get entity @s SelectedItem.components";
    assert_eq!(g.feedback(line), [format!("commands.data.entity.query({PLAYER_NAME}, {want})")]);
    assert_eq!(g.ok(line), 3);
}

/// 能力 commands-items / 物品组件 / 不同组件不叠
#[test]
fn different_components_do_not_stack() {
    let mut g = CommandGame::new();
    for k in [1, 2, 1] {
        g.ok(&format!("give @s stone[custom_data={{k:{k}}}]"));
    }
    assert_eq!(counts(&g), [(0, 2), (1, 1)]);
    let data: Vec<_> = filled(&g).iter().map(|(_, s)| get(s, "minecraft:custom_data")).collect();
    assert_eq!(data, [Some(tag("{k:1}")), Some(tag("{k:2}"))]);
    // 没有组件的也不和它们叠
    g.ok("give @s stone");
    assert_eq!(counts(&g), [(0, 2), (1, 1), (2, 1)]);
}

/// 能力 commands-items / 物品组件 / 最大堆叠数
#[test]
fn max_stack_size_splits() {
    let mut g = CommandGame::new();
    g.ok("give @s stone[max_stack_size=16] 20");
    assert_eq!(counts(&g), [(0, 16), (1, 4)]);
    assert!(filled(&g).iter().all(|(_, s)| s.name() == "stone" && s.max() == 16));

    // 对照：普通石头 20 个在一格里
    let mut g = CommandGame::new();
    g.ok("give @s stone 20");
    assert_eq!(counts(&g), [(0, 20)]);
}

/// 能力 commands-items / 物品组件 / 不可破坏
#[test]
fn unbreakable_does_not_wear() {
    let held = |line: &str| {
        let mut g = CommandGame::new();
        g.ok(line);
        g.host.items[0].expect("手里没有东西")
    };
    let hard = held("give @s iron_pickaxe[unbreakable={}]");
    assert_eq!(hard.name(), "iron_pickaxe");
    assert_eq!(hard.damage, 0);
    assert_eq!(hard.wear(1), Some(hard));
    assert_eq!(hard.wear(1000), Some(hard));

    // 对照：普通铁镐（耐久 250）会磨损、会坏
    let plain = held("give @s iron_pickaxe");
    assert_eq!(plain.wear(1), Some(Stack { damage: 1, ..plain }));
    assert_eq!(plain.wear(250), None);
}

/// 能力 commands-items / 物品组件 / 写错
#[test]
fn malformed_components() {
    let g = CommandGame::new();
    let e = parse_error(&g, "give @s stone[nosuch=1]");
    assert_eq!((e.key(), e.args(), e.cursor()), (Some("arguments.item.component.unknown"), &["minecraft:nosuch".to_string()][..], Some(14)));

    // 原版这个错误不带位置（`create`，不是 `createWithContext`）
    let e = parse_error(&g, r#"give @s stone[lore=["a"],lore=["b"]]"#);
    assert_eq!((e.key(), e.args(), e.cursor()), (Some("arguments.item.component.repeated"), &["minecraft:lore".to_string()][..], None));

    // 第二个参数是编解码器的说明，不比；位置在值的开头
    let e = parse_error(&g, "give @s stone[max_stack_size=0]");
    assert_eq!((e.key(), e.cursor()), (Some("arguments.item.component.malformed"), Some(29)));
    assert_eq!(e.args().len(), 2, "{:?}", e.args());
    assert_eq!(e.args()[0], "minecraft:max_stack_size");

    // 对照：改对就解析得过
    parses(&g, r#"give @s stone[lore=["a"]]"#);
    parses(&g, "give @s stone[max_stack_size=1]");
}

// ---------------- 物品条件 ----------------

/// 能力 commands-items / 物品条件 / 组件相等
#[test]
fn component_equality() {
    let mut g = CommandGame::new();
    g.ok("give @s stone[custom_data={a:1,b:2}]");
    holds_not(&mut g, "*[custom_data={a:1}]");
    holds(&mut g, "*[custom_data~{a:1}]", 1);
    holds(&mut g, "*[custom_data={a:1,b:2}]", 1);
    // 对照：`~` 也看值
    holds_not(&mut g, "*[custom_data~{a:2}]");
}

/// 能力 commands-items / 物品条件 / 默认组件
#[test]
fn default_components_count() {
    let mut g = CommandGame::new();
    g.host.items[0] = Some(stack("iron_pickaxe", 1));
    assert!(of_stack(&stack("iron_pickaxe", 1)).is_empty(), "铁镐应该没带组件");
    holds(&mut g, "*[max_damage]", 1);
    holds(&mut g, "*[max_stack_size=1]", 1);
    holds_not(&mut g, "*[food]");
    holds_not(&mut g, "*[max_stack_size=64]");

    // 对照：能吃的有 food，没有 max_damage
    g.host.items[0] = Some(stack("apple", 1));
    holds(&mut g, "*[food]", 1);
    holds_not(&mut g, "*[max_damage]");
}

/// 能力 commands-items / 物品条件 / 或和取反
#[test]
fn alternatives_and_negation() {
    let mut g = CommandGame::new();
    g.host.items[0] = Some(stack("stone", 3));
    holds(&mut g, "*[count=3|count=5]", 3);
    holds_not(&mut g, "*[!count=3]");
    holds(&mut g, "*[count~{min:2},!damage]", 3);

    // 对照：或的两边都不对、取反的不对、`,` 的任一边不对
    holds_not(&mut g, "*[count=4|count=5]");
    holds(&mut g, "*[!count=4]", 3);
    holds_not(&mut g, "*[count~{min:4},!damage]");
    holds_not(&mut g, "*[count~{min:2},damage]");
}

/// 能力 commands-items / 物品条件 / 清掉带组件的
#[test]
fn clear_only_matching_components() {
    let mut g = CommandGame::new();
    g.ok("give @s stone[custom_data={k:1}]");
    g.ok("give @s stone 5");
    assert_eq!(counts(&g), [(0, 1), (1, 5)]);
    // 不写条件时 6 个都算（个数写 0 只数不清）
    assert_eq!(g.ok("clear @s stone 0"), 6);

    assert_eq!(g.ok("clear @s stone[custom_data~{k:1}]"), 1);
    assert_eq!(filled(&g), [(1, stack("stone", 5))]);
}

/// 能力 commands-items / 物品条件 / 不认识的谓词
#[test]
fn unknown_predicate() {
    let g = CommandGame::new();
    let e = parse_error(&g, "clear @s *[nosuch~{}]");
    assert_eq!((e.key(), e.args()), (Some("arguments.item.predicate.unknown"), &["minecraft:nosuch".to_string()][..]));
    // 对照：认识的谓词解析得过
    parses(&g, "clear @s *[custom_data~{}]");
}
