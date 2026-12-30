//! 场景测试：enchantments 和 commands-items 的「enchant 命令」（openspec 变更 vanilla-extra-enchantments），不读官方 jar 的：
//! 附魔用手写的小数据包。读 jar 的在 `enchantments_jar`；「存在物品上 / 存了再读」要存世界，在客户端的 `scenario_vanilla_commands`；
//! 提示框和创造模式的附魔书在客户端的 `gui/screen/scenario_enchantments.rs`。

use modtest::commandhost::{CommandGame, error_args};
use modtest::sim;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components::get;
use sim::enchantment::ENCHANTMENTS;
use sim::hooks::command::{Feedback, PermissionLevel};
use sim::item::Stack;
use std::path::Path;

/// 只装 `vanilla_extra` 的一局。
pub fn game(jar: Option<&Path>) -> CommandGame {
    crate::vanilla_extra::setup();
    CommandGame::with_mods(&[&vanilla_extra::MOD], jar)
}

/// 同 [`game`]，数据包把蜂蜜块（和灵魂沙一样拖慢到 0.4）和安山岩也算成灵魂疾行管的方块：灵魂沙、灵魂土游戏里还没有。
pub fn soul_game(jar: &Path) -> CommandGame {
    let mut c = game(Some(jar));
    c.write("data/minecraft/tags/block/soul_speed_blocks.json", r#"{"values":["minecraft:honey_block","minecraft:andesite"]}"#);
    c.reopen();
    c
}

/// 一种附魔的 json：能附在 `item` 上，和 `exclusive` 互斥。
pub fn json(max: i32, item: &str, exclusive: &str) -> String {
    format!(
        r#"{{"description":"x","supported_items":["{item}"],"exclusive_set":[{exclusive}],"weight":10,"max_level":{max},"anvil_cost":1,"slots":["mainhand"],
            "min_cost":{{"base":1,"per_level_above_first":11}},"max_cost":{{"base":21,"per_level_above_first":11}}}}"#
    )
}

