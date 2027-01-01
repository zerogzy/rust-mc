//! 场景测试：enchantments（openspec 变更 vanilla-extra-enchantments，specs/enchantments/spec.md）的「提示框里的附魔」「附魔书」。
//!
//! 附魔表和中文是手写的，不依赖本机文件；名字以 `jar_` 开头的要读本机的官方 26.3 jar，找不到就失败。
//! 要附魔书这件物品的在子进程里装上 `vanilla_extra`。

use super::*;
use crate::testkit::in_child;
use sim::enchantment::{CURSE, ENCHANTED_BOOK, ENCHANTMENTS, Enchantment, Enchantments, STORED_ENCHANTMENTS, TOOLTIP_ORDER, create_book, read};
use std::collections::BTreeMap;

const GRAY: u32 = 0xFFAA_AAAA;
const RED: u32 = 0xFFFF_5555;
const BLUE: u32 = 0xFF55_55FF;
/// 材料页（`itemGroup.ingredients`）。
const INGREDIENTS: Tab = Tab::Items(8);

/// 手写的附魔：名字、最高等级。故意不按提示框的先后写。
const SOME: [(&str, i32); 5] = [("mending", 1), ("unbreaking", 3), ("protection", 4), ("sharpness", 5), ("vanishing_curse", 1)];

fn some() -> Arc<Enchantments> {
    let list = SOME.iter().map(|&(name, max)| {
        let json = format!(
            r#"{{"description":{{"translate":"enchantment.minecraft.{name}"}},"supported_items":["minecraft:iron_sword"],"weight":1,"max_level":{max},"anvil_cost":1,"slots":["any"],
                "min_cost":{{"base":1,"per_level_above_first":1}},"max_cost":{{"base":10,"per_level_above_first":1}}}}"#
        );
        Arc::new(Enchantment::from_bytes(&format!("minecraft:{name}"), json.as_bytes()).unwrap_or_else(|e| panic!("{name} 读不懂：{e:?}")))
    });
    let ids = |names: &[&str]| names.iter().map(|n| format!("minecraft:{n}")).collect::<Vec<_>>();
    // 和官方的 `tooltip_order` 同样的先后
    let order = ids(&["vanishing_curse", "sharpness", "protection", "unbreaking", "mending"]);
    let tags = BTreeMap::from([(CURSE.to_string(), ids(&["vanishing_curse"])), (TOOLTIP_ORDER.to_string(), order)]);
    Arc::new(Enchantments::new(list.collect(), tags))
}

/// 认得这些附魔的界面，中文是手写的几条。
fn gui(enchantments: Arc<Enchantments>) -> Gui {
    let mut g = Gui::new(None, None, "zh_cn");
    let mut lang = (*g.lang).clone();
    let words = [
        ("enchantment.minecraft.mending", "经验修补"),
        ("enchantment.minecraft.unbreaking", "耐久"),
        ("enchantment.minecraft.protection", "保护"),
        ("enchantment.minecraft.sharpness", "锋利"),
        ("enchantment.minecraft.vanishing_curse", "消失诅咒"),
        ("enchantment.level.1", "I"),
        ("enchantment.level.3", "III"),
        ("enchantment.level.5", "V"),
        ("item.minecraft.enchanted_book", "附魔书"),
    ];
    lang.extend(words.map(|(k, v)| (k.to_string(), v.to_string())));
    g.lang = Arc::new(lang);
    g.enchantments = enchantments;
    g
}

