//! 场景测试：commands-items（openspec 变更 commands-items，specs/commands-items/spec.md）。一个场景至少一个测试。
//! 不在本文件的：「物品组件 / 随存档」要存世界，在客户端；「官方 jar 的表」「和原版一样」要官方 jar，在 `../integration_mods/jar_loot_tables.rs`；
//! 「只能合成学会的」要合成格，在 `crates/game/tests/scenario/limited_crafting.rs`。
//!
//! 用 `modtest::commandhost::CommandGame`：物品栏是空的，拿着的是 0 号格，文字不翻译，没有官方 jar。错误的语言键、参数和位置
//! 照原版 26.3 `commands/arguments/item/{ItemParser,ItemPredicateArgument,ComponentPredicateParser}`、
//! `commands/arguments/{SlotSourceArgument,ResourceOrIdArgument}`、`server/commands/{item/*,LootCommand,EnchantCommand,RecipeCommand}`；
//! 位置从 0 数，整行不带斜杠。

use glam::{DVec3, IVec3};
use modtest::commandhost::{CommandGame, error_args, text};
use modtest::stack;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components::{get, of_stack};
use sim::hooks::command::{CommandError, PLAYER_NAME, PermissionLevel};
use sim::item::Stack;
use sim::mob::Kind;

// ---------------- 辅助 ----------------

fn tag(s: &str) -> Tag {
    snbt::parse(s).unwrap_or_else(|e| panic!("{s} 不是 SNBT：{e:?}"))
}

/// 主栏里有东西的格子：(第几格, 东西)。
fn filled(g: &CommandGame) -> Vec<(usize, Stack)> {
    g.host.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s))).collect()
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
    let [(0, held)] = &filled(&g)[..] else { panic!("应该只有手里那一格：{:?}", filled(&g)) };
    assert_eq!((held.name(), held.count, held.title().as_str()), ("stone", 2, "x"));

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
        g.host.items[0].clone().expect("手里没有东西")
    };
    let hard = held("give @s iron_pickaxe[unbreakable={}]");
    assert_eq!(hard.name(), "iron_pickaxe");
    assert_eq!(hard.damage, 0);
    assert_eq!(hard.clone().wear(1), Some(hard.clone()));
    assert_eq!(hard.clone().wear(1000), Some(hard));

    // 对照：普通铁镐（耐久 250）会磨损、会坏
    let plain = held("give @s iron_pickaxe");
    assert_eq!(plain.clone().wear(1), Some(Stack { damage: 1, ..plain.clone() }));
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

/// 能力 commands-items / 物品条件 / 原版的物品标签（引擎的规则表里没有 `cluster_max_harvestables`）
#[test]
fn vanilla_item_tag_without_engine_use() {
    let mut g = CommandGame::new();
    g.host.items[0] = Some(stack("diamond_pickaxe", 1));
    holds(&mut g, "#cluster_max_harvestables", 1);
    holds(&mut g, "#pickaxes", 1);
    g.host.items[0] = Some(stack("diamond_axe", 1));
    holds_not(&mut g, "#cluster_max_harvestables");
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

// ---------------- 槽 ----------------

/// 执行一行，要报错，得到错误。
fn error(g: &mut CommandGame, line: &str) -> CommandError {
    let o = g.run(line);
    assert!(o.results.iter().all(|r| !r.0), "{line} 报错的同时又算成功：{o:?}");
    o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results))
}

/// 错误的语言键和参数。
fn key_args(e: &CommandError) -> (&str, Vec<&str>) {
    // 一个测试程序里漏掉几十个短字符串，换来断言好写
    (e.key().unwrap_or(""), error_args(e).into_iter().map(|s| &*s.leak()).collect())
}

/// 执行一行，要成功，得到（返回值，反馈）。
fn said(g: &mut CommandGame, line: &str) -> (i32, Vec<String>) {
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    let [(true, n)] = o.results[..] else { panic!("{line} 应该正好成功一次：{:?}", o.results) };
    (n, o.feedback.iter().map(text).collect())
}

/// 快捷栏前 `n` 格放上金块：看得出哪几格被碰过。
fn gold(g: &mut CommandGame, n: usize) {
    g.host.items = [const { None }; sim::commands::MAIN_SLOTS];
    g.host.items[..n].fill(Some(stack("gold_block", 1)));
}