/// 数据包里写着锋利（最高 `max` 级）、亡灵杀手（两种互斥）和只能附在镐上的效率。
fn with_pack(max: i32) -> CommandGame {
    let mut g = game(None);
    g.write("data/minecraft/enchantment/sharpness.json", &json(max, "minecraft:iron_sword", r#""minecraft:smite""#));
    g.write("data/minecraft/enchantment/smite.json", &json(5, "minecraft:iron_sword", r#""minecraft:sharpness""#));
    g.write("data/minecraft/enchantment/efficiency.json", &json(5, "minecraft:iron_pickaxe", ""));
    g.reopen();
    let ids: Vec<_> = g.commands.enchantments().iter().map(|e| e.id.clone()).collect();
    assert_eq!(ids, ["minecraft:efficiency", "minecraft:sharpness", "minecraft:smite"], "前提：登记了数据包里的三种");
    g
}

pub fn tag(s: &str) -> Tag {
    snbt::parse(s).unwrap_or_else(|e| panic!("{s} 不是 SNBT：{e:?}"))
}

/// 手里换成一把没附魔的铁剑。
pub fn hold_sword(g: &mut CommandGame) {
    let sword = Stack::named("iron_sword", 1).expect("没有铁剑");
    // 每件物品都有这个组件，默认是空的（`DataComponents.COMMON_ITEM_COMPONENTS`）
    assert_eq!(get(&sword, ENCHANTMENTS), Some(tag("{}")), "前提：没附魔");
    g.host.items[0] = Some(sword);
}

/// 手里的铁剑的附魔。
pub fn on_sword(g: &CommandGame) -> Option<Tag> {
    let s = g.host.items[0].clone().expect("手里没有东西");
    assert_eq!((s.name(), s.count), ("iron_sword", 1));
    get(&s, ENCHANTMENTS)
}

/// 执行一行，要报错，得到语言键和参数。
pub fn error(g: &mut CommandGame, line: &str) -> (String, Vec<String>) {
    let e = g.run(line).error.unwrap_or_else(|| panic!("{line} 没有报错"));
    (e.key().unwrap_or("").to_string(), error_args(&e))
}

/// 「附不上」的三行，有没有 jar 都一样。
pub fn check_refused(g: &mut CommandGame) {
    hold_sword(g);
    assert_eq!(g.ok("enchant @s sharpness 2"), 1);
    let before = g.host.items[0].clone();
    assert_eq!(on_sword(g), Some(tag(r#"{"minecraft:sharpness":2}"#)), "前提：手里是锋利 2 的铁剑");
    let too_high = ("commands.enchant.failed.level".to_string(), vec!["6".to_string(), "5".to_string()]);
    assert_eq!(error(g, "enchant @s sharpness 6"), too_high);
    // 能附在剑上，和锋利互斥
    assert_eq!(g.fail("enchant @s smite 1"), "commands.enchant.failed.incompatible");
    // 不能附在剑上
    assert_eq!(g.fail("enchant @s efficiency 1"), "commands.enchant.failed.incompatible");
    assert_eq!(g.host.items[0], before, "铁剑不变");

    // 对照：没附魔的铁剑附得上亡灵杀手，附不上效率
    hold_sword(g);
    assert_eq!(g.fail("enchant @s efficiency 1"), "commands.enchant.failed.incompatible");
    assert_eq!(g.ok("enchant @s smite 1"), 1);
    assert_eq!(on_sword(g), Some(tag(r#"{"minecraft:smite":1}"#)));
}

/// 对一本书做 `enchant_randomly`、只给锋利的战利品表。
const BOOK_TABLE: &str = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:book",
    "modifier":{"type":"minecraft:enchant_randomly","options":"minecraft:sharpness"}}]}]}"#;

/// 「书」：掷 60 个种子，每次都是一本只存着锋利的附魔书，1～5 级都出过。
pub fn check_book(g: &mut CommandGame) {
    g.write("data/t/loot_table/book.json", BOOK_TABLE);
    g.write("data/t/loot_table/plain.json", r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:book"}]}]}"#);
    g.reload();
    let plain = g.commands.roll_table(&mut g.host, "t:plain", None, 1).expect("没有表 t:plain");
    assert_eq!(plain, tag(r#"[{count:1,id:"minecraft:book"}]"#), "前提：不附魔时是普通书");

    let mut levels = std::collections::BTreeSet::new();
    for seed in 1..=60 {
        let got = g.commands.roll_table(&mut g.host, "t:book", None, seed).expect("没有表 t:book");
        // 整叠比：组件只有 stored_enchantments，没有 enchantments
        let level = (1..=5).find(|l| got == tag(&format!(r#"[{{components:{{"minecraft:stored_enchantments":{{"minecraft:sharpness":{l}}}}},count:1,id:"minecraft:enchanted_book"}}]"#)));
        levels.insert(level.unwrap_or_else(|| panic!("种子 {seed} 应是只存着锋利 1～5 级的附魔书：{got}")));
    }
    assert_eq!(levels.into_iter().collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
}

// ---------------- 登记原版的附魔 ----------------

/// 能力 enchantments / 登记原版的附魔 / 数据包盖掉（没有 jar；盖掉 jar 里那一份的在 `enchantments_jar`）
#[test]
fn datapack_sharpness_goes_to_seven() {
    let mut g = with_pack(7);
    hold_sword(&mut g);
    assert_eq!(error(&mut g, "enchant @s sharpness 8"), ("commands.enchant.failed.level".to_string(), vec!["8".to_string(), "7".to_string()]));
    assert_eq!(g.ok("enchant @s sharpness 7"), 1);
    assert_eq!(on_sword(&g), Some(tag(r#"{"minecraft:sharpness":7}"#)));
}

/// 能力 enchantments / 登记原版的附魔 / 没有官方 jar
#[test]
fn no_jar_registers_nothing() {
    let mut g = game(None);
    assert_eq!(g.commands.enchantments().len(), 0);
    assert!(g.commands.enchantments().is_empty());
    // 重新读、用到附魔的命令都不崩
    g.reload();
    assert!(g.commands.enchantments().is_empty());
    hold_sword(&mut g);
    let unknown = ("argument.resource.not_found".to_string(), vec!["minecraft:sharpness".to_string(), "minecraft:enchantment".to_string()]);
    assert_eq!(error(&mut g, "enchant @s sharpness 1"), unknown);
    assert_eq!(on_sword(&g), Some(tag("{}")));
}

/// 能力 enchantments / 登记原版的附魔 / 重读数据包不换附魔（`RegistryDataLoader.WORLD_REGISTRIES`）
#[test]
fn reload_leaves_the_definitions() {
    let mut g = with_pack(5);
    let max = |g: &CommandGame, id: &str| g.commands.enchantments().get(id).map(|e| e.max_level);
    // 改一种、加一种、拿掉一种
    g.write("data/minecraft/enchantment/sharpness.json", &json(7, "minecraft:iron_sword", ""));
    g.write("data/t/enchantment/zap.json", &json(1, "minecraft:iron_sword", ""));
    g.remove("data/minecraft/enchantment/smite.json");
    for _ in 0..2 {
        assert_eq!(g.run("reload").error, None);
        assert_eq!((max(&g, "minecraft:sharpness"), max(&g, "t:zap"), max(&g, "minecraft:smite")), (Some(5), None, Some(5)), "都还是打开世界时的");
        hold_sword(&mut g);
        assert_eq!(g.fail("enchant @s sharpness 6"), "commands.enchant.failed.level");
        assert_eq!(g.fail("enchant @s t:zap"), "argument.resource.not_found");
        assert_eq!(g.ok("enchant @s smite 5"), 1);
    }
    g.reopen();
    assert_eq!((max(&g, "minecraft:sharpness"), max(&g, "t:zap"), max(&g, "minecraft:smite")), (Some(7), Some(1), None), "重开世界才换");
}

/// 能力 enchantments / 登记原版的附魔 / 重读数据包不换附魔：打开世界时读不出来的，补上标签再重读也不冒出来
#[test]
fn reload_does_not_bring_back_a_broken_one() {
    let mut g = game(None);
    let zap = json(1, "minecraft:iron_sword", "").replace(r##"["minecraft:iron_sword"]"##, r##""#t:zappable""##);
    g.write("data/t/enchantment/zap.json", &zap);
    g.reopen();
    assert!(g.commands.enchantments().get("t:zap").is_none(), "前提：没有这个标签，读不出来");
    g.write("data/t/tags/item/zappable.json", r#"{"values":["minecraft:iron_sword"]}"#);
    g.reload();
    assert!(g.commands.enchantments().get("t:zap").is_none());
    g.reopen();
    assert!(g.commands.enchantments().get("t:zap").is_some(), "重开世界就有了");
}

/// 能力 enchantments / 登记原版的附魔 / 别的世界的附魔
#[test]
fn other_worlds_do_not_know_it() {
    const GIVE: &str = r#"give @s iron_sword[enchantments={"rmc_only:zap":1}]"#;
    let mut with = game(None);
    with.write("data/rmc_only/enchantment/zap.json", &json(1, "minecraft:iron_sword", ""));
    with.reopen();
    with.ok(GIVE);
    let mut without = game(None);
    assert_eq!(without.fail(GIVE), "arguments.item.component.malformed");
}

/// 能力 enchantments / 登记原版的附魔 / 重读数据包换标签：能附在什么上跟着标签变；标签没有了，还用上一次的
#[test]
fn reload_changes_what_the_tags_say() {
    let mut g = game(None);
    let tag = "data/t/tags/item/zappable.json";
    g.write(tag, r#"{"values":["minecraft:iron_sword"]}"#);
    g.write("data/t/enchantment/zap.json", &json(1, "minecraft:iron_sword", "").replace(r##"["minecraft:iron_sword"]"##, r##""#t:zappable""##));
    g.reopen();
    let fits = |g: &CommandGame| {
        let e = g.commands.enchantments().get("t:zap").expect("有 t:zap").clone();
        [e.supports("minecraft:iron_sword"), e.supports("minecraft:iron_pickaxe")]
    };
    assert_eq!(fits(&g), [true, false]);
    g.write(tag, r#"{"values":["minecraft:iron_pickaxe"]}"#);
    g.reload();
    assert_eq!(fits(&g), [false, true]);
    g.remove(tag);
    g.reload();
    assert_eq!(fits(&g), [false, true], "标签没有了，还是上一次的");
}

// ---------------- enchant 命令 ----------------

/// 能力 commands-items / enchant 命令 / 附上原版的附魔
#[test]
fn enchant_applies() {
    let mut g = with_pack(5);
    hold_sword(&mut g);
    assert_eq!(g.ok("enchant @s sharpness 2"), 1);
    assert_eq!(on_sword(&g), Some(tag(r#"{"minecraft:sharpness":2}"#)));
}

/// 能力 commands-items / enchant 命令 / 附不上
#[test]
fn enchant_refuses() {
    check_refused(&mut with_pack(5));
}

/// 能力 commands-items / enchant 命令 / 补全
#[test]
fn enchant_suggests_registered_ones() {
    let mut g = with_pack(5);
    let suggest = |g: &CommandGame, line: &str| g.commands.suggest(line, PermissionLevel::Gamemasters);
    assert_eq!(suggest(&g, "enchant @s "), ["minecraft:efficiency", "minecraft:sharpness", "minecraft:smite"]);
    assert_eq!(suggest(&g, "enchant @s minecraft:sh"), ["minecraft:sharpness"]);
    g.write("data/t/enchantment/zap.json", &json(1, "minecraft:iron_sword", ""));
    g.reopen();
    assert_eq!(suggest(&g, "enchant @s t:"), ["t:zap"]);
}

/// 能力 commands-items / enchant 命令 / 反馈的颜色（`ItemStack.getDisplayName`：稀有度的颜色）
#[test]
fn feedback_shows_the_rarity() {
    let mut g = game(None);
    let color = |g: &mut CommandGame, line: &str, name: &str| {
        let o = g.run(line);
        let [Feedback::Success(t)] = &o.feedback[..] else { panic!("{line}：{:?} {:?}", o.feedback, o.error) };
        let runs = t.runs(&|k, args| if args.is_empty() { k.to_string() } else { args.join(" ") });
        runs.iter().find(|r| r.0.contains(name)).unwrap_or_else(|| panic!("没有写 {name}：{runs:?}")).1.color
    };
    assert_eq!(color(&mut g, "give @s iron_sword", "iron_sword"), Some(0xFFFFFF));
    assert_eq!(color(&mut g, "give @s iron_sword[enchantments={sharpness:5}]", "iron_sword"), Some(0x55FFFF));
}

// ---------------- 战利品里的附魔 ----------------

/// 能力 enchantments / 战利品里的附魔 / 书
#[test]
fn book_becomes_enchanted_book() {
    check_book(&mut with_pack(5));
}