/// 一叠带着组件的东西。
fn with(name: &str, comps: &str) -> Stack {
    let comps = sim::components::try_load(comps, usize::MAX).unwrap_or_else(|| panic!("{comps} 有读不懂的组件"));
    assert!(!comps.is_empty(), "前提：带着组件");
    Stack { comps, ..Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")) }
}

/// 铁剑的提示框里，附着魔时比什么都没有的多出来的那几行：别的行都一样，多的紧跟在名字下面。
fn extra_lines(g: &Gui, comps: &str) -> Vec<(String, u32)> {
    let plain = stack_lines(g, &Stack::named("iron_sword", 1).expect("没有铁剑"));
    let mut lines = stack_lines(g, &with("iron_sword", comps));
    assert_eq!(lines.remove(0).0, plain[0].0, "第一行是名字");
    let rest = &plain[1..];
    assert!(lines.ends_with(rest), "别的行应不变：{lines:?}，本来是 {plain:?}");
    lines.truncate(lines.len() - rest.len());
    lines
}

fn line(text: &str, color: u32) -> (String, u32) {
    (text.to_string(), color)
}

const FOUR: &str = r#"{"minecraft:enchantments":{"minecraft:mending":1,"minecraft:unbreaking":3,"minecraft:sharpness":5,"minecraft:vanishing_curse":1}}"#;

// ---------------- 提示框里的附魔 ----------------

// enchantments / 提示框里的附魔 / 先后、颜色、等级
#[test]
fn tooltip_order_color_level() {
    let g = gui(some());
    assert_eq!(extra_lines(&g, FOUR), [line("消失诅咒", RED), line("锋利 V", GRAY), line("耐久 III", GRAY), line("经验修补", GRAY)]);
}

// enchantments / 提示框里的附魔 / 先后、颜色、等级（对照：说明在附魔下面；不在 `tooltip_order` 里的排在后面；不认得的不写）
#[test]
fn tooltip_lore_untagged_and_unknown() {
    let all = some();
    let mut tags = all.tags().clone();
    // 锋利不在标签里了
    tags.get_mut(TOOLTIP_ORDER).expect("有这个标签").retain(|id| id != "minecraft:sharpness");
    let g = gui(Arc::new(Enchantments::new(all.iter().cloned().collect(), tags)));
    let comps = r#"{"minecraft:enchantments":{"minecraft:mending":1,"minecraft:sharpness":5,"minecraft:smite":2},"minecraft:lore":["传说"]}"#;
    assert!(g.enchantments.get("minecraft:smite").is_none(), "前提：不认得亡灵杀手");
    assert_eq!(read(&with("iron_sword", comps), ENCHANTMENTS).len(), 3, "前提：剑上有三种");
    let lines = extra_lines(&g, comps);
    assert_eq!(lines[..2], [line("经验修补", GRAY), line("锋利 V", GRAY)]);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[2].0.ends_with("传说"), "{lines:?}");
}

// enchantments / 提示框里的附魔 / 先后、颜色、等级（官方的附魔、标签和英文）
#[test]
fn jar_tooltip_order_color_level() {
    in_child(concat!(module_path!(), "::jar_tooltip_order_color_level"), || {
        let all = official();
        let path = assets::find_jar(None).expect("要本机的官方 26.3 jar");
        let mut g = Gui::new(Some(assets::Jar::open(&path).expect("打不开官方 jar")), None, "en_us");
        g.enchantments = all;
        let want = [line("Curse of Vanishing", RED), line("Sharpness V", GRAY), line("Unbreaking III", GRAY), line("Mending", GRAY)];
        assert_eq!(extra_lines(&g, FOUR), want);
    });
}