/// (2, 70, 2) 的箱子里有东西的格子。
fn chest(g: &CommandGame) -> Vec<(usize, Stack)> {
    let b = g.host.game.lv.entities.get(&IVec3::new(2, 70, 2)).expect("(2, 70, 2) 没有方块实体");
    b.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s))).collect()
}

/// 数据包有表 `t:a`：一定掉 3 个石头。
fn with_table_a() -> CommandGame {
    let mut g = CommandGame::new();
    g.write("data/t/loot_table/a.json", TABLE_A);
    g.reload();
    g
}

const TABLE_A: &str = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#;

/// 能力 commands-items / 槽 / 末影箱
#[test]
fn ender_chest_slot() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok("item replace entity @s enderchest.3 with stone 2"), 1);
    let ender: Vec<_> = g.host.game.lv.ender.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s))).collect();
    assert_eq!(ender, [(3, stack("stone", 2))]);
    assert!(filled(&g).is_empty(), "不该放进主栏：{:?}", filled(&g));

    // 末影箱只有 27 格，没有 enderchest.27：当成槽来源的 id，也找不到
    let e = parse_error(&g, "item replace entity @s enderchest.27 with stone");
    assert_eq!(key_args(&e), ("argument.resource_or_id.no_such_element", vec!["minecraft:enderchest.27", "minecraft:slot_source"]));
}

/// 能力 commands-items / 槽 / 生物的装备
#[test]
fn mob_equipment_slot() {
    let mut g = CommandGame::new();
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let read = "data get entity @e[type=pig,limit=1] equipment.head.id";
    assert_eq!(g.fail(read), "arguments.nbtpath.nothing_found", "前提：头上没有东西");
    assert_eq!(g.ok("item replace entity @e[type=pig,limit=1] armor.head with stone"), 1);
    assert_eq!(g.feedback(read), [r#"commands.data.entity.query(entity.minecraft.pig, "minecraft:stone")"#]);

    // 真的穿上了：画面、护甲、掉落看的都是它身上那份
    let pig = |g: &CommandGame| g.host.game.mobs.list[0].item_by_slot(sim::mob::monster::EquipmentSlot::Head);
    assert_eq!(pig(&g).map(|s| s.name()), Some("stone"));

    // 是同一份：换成玩家的一个空格子以后 `data` 也读不到
    assert_eq!(g.ok("item replace entity @e[type=pig,limit=1] armor.head from entity @s hotbar.8"), 1);
    assert_eq!(g.fail(read), "arguments.nbtpath.nothing_found");
    assert_eq!(pig(&g), None);
    // 脚上只能穿能穿在脚上的（`LivingEntity.createEquipmentSlotAccess`）
    let e = error(&mut g, "item replace entity @e[type=pig,limit=1] armor.feet with stone");
    assert_eq!(key_args(&e), ("commands.item.target.failed.known_item", vec!["[minecraft:stone]"]));
}

/// 能力 commands-items / 槽 / 槽来源
#[test]
fn slot_sources() {
    let mut g = CommandGame::new();
    g.write("data/t/slot_source/stones.json", r#"{"type":"minecraft:filtered","item_filter":{"items":"minecraft:stone"},"slot_source":{"type":"minecraft:slot_range","slots":"hotbar.*"}}"#);
    g.reload();
    for (i, name) in ["stone", "dirt", "stone"].into_iter().enumerate() {
        g.host.items[i] = Some(stack(name, 1));
    }
    let filtered = |item: &str| format!(r#"{{type:"filtered",item_filter:{{items:"{item}"}},slot_source:{{type:"slot_range",slots:"hotbar.*"}}}}"#);
    let stones = filtered("stone");
    assert_eq!(g.ok(&format!(r#"execute if slots entity @s {{type:"limit_slots",limit:1,slot_source:{stones}}}"#)), 1);
    // 对照：不限个数是 2 格；数据包里的同一份也是；没有合适的就不通过
    assert_eq!(g.ok(&format!("execute if slots entity @s {stones}")), 2);
    assert_eq!(g.ok("execute if slots entity @s t:stones"), 2);
    assert_eq!(g.fail(&format!("execute if slots entity @s {}", filtered("diamond"))), "commands.execute.conditional.fail");
    assert_eq!(g.fail(r#"execute if slots entity @s {type:"empty"}"#), "commands.execute.conditional.fail");
    assert_eq!(g.fail(r#"execute if slots entity @s {type:"nosuch"}"#), "argument.resource_or_id.failed_to_parse");
}

// ---------------- 战利品表、谓词、修饰器从哪里读 ----------------

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 数据包的表
#[test]
fn table_from_datapack() {
    let mut g = with_table_a();
    assert_eq!(said(&mut g, "loot give @s loot t:a"), (1, vec!["commands.drop.success.single(3, [minecraft:stone])".to_string()]));
    assert_eq!(filled(&g), [(0, stack("stone", 3))]);

    // 后面的包盖前面的
    g.write_pack("zz", "data/t/loot_table/a.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:dirt"}]}]}"#);
    g.reload();
    g.host.items[0] = None;
    assert_eq!(g.ok("loot give @s loot t:a"), 1);
    assert_eq!(filled(&g), [(0, stack("dirt", 1))]);
}

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 写在命令里
#[test]
fn table_in_command() {
    let mut g = CommandGame::new();
    assert_eq!(g.ok(r#"loot give @s loot {pools:[{rolls:1,entries:[{type:"item",name:"dirt"}]}]}"#), 1);
    assert_eq!(filled(&g), [(0, stack("dirt", 1))]);
}

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 没有这张表
#[test]
fn no_such_table() {
    let g = with_table_a();
    let e = parse_error(&g, "loot give @s loot t:nosuch");
    assert_eq!(key_args(&e), ("argument.resource_or_id.no_such_element", vec!["t:nosuch", "minecraft:loot_table"]));
    let e = parse_error(&g, "loot give @s loot {pools:3}");
    assert_eq!(e.key(), Some("argument.resource_or_id.failed_to_parse"));
    // 没给官方 jar：原版的表当作没有
    let e = parse_error(&g, "loot give @s loot minecraft:chests/simple_dungeon");
    assert_eq!(e.key(), Some("argument.resource_or_id.no_such_element"));
    // 对照
    parses(&g, "loot give @s loot t:a");
    parses(&g, "loot give @s loot {pools:[]}");
}

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 一个文件写错
#[test]
fn bad_file_is_skipped() {
    let mut g = CommandGame::new();
    g.write("data/t/loot_table/a.json", TABLE_A);
    g.write("data/t/loot_table/rmc_bad.json", r#"{"pools":3}"#);
    g.write("data/t/loot_table/rmc_broken.json", r#"{"pools":"#);
    let log = world::log::Capture::start();
    g.reload();
    for name in ["rmc_bad", "rmc_broken"] {
        assert!(log.has(name), "没有写到 {name} 的警告：{:?}", log.lines());
        let e = parse_error(&g, &format!("loot give @s loot t:{name}"));
        assert_eq!(key_args(&e), ("argument.resource_or_id.no_such_element", vec![format!("t:{name}").as_str(), "minecraft:loot_table"]));
    }
    assert_eq!(g.ok("loot give @s loot t:a"), 1);
    assert_eq!(filled(&g), [(0, stack("stone", 3))]);
}

// ---------------- 战利品表怎么掷（「和原版一样」在 jar_loot_tables.rs） ----------------

/// 能力 commands-items / 战利品表怎么掷 / 函数写组件
#[test]
fn functions_write_components() {
    let mut g = CommandGame::new();
    g.write(
        "data/t/loot_table/named.json",
        r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone","modifier":[
            {"type":"minecraft:set_components","components":{"minecraft:lore":["l"]}},
            {"type":"minecraft:set_name","name":"n"},
            {"type":"minecraft:set_custom_data","tag":{"k":1}}
        ]}]}]}"#,
    );
    g.reload();
    assert_eq!(g.ok("loot give @s loot t:named"), 1);
    let [(0, held)] = &filled(&g)[..] else { panic!("应该只有手里那一格：{:?}", filled(&g)) };
    assert_eq!((held.name(), held.count, held.title().as_str()), ("stone", 1, "n"));
    assert_eq!(get(&held, "minecraft:lore"), Some(tag(r#"["l"]"#)));
    assert_eq!(get(&held, "minecraft:custom_data"), Some(tag("{k:1}")));
    // 正好这三样
    assert_eq!(g.ok("data get entity @s SelectedItem.components"), 3);
}

/// 能力 commands-items / 战利品表怎么掷 / 条件看实体和工具
#[test]
fn conditions_see_entity_and_tool() {
    let mut g = CommandGame::new();
    g.write(
        "data/minecraft/loot_table/blocks/stone.json",
        r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond"}],"condition":{"type":"minecraft:all_of","terms":[
            {"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:player"}},
            {"type":"minecraft:match_tool","predicate":{"predicates":{"minecraft:enchantments":[{"enchantments":"minecraft:silk_touch","levels":{"min":1}}]}}}
        ]}}]}"#,
    );
    g.reload();
    g.ok("setblock 0 70 0 stone");
    let silk = "mine 0 70 0 iron_axe[enchantments={silk_touch:1}]";
    assert_eq!(g.ok(&format!("loot give @s {silk}")), 1);
    assert_eq!(filled(&g), [(0, stack("diamond", 1))]);

    // 不带附魔：什么都不掉，不算报错
    assert_eq!(g.ok("loot give @s mine 0 70 0 iron_axe"), 0);
    assert_eq!(filled(&g), [(0, stack("diamond", 1))]);
    // 执行者是猪：工具对，实体不对
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    assert_eq!(g.ok(&format!("execute as @e[type=pig,limit=1] run loot give @a {silk}")), 0);
    assert_eq!(filled(&g), [(0, stack("diamond", 1))]);
}

/// 能力 commands-items / 战利品表怎么掷 / 绕回自己
#[test]
fn table_loops_back() {
    let mut g = CommandGame::new();
    g.write("data/t/loot_table/rmc_loop.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:loot_table","value":"t:rmc_loop"}]}]}"#);
    g.reload();
    let log = world::log::Capture::start();
    assert_eq!(g.ok("loot give @s loot t:rmc_loop"), 0);
    assert!(filled(&g).is_empty(), "{:?}", filled(&g));
    assert!(log.has("rmc_loop"), "没有绕回自己的警告：{:?}", log.lines());
}