// enchantments / 提示框里的附魔 / 先后、颜色、等级（附了魔的蜂巢：几只蜜蜂在附魔上面，蜂蜜在下面，照 `ItemStack.addDetailsToTooltip`）
#[test]
fn tooltip_of_an_enchanted_hive() {
    let g = gui(some());
    let hive = with("bee_nest", r#"{"minecraft:enchantments":{"minecraft:mending":1},"minecraft:bees":[],"minecraft:block_state":{"honey_level":"3"}}"#);
    let lines: Vec<_> = stack_lines(&g, &hive).into_iter().map(|l| l.0).collect();
    let at = |t: &str| lines.iter().position(|l| l.contains(t)).unwrap_or_else(|| panic!("没有 {t}：{lines:?}"));
    let (bees, ench, honey) = (at("container.beehive.bees"), at("经验修补"), at("container.beehive.honey"));
    assert!(bees < ench && ench < honey, "{lines:?}");
}

/// 附魔给的属性写在名字下面的那几行，标题和物品自己的修饰符一样。
#[test]
fn tooltip_attributes() {
    let json = r#"{"description":{"translate":"enchantment.minecraft.unbreaking"},"supported_items":["minecraft:stick"],"weight":1,"max_level":5,"anvil_cost":1,"slots":["mainhand"],
        "min_cost":{"base":1,"per_level_above_first":1},"max_cost":{"base":10,"per_level_above_first":1},
        "effects":{"minecraft:attributes":[{"id":"t:dig","attribute":"minecraft:mining_efficiency","amount":{"type":"minecraft:levels_squared","added":1},"operation":"add_value"}]}}"#;
    let dig = Enchantment::from_bytes("t:dig", json.as_bytes()).unwrap_or_else(|e| panic!("读不懂：{e:?}"));
    let mut g = gui(Arc::new(Enchantments::new(vec![Arc::new(dig)], BTreeMap::new())));
    let mut lang = (*g.lang).clone();
    lang.extend([("item.modifiers.mainhand", "在主手时："), ("attribute.modifier.plus.0", "+%s %s"), ("attribute.name.mining_efficiency", "挖掘效率")].map(|(k, v)| (k.to_string(), v.to_string())));
    g.lang = Arc::new(lang);
    let lines = stack_lines(&g, &with("stick", r#"{"minecraft:enchantments":{"t:dig":3}}"#));
    assert_eq!(lines[1..], [line("耐久 III", GRAY), line("", GRAY), line("在主手时：", GRAY), line("+10 挖掘效率", BLUE)]);
}

/// 官方的附魔经过网上那一趟（`to_bytes`、`from_bytes`）以后，属性那几行照样有。
#[test]
fn jar_tooltip_attributes() {
    in_child(concat!(module_path!(), "::jar_tooltip_attributes"), || {
        let all = official();
        let path = assets::find_jar(None).expect("要本机的官方 26.3 jar");
        let mut g = Gui::new(Some(assets::Jar::open(&path).expect("打不开官方 jar")), None, "en_us");
        let sent = all.iter().map(|e| Arc::new(Enchantment::from_bytes(&e.id, &e.to_bytes()).unwrap_or_else(|x| panic!("{} 读不懂：{x:?}", e.id))));
        g.enchantments = Arc::new(Enchantments::new(sent.collect(), all.tags().clone()));
        let lines = |comps: &str| stack_lines(&g, &with("stick", comps))[1..].to_vec();
        let dig = [line("Efficiency V", GRAY), line("", GRAY), line("When in Main Hand:", GRAY), line("+26 Mining Efficiency", BLUE)];
        assert_eq!(lines(r#"{"minecraft:enchantments":{"minecraft:efficiency":5}}"#), dig);
        let wet = [line("Aqua Affinity", GRAY), line("", GRAY), line("When on Head:", GRAY), line("+400% Submerged Mining Speed", BLUE)];
        assert_eq!(lines(r#"{"minecraft:enchantments":{"minecraft:aqua_affinity":1}}"#), wet);
    });
}

// enchantments / 提示框里的附魔 / 附魔书
#[test]
fn tooltip_of_a_book() {
    in_child(concat!(module_path!(), "::tooltip_of_a_book"), || {
        install();
        let g = gui(some());
        let book = with("enchanted_book", r#"{"minecraft:stored_enchantments":{"minecraft:protection":1}}"#);
        let lines = stack_lines(&g, &book);
        assert_eq!(lines[0].0, "附魔书");
        assert_eq!(lines[1..], [line("保护 I", GRAY)]);
    });
}

// enchantments / 提示框里的附魔 / 藏起来
#[test]
fn tooltip_hidden() {
    let g = gui(some());
    let shown = r#"{"minecraft:enchantments":{"minecraft:sharpness":5}}"#;
    assert_eq!(extra_lines(&g, shown), [line("锋利 V", GRAY)], "前提：不藏时写");
    let hidden = r#"{"minecraft:enchantments":{"minecraft:sharpness":5},"minecraft:tooltip_display":{hidden_components:["minecraft:enchantments"]}}"#;
    assert_eq!(read(&with("iron_sword", hidden), ENCHANTMENTS), [("minecraft:sharpness".to_string(), 5)], "前提：剑还是锋利 5");
    assert_eq!(extra_lines(&g, hidden), []);
}

// enchantments / 提示框里的附魔 / 名字的颜色（`ItemStack.getRarity`：普通、罕见的变稀有，稀有的变史诗）
#[test]
fn enchanted_names_go_up_a_rarity() {
    let g = gui(some());
    let name = |comps: &str| stack_lines(&g, &with("iron_sword", comps))[0].1;
    let sharp = r#""minecraft:enchantments":{"minecraft:sharpness":5}"#;
    assert_eq!(stack_lines(&g, &Stack::named("iron_sword", 1).expect("没有铁剑"))[0].1, 0xFFFF_FFFF, "没附魔的是白的");
    assert_eq!(name(&format!("{{{sharp}}}")), 0xFF55_FFFF);
    for (rarity, plain, enchanted) in [("common", 0xFFFF_FFFF, 0xFF55_FFFF), ("uncommon", 0xFFFF_FF55, 0xFF55_FFFF), ("rare", 0xFF55_FFFF, 0xFFFF_55FF), ("epic", 0xFFFF_55FF, 0xFFFF_55FF)] {
        let own = format!(r#""minecraft:rarity":"{rarity}""#);
        assert_eq!(name(&format!("{{{own}}}")), plain, "{rarity}");
        assert_eq!(name(&format!("{{{own},{sharp}}}")), enchanted, "附了魔的 {rarity}");
    }
    // 存着的不算附了魔；名字自己写了颜色的照自己的
    assert_eq!(name(r#"{"minecraft:stored_enchantments":{"minecraft:sharpness":5}}"#), 0xFFFF_FFFF);
    let named = Stack { title: sim::item::Name::new("甲"), ..with("iron_sword", &format!(r#"{{"minecraft:custom_name":{{"text":"甲","color":"red"}},{sharp}}}"#)) };
    assert_eq!(stack_lines(&g, &named)[0], line("§o甲", RED));
}

// enchantments / 提示框里的附魔 / 说明自己写了样式
#[test]
fn tooltip_keeps_styles_of_the_description() {
    let of = |description: &str| {
        let json = format!(
            r#"{{"description":{description},"supported_items":["minecraft:iron_sword"],"weight":1,"max_level":3,"anvil_cost":1,"slots":["any"],
                "min_cost":{{"base":1,"per_level_above_first":1}},"max_cost":{{"base":10,"per_level_above_first":1}}}}"#
        );
        let e = Enchantment::from_bytes("t:zap", json.as_bytes()).unwrap_or_else(|e| panic!("{description} 读不懂：{e:?}"));
        extra_lines(&gui(Arc::new(Enchantments::new(vec![Arc::new(e)], BTreeMap::new()))), r#"{"minecraft:enchantments":{"t:zap":3}}"#)
    };
    assert_eq!(of(r#"{"text":"Zap","color":"gold"}"#), [line("Zap III", 0xFFFF_AA00)]);
    assert_eq!(of(r#"{"text":"Zap","italic":true}"#), [line("§oZap III", GRAY)]);
    let parts = of(r#"{"text":"Fire","extra":[{"text":"!","color":"red"}]}"#);
    assert_eq!(parts.len(), 1);
    assert_eq!(colored(&parts[0].0, parts[0].1), [("Fire", GRAY), ("!", RED), (" III", GRAY)], "一段一段各有各的颜色");
}

// ---------------- 附魔书 ----------------

/// 子进程里最先调：装上 `vanilla_extra`，有附魔书这件物品。
fn install() {
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let book = reg().item(ENCHANTED_BOOK).expect("前提：有附魔书");
    assert_eq!(Tab::Items(8).key(), "itemGroup.ingredients", "前提：第 8 页是材料页");
    assert!(INGREDIENTS.items().contains(&book), "附魔书在材料页");
}

/// 官方 jar 里的附魔（顺带 [`install`]）。
fn official() -> Arc<Enchantments> {
    install();
    let jar = assets::find_jar(None).expect("要本机的官方 26.3 jar");
    let g = modtest::commandhost::CommandGame::with_mods(&[&vanilla_extra::MOD], Some(&jar));
    let all = g.commands.enchantments().clone();
    assert_eq!(all.len(), 43, "前提：官方的 43 种");
    all
}

/// 创造模式打开 `tab`、搜 `search` 时格子里摆的附魔书：(附魔, 等级)，按摆的先后。
fn books(g: &Gui, tab: Tab, search: &str) -> Vec<(String, i32)> {
    let mut sc = Screen::open(true, tab, (640.0, 360.0), &[[false; 2]; 4]);
    sc.tab = tab;
    sc.search = search.to_string();
    sc.refresh_grid(g);
    let is_book = |s: &&Stack| s.name() == "enchanted_book";
    if !search.is_empty() {
        assert!(sc.grid.iter().all(|s| is_book(&s)), "搜「{search}」只该有附魔书");
    }
    sc.grid
        .iter()
        .filter(is_book)
        .map(|s| {
            assert_eq!((s.count, s.max()), (1, 1), "最多叠 1 本");
            let mut e = read(s, STORED_ENCHANTMENTS);
            assert_eq!((e.len(), read(s, ENCHANTMENTS).len()), (1, 0), "一本一种附魔，存在 stored_enchantments 里");
            e.remove(0)
        })
        .collect()
}

/// 每种附魔一本，最高级的，照注册表的先后。
fn check_ingredients(all: Arc<Enchantments>, n: usize) {
    let want: Vec<_> = all.iter().map(|e| (e.id.clone(), e.max_level)).collect();
    assert!(want.is_sorted(), "前提：注册表按 id 排");
    let got = books(&gui(all), INGREDIENTS, "");
    assert_eq!(got.len(), n);
    assert_eq!(got, want);
    assert!(got.contains(&("minecraft:sharpness".to_string(), 5)), "锋利那本是 5 级");
}

/// 每种附魔从 1 级到最高级各一本。
fn check_search(all: Arc<Enchantments>, n: i32) {
    assert_eq!(all.iter().map(|e| e.max_level).sum::<i32>(), n, "前提：最高等级之和");
    let want: Vec<_> = all.iter().flat_map(|e| (1..=e.max_level).map(|l| (e.id.clone(), l))).collect();
    let got = books(&gui(all), Tab::Search, "附魔书");
    assert_eq!(got.len(), n as usize);
    assert_eq!(got, want);
    let sharp: Vec<i32> = got.iter().filter(|b| b.0 == "minecraft:sharpness").map(|b| b.1).collect();
    assert_eq!(sharp, [1, 2, 3, 4, 5]);
}

// enchantments / 附魔书 / 材料页（手写的 5 种）
#[test]
fn ingredients_tab_has_best_books() {
    in_child(concat!(module_path!(), "::ingredients_tab_has_best_books"), || {
        install();
        check_ingredients(some(), 5);
        assert_eq!(books(&gui(Default::default()), INGREDIENTS, ""), [], "没有注册表时一本都不摆");
    });
}

// enchantments / 附魔书 / 材料页
#[test]
fn jar_ingredients_tab_has_43_books() {
    in_child(concat!(module_path!(), "::jar_ingredients_tab_has_43_books"), || check_ingredients(official(), 43));
}

// enchantments / 附魔书 / 搜索页（手写的 5 种，1 + 3 + 4 + 5 + 1 本）
#[test]
fn search_tab_has_every_level() {
    in_child(concat!(module_path!(), "::search_tab_has_every_level"), || {
        install();
        check_search(some(), 14);
    });
}

// enchantments / 附魔书 / 搜索页
#[test]
fn jar_search_tab_has_every_level() {
    in_child(concat!(module_path!(), "::jar_search_tab_has_every_level"), || check_search(official(), 128));
}

// enchantments / 附魔书 / 换名字
#[test]
fn book_name_is_aqua() {
    in_child(concat!(module_path!(), "::book_name_is_aqua"), || {
        install();
        let g = gui(some());
        let book = create_book("minecraft:sharpness", 5).expect("做得出附魔书");
        assert_eq!(read(&book, STORED_ENCHANTMENTS), [("minecraft:sharpness".to_string(), 5)], "前提：锋利 5");
        assert_eq!(stack_lines(&g, &book)[0], line("附魔书", 0xFF55_FFFF));
        // 对照：普通书的名字是白的
        assert_eq!(stack_lines(&g, &Stack::named("book", 1).expect("没有书"))[0].1, 0xFFFF_FFFF);
    });
}