// ---------------- item 命令 ----------------

/// 能力 commands-items / item 命令 / 放进槽
#[test]
fn item_replace_with() {
    let mut g = CommandGame::new();
    let want = format!("commands.item.entity.replace.success.single.known_item(1, {PLAYER_NAME}, [minecraft:stone])");
    assert_eq!(said(&mut g, "item replace entity @s hotbar.0 with stone 3"), (1, vec![want]));
    assert_eq!(filled(&g), [(0, stack("stone", 3))]);

    // 脚上穿不了石头：什么都没变
    let e = error(&mut g, "item replace entity @s armor.feet with stone");
    assert_eq!(key_args(&e), ("commands.item.target.failed.known_item", vec!["[minecraft:stone]"]));
    let e = error(&mut g, "item replace entity @s armor.feet from entity @s hotbar.0");
    assert_eq!(key_args(&e), ("commands.item.target.failed", vec![]));
    assert_eq!(g.host.game.armor, [const { None }; 4]);
}

/// 能力 commands-items / item 命令 / 放进槽（`with air` 是清空：`minecraft:air` 是原版的物品，造出来的一叠是空的）
#[test]
fn item_replace_with_air() {
    let mut g = CommandGame::new();
    g.host.items[0] = Some(stack("stone", 3));
    g.host.items[1] = Some(stack("dirt", 1));
    assert_eq!(g.ok("item replace entity @s hotbar.0 with air"), 1);
    assert_eq!(filled(&g), [(1, stack("dirt", 1))]);
    assert_eq!(key_args(&error(&mut g, "item replace entity @s hotbar.1 with air 2")), ("arguments.item.overstacked", vec!["minecraft:air", "1"]));
    assert_eq!(g.ok("give @s air"), 1);
    assert_eq!(filled(&g), [(1, stack("dirt", 1))]);
}

/// 能力 commands-items / item 命令 / 从箱子复制
#[test]
fn item_copy_from_chest() {
    let mut g = CommandGame::new();
    g.ok(r#"setblock 2 70 2 chest{Items:[{Slot:0b,id:"minecraft:stone",count:2},{Slot:1b,id:"minecraft:dirt",count:1}]}"#);
    let (stone, dirt) = (stack("stone", 2), stack("dirt", 1));
    let inside = [(0, stone.clone()), (1, dirt.clone())];
    assert_eq!(chest(&g), inside);

    // `container.*` 是 27 格，空的也是来源（`SlotCollection.itemCopies`），够填满快捷栏：三种结果一样
    for how in ["replace", "fill", "override"] {
        gold(&mut g, 10);
        let want = format!("commands.item.entity.replace.success.single(9, {PLAYER_NAME})");
        assert_eq!(said(&mut g, &format!("item {how} entity @s hotbar.* from block 2 70 2 container.*")), (9, vec![want]), "{how}");
        assert_eq!(filled(&g), [(0, stone.clone()), (1, dirt.clone()), (9, stack("gold_block", 1))], "{how}");
        assert_eq!(chest(&g), inside, "{how} 改了箱子");
    }

    // 来源只有两格时才看得出区别
    let two = r#"from block 2 70 2 {type:"limit_slots",limit:2,slot_source:{type:"slot_range",slots:"container.*"}}"#;
    let mut hotbar = |how: &str, n: i32| {
        gold(&mut g, 9);
        assert_eq!(g.ok(&format!("item {how} entity @s hotbar.* {two}")), n, "{how}");
        assert_eq!(chest(&g), inside, "{how} 改了箱子");
        g.host.items[..9].to_vec()
    };
    // 用完就停：后面的不动
    let mut want = vec![Some(stack("gold_block", 1)); 9];
    want[..2].clone_from_slice(&[Some(stone.clone()), Some(dirt.clone())]);
    assert_eq!(hotbar("replace", 2), want);
    // 从头再来
    let want: Vec<_> = (0..9).map(|i| Some(if i % 2 == 0 { stone.clone() } else { dirt.clone() })).collect();
    assert_eq!(hotbar("fill", 9), want);
    // 用完的放空
    let mut want = vec![None; 9];
    want[..2].clone_from_slice(&[Some(stone), Some(dirt)]);
    assert_eq!(hotbar("override", 9), want);
}

/// 能力 commands-items / item 命令 / 改物品
#[test]
fn item_modify() {
    let mut g = CommandGame::new();
    g.write("data/t/item_modifier/four.json", r#"{"type":"minecraft:set_count","count":4}"#);
    g.reload();
    g.host.items[0] = Some(stack("stone", 5));
    let want = format!("commands.item.entity.modify.success.single(1, {PLAYER_NAME})");
    assert_eq!(said(&mut g, r#"item modify entity @s weapon {type:"set_count",count:2}"#), (1, vec![want]));
    assert_eq!(filled(&g), [(0, stack("stone", 2))]);
    // 数据包里的修饰器
    assert_eq!(g.ok("item modify entity @s weapon t:four"), 1);
    assert_eq!(filled(&g), [(0, stack("stone", 4))]);

    // 空的格子不算选到（`SlotSelector.NON_EMPTY_SLOTS`）
    g.host.items[0] = None;
    let e = error(&mut g, "item modify entity @s weapon t:four");
    assert_eq!(key_args(&e), ("commands.item.target.no_such_slot", vec!["weapon"]));
}

/// 能力 commands-items / item 和 loot 命令 / 蓝图架的九格不能当作通用容器。
#[test]
fn blueprint_shelf_is_not_a_container() {
    let mut g = with_table_a();
    g.ok("setblock 2 70 2 blueprint_shelf");
    for line in ["item replace block 2 70 2 container.0 with stone", "loot insert 2 70 2 loot t:a"] {
        let e = error(&mut g, line);
        assert_eq!(key_args(&e), ("commands.item.target.not_a_container", vec!["2", "70", "2"]));
    }
}

/// 能力 commands-items / item 命令 / 不是容器
#[test]
fn item_not_a_container() {
    let mut g = CommandGame::new();
    g.ok("setblock 2 70 2 stone");
    let e = error(&mut g, "item replace block 2 70 2 container.0 with stone");
    assert_eq!(key_args(&e), ("commands.item.target.not_a_container", vec!["2", "70", "2"]));
    let e = error(&mut g, "item replace entity @s hotbar.0 from block 2 70 2 container.0");
    assert_eq!(key_args(&e), ("commands.item.source.not_a_container", vec!["2", "70", "2"]));
    assert!(filled(&g).is_empty(), "{:?}", filled(&g));

    // 对照：换成箱子就行
    g.ok("setblock 2 70 2 chest");
    assert_eq!(
        said(&mut g, "item replace block 2 70 2 container.4 with stone"),
        (1, vec!["commands.item.block.replace.success.known_item(1, 2, 70, 2, [minecraft:stone])".to_string()])
    );
    assert_eq!(chest(&g), [(4, stack("stone", 1))]);
}

/// 能力 commands-items / item 命令 / 没有这个槽
#[test]
fn item_no_such_slot() {
    let mut g = CommandGame::new();
    g.ok("summon marker ~ ~ ~");
    let e = error(&mut g, "item replace entity @e[type=marker] armor.head with stone");
    assert_eq!(key_args(&e), ("commands.item.target.no_such_slot", vec!["armor.head"]));
    let e = error(&mut g, "item replace entity @s hotbar.0 from entity @e[type=marker] armor.head");
    assert_eq!(key_args(&e), ("commands.item.source.no_such_slot", vec!["armor.head"]));
    // 箱子只有 27 格
    g.ok("setblock 2 70 2 chest");
    let e = error(&mut g, "item replace block 2 70 2 container.27 with stone");
    assert_eq!(key_args(&e), ("commands.item.target.no_such_slot", vec!["container.27"]));
    // 没有名字的槽来源是另一个键
    let e = error(&mut g, r#"item replace entity @s {type:"empty"} with stone"#);
    assert_eq!(key_args(&e), ("commands.item.target.no_such_slot.unnamed", vec![]));
    assert!(filled(&g).is_empty(), "{:?}", filled(&g));
}

// ---------------- loot 命令 ----------------

/// 能力 commands-items / loot 命令 / 掉在地上
#[test]
fn loot_spawn() {
    let mut g = with_table_a();
    assert_eq!(said(&mut g, "loot spawn 0 70 0 loot t:a"), (1, vec!["commands.drop.success.single(3, [minecraft:stone])".to_string()]));
    let [d] = &g.host.drops[..] else { panic!("应该正好多一个掉落物：{:?}", g.host.drops) };
    // 整数的 x、z 是格子中间（`Vec3Argument.vec3()`）
    assert_eq!((d.stack.clone(), d.pos), (stack("stone", 3), DVec3::new(0.5, 70.0, 0.5)));
    assert_eq!(d.pickup_delay, 10, "`setDefaultPickUpDelay`");
    assert!(filled(&g).is_empty(), "{:?}", filled(&g));
}

/// 能力 commands-items / loot 命令 / 挖
#[test]
fn loot_mine() {
    let mut g = CommandGame::new();
    g.ok("setblock 0 70 0 stone");
    let want = "commands.drop.success.single_with_table(1, [minecraft:cobblestone], minecraft:blocks/stone)";
    assert_eq!(said(&mut g, "loot give @s mine 0 70 0 iron_pickaxe"), (1, vec![want.to_string()]));
    assert_eq!(filled(&g), [(0, stack("cobblestone", 1))]);
    assert!(g.is(0, 70, 0, "stone"), "`mine` 不破坏方块");

    // 空气没有战利品表（`noLootTable`）
    let e = error(&mut g, "loot give @s mine 0 71 0 iron_pickaxe");
    assert_eq!(key_args(&e), ("commands.drop.no_loot_table.block", vec!["block.minecraft.air"]));
    assert_eq!(filled(&g), [(0, stack("cobblestone", 1))]);
}

/// 能力 commands-items / loot 命令 / 塞进箱子
#[test]
fn loot_insert() {
    let mut g = with_table_a();
    g.ok(r#"setblock 2 70 2 chest{Items:[{Slot:0b,id:"minecraft:stone",count:63}]}"#);
    assert_eq!(g.ok("loot insert 2 70 2 loot t:a"), 1);
    assert_eq!(chest(&g), [(0, stack("stone", 64)), (1, stack("stone", 2))]);

    g.ok("setblock 2 70 2 stone");
    let e = error(&mut g, "loot insert 2 70 2 loot t:a");
    assert_eq!(key_args(&e), ("commands.item.target.not_a_container", vec!["2", "70", "2"]));
}

/// 能力 commands-items / loot 命令 / 换掉几格
#[test]
fn loot_replace_entity() {
    let mut g = with_table_a();
    gold(&mut g, 4);
    // 放空的格子也算一件（`usedItems.track(EMPTY)`）
    assert_eq!(said(&mut g, "loot replace entity @s hotbar.0 3 loot t:a"), (3, vec!["commands.drop.success.multiple(3)".to_string()]));
    assert_eq!(filled(&g), [(0, stack("stone", 3)), (3, stack("gold_block", 1))]);

    // 不写个数：掉几叠换几格
    gold(&mut g, 4);
    assert_eq!(g.ok("loot replace entity @s hotbar.1 loot t:a"), 1);
    assert_eq!(counts(&g), [(0, 1), (1, 3), (2, 1), (3, 1)]);
    // 要正好一格的名字
    assert_eq!(g.fail("loot replace entity @s hotbar.* loot t:a"), "slot.only_single_allowed");
}

/// 能力 commands-items / loot 命令 / 没有表
#[test]
fn loot_kill() {
    let mut g = CommandGame::new();
    g.write("data/minecraft/loot_table/entities/pig.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:porkchop"}]}]}"#);
    g.reload();
    g.ok("summon marker ~ ~ ~");
    let e = error(&mut g, "loot give @s kill @e[type=marker,limit=1]");
    assert_eq!(key_args(&e), ("commands.drop.no_loot_table.entity", vec!["entity.minecraft.marker"]));
    assert!(filled(&g).is_empty(), "{:?}", filled(&g));

    // 对照：猪有表；`kill` 不伤害它
    let pig = g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    let health = g.host.game.mobs.get(pig).expect("猪").health;
    let want = "commands.drop.success.single_with_table(1, [minecraft:porkchop], minecraft:entities/pig)";
    assert_eq!(said(&mut g, "loot give @s kill @e[type=pig,limit=1]"), (1, vec![want.to_string()]));
    assert_eq!(filled(&g), [(0, stack("porkchop", 1))]);
    assert!(g.host.game.mobs.get(pig).is_some_and(|m| m.alive() && m.health == health));
}

// ---------------- enchant 命令 ----------------

/// 能力 commands-items / enchant 命令 / 没有这个附魔
#[test]
fn enchant_unknown() {
    let mut g = CommandGame::new();
    g.host.items[0] = Some(stack("iron_sword", 1));
    let e = error(&mut g, "enchant @s sharpness 2");
    assert_eq!(key_args(&e), ("argument.resource.not_found", vec!["minecraft:sharpness", "minecraft:enchantment"]));
    assert_eq!(filled(&g), [(0, stack("iron_sword", 1))]);
}

/// 能力 commands-items / enchant 命令 / 没有这个附魔（对照：登记了的照 `EnchantCommand` 判断）
#[test]
fn enchant_registered() {
    let mut g = CommandGame::new();
    g.write(
        "data/t/enchantment/zap.json",
        r#"{"description":"Zap","supported_items":"minecraft:iron_sword","weight":1,"max_level":2,"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{"base":1,"per_level_above_first":1},"max_cost":{"base":10,"per_level_above_first":1}}"#,
    );
    g.reopen();
    g.ok("summon marker ~ ~ ~");
    assert_eq!(key_args(&error(&mut g, "enchant @s t:zap 3")), ("commands.enchant.failed.level", vec!["3", "2"]));
    assert_eq!(key_args(&error(&mut g, "enchant @s t:zap 2")), ("commands.enchant.failed.itemless", vec![PLAYER_NAME]));
    assert_eq!(g.fail("enchant @e[type=marker,limit=1] t:zap"), "commands.enchant.failed.entity");
    g.host.items[0] = Some(stack("stone", 1));
    assert_eq!(g.fail("enchant @s t:zap 2"), "commands.enchant.failed.incompatible");
    assert_eq!(filled(&g), [(0, stack("stone", 1))]);

    g.host.items[0] = Some(stack("iron_sword", 1));
    assert_eq!(g.ok("enchant @s t:zap 2"), 1);
    let held = g.host.items[0].clone().expect("手里没有东西");
    assert_eq!(get(&held, "minecraft:enchantments"), Some(tag(r#"{"t:zap":2}"#)));
}

/// 能力 commands-items / enchant 命令 / 语法
#[test]
fn enchant_incomplete() {
    let g = CommandGame::new();
    // 缺后半截时原版报的也是这个键，位置在行尾（`Commands.validateParseResults`、`ContextChain.tryFlatten`）
    let e = parse_error(&g, "enchant @s");
    assert_eq!((e.key(), e.cursor()), (Some("command.unknown.command"), Some(10)));
}

// ---------------- recipe 命令 ----------------

/// 能力 commands-items / recipe 命令 / 学会和忘掉
#[test]
fn recipe_give_and_take() {
    let mut g = CommandGame::new();
    let want = format!("commands.recipe.give.success.single(1, {PLAYER_NAME})");
    assert_eq!(said(&mut g, "recipe give @s stick"), (1, vec![want]));
    assert!(g.commands.knows_recipe("minecraft:stick"));
    assert_eq!(g.fail("recipe give @s stick"), "commands.recipe.give.failed");

    // 随存档
    g.save_and_load();
    assert_eq!(g.fail("recipe give @s stick"), "commands.recipe.give.failed");

    let want = format!("commands.recipe.take.success.single(1, {PLAYER_NAME})");
    assert_eq!(said(&mut g, "recipe take @s stick"), (1, vec![want]));
    assert!(!g.commands.knows_recipe("minecraft:stick"));
    assert_eq!(g.fail("recipe take @s stick"), "commands.recipe.take.failed");
}

/// 能力 commands-items / recipe 命令 / 全部
#[test]
fn recipe_give_all() {
    // `tools/命令导出/recipes.py` 从官方 jar 导出的：每行第二个是配方书里有几条（`ServerRecipeBook.addRecipes` 返回的是条数）
    let all: i32 = include_str!("../../data/vanilla_recipes.txt").lines().map(|l| l.split(' ').nth(1).and_then(|n| n.parse::<i32>().ok()).expect("条数")).sum();
    assert!(all > 1700, "导出的只有 {all} 条");
    let mut g = CommandGame::new();
    assert_eq!(g.ok("recipe give @s *"), all);
    assert_eq!(g.fail("recipe give @s *"), "commands.recipe.give.failed");
    // 先忘掉一个，再全部学会：只多那一条
    g.ok("recipe take @s stick");
    assert_eq!(g.ok("recipe give @s *"), 1);
    assert_eq!(g.ok("recipe take @s *"), all);
    assert_eq!(g.fail("recipe take @s *"), "commands.recipe.take.failed");

    // 数据包的也算
    let mut g = CommandGame::new();
    g.write("data/t/recipe/r.json", r#"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:dirt"],"result":{"id":"minecraft:stone"}}"#);
    g.reload();
    assert_eq!(g.ok("recipe give @s *"), all + 1);
    assert_eq!(g.ok("recipe take @s t:r"), 1);
}

/// 能力 commands-items / recipe 命令 / 没有这个配方
#[test]
fn recipe_unknown() {
    let mut g = CommandGame::new();
    assert_eq!(key_args(&error(&mut g, "recipe give @s nosuch")), ("recipe.notFound", vec!["minecraft:nosuch"]));
    // 特殊配方学不会（`Recipe.isSpecial`）
    assert_eq!(key_args(&error(&mut g, "recipe give @s firework_rocket")), ("recipe.notFound", vec!["minecraft:firework_rocket"]));
}

// 「recipe 命令 / 只能合成学会的」要合成格，在 crates/game/tests/scenario/limited_crafting.rs。
