//! 场景测试：enchantments 和 commands-items 的「enchant 命令」（openspec 变更 vanilla-extra-enchantments）里要读官方 26.3 jar 的。
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use crate::enchantments::{check_book, check_refused, error, game, hold_sword, json, on_sword, soul_game, tag};
use modtest::commandhost::CommandGame;
use modtest::sim;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use std::path::PathBuf;

pub fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

fn modded() -> CommandGame {
    game(Some(&jar()))
}

// ---------------- 登记原版的附魔 ----------------

/// 能力 enchantments / 登记原版的附魔 / 装着模组
#[test]
fn official_enchantments_registered() {
    let g = modded();
    let all = g.commands.enchantments();
    assert_eq!(all.len(), 43);
    let of = |id: &str| all.get(id).unwrap_or_else(|| panic!("没有 {id}"));
    let (sharp, smite, looting) = (of("minecraft:sharpness"), of("minecraft:smite"), of("minecraft:looting"));
    assert_eq!((sharp.max_level, sharp.weight, sharp.anvil_cost), (5, 10, 1));
    assert!(!sharp.compatible(smite) && !smite.compatible(sharp), "锋利和亡灵杀手互斥");
    assert!(sharp.compatible(looting) && looting.compatible(sharp), "锋利和抢夺不互斥");
}

/// 变更 enchantment-effects 任务 1.3：43 种的效果和条件全部认得、算得了，数值照 jar
#[test]
fn official_effects_are_understood() {
    use sim::enchantment::{Being, Scene, Value};
    let g = modded();
    let all = g.commands.enchantments();
    let missed: Vec<_> = all.iter().filter(|e| !e.works.missed.is_empty()).map(|e| (e.id.clone(), e.works.missed.clone())).collect();
    assert_eq!(missed, []);
    let empty = |level| Scene { level, this: None, attacker: None, direct: None, is_direct: true, damage: None, tool: None, active: None };
    let change = |id: &str, what: Value, s: &Scene, v: f32| all.get(id).unwrap_or_else(|| panic!("没有 {id}")).works.change(what, s, &mut || 0.5, v);
    assert_eq!(change("minecraft:sharpness", Value::Damage, &empty(5), 7.0), 10.0);
    assert_eq!(change("minecraft:knockback", Value::Knockback, &empty(2), 0.0), 2.0);
    assert_eq!(change("minecraft:smite", Value::Damage, &empty(5), 7.0), 7.0, "不知道打的是什么，条件对不上");
    let hit = |level, damage| Scene { damage: Some(damage), ..empty(level) };
    let guard = |id: &str, s: &Scene| change(id, Value::DamageProtection, s, 0.0);
    assert_eq!(guard("minecraft:protection", &hit(4, "minecraft:mob_attack")), 4.0);
    assert_eq!(guard("minecraft:protection", &hit(4, "minecraft:out_of_world")), 0.0);
    assert_eq!(guard("minecraft:feather_falling", &hit(4, "minecraft:fall")), 12.0);
    assert_eq!(guard("minecraft:feather_falling", &hit(4, "minecraft:lava")), 0.0);
    let frost = &all.get("minecraft:frost_walker").expect("有冰霜行者").works;
    assert!(frost.immune(&hit(1, "minecraft:hot_floor"), &mut || 0.5) && !frost.immune(&hit(1, "minecraft:lava"), &mut || 0.5));
    // 灵魂疾行冒粒子：在它管的方块上走着，每 5 刻一次
    let sand = world::blocks::reg().default_of("andesite").expect("有安山岩");
    let souls = soul_game(&jar());
    let soul = &souls.commands.enchantments().get("minecraft:soul_speed").expect("有灵魂疾行").works;
    let on = |below, ticks, x| {
        let mut b = Being::some_player();
        (b.on_ground, b.below, b.motion, b.ticks) = (true, Some(below), glam::DVec3::X * x, ticks);
        b
    };
    let puffs = |b: Being| soul.tick[0].fits(&Scene { this: Some(b), ..empty(1) }, &mut || 0.5);
    assert!(puffs(on(sand, 10, 0.1)) && !puffs(on(sand, 11, 0.1)) && !puffs(on(sand, 10, 0.0)));
    assert!(!puffs(on(world::STONE, 10, 0.1)));
    assert!(all.get("minecraft:binding_curse").is_some_and(|e| e.works.prevent_armor_change));
    assert!(all.get("minecraft:vanishing_curse").is_some_and(|e| e.works.prevent_equipment_drop));
}

/// 能力 enchantments / 登记原版的附魔 / 没装模组
#[test]
fn without_the_mod_nothing_is_registered() {
    let jar = jar();
    // 物品照样登记着，只是这一局没装这个模组
    crate::vanilla_extra::setup();
    let mut g = CommandGame::with_mods(&[], Some(&jar));
    assert!(g.commands.roll_table(&mut g.host, "minecraft:chests/stronghold_library", None, 1).is_some(), "前提：读得到 jar");
    assert_eq!(g.commands.enchantments().len(), 0);
    hold_sword(&mut g);
    assert_eq!(error(&mut g, "enchant @s sharpness 2").0, "argument.resource.not_found");
    assert_eq!(on_sword(&g), Some(tag("{}")));
}

/// 能力 enchantments / 登记原版的附魔 / 数据包盖掉
#[test]
fn datapack_replaces_official_sharpness() {
    let mut g = modded();
    hold_sword(&mut g);
    let too_high = ("commands.enchant.failed.level".to_string(), vec!["7".to_string(), "5".to_string()]);
    assert_eq!(error(&mut g, "enchant @s sharpness 7"), too_high, "前提：官方的最高 5 级");

    g.write("data/minecraft/enchantment/sharpness.json", &json(7, "minecraft:iron_sword", ""));
    g.reopen();
    hold_sword(&mut g);
    assert_eq!(g.commands.enchantments().len(), 43, "盖掉的还是同一种");
    assert_eq!(g.ok("enchant @s sharpness 7"), 1);
    assert_eq!(on_sword(&g), Some(tag(r#"{"minecraft:sharpness":7}"#)));
}

/// 能力 enchantments / 登记原版的附魔 / 写了没有的附魔（`TagLoader.tryBuildTag`、`HolderSetCodec`）
#[test]
fn missing_enchantments_break_what_names_them() {
    let mut g = modded();
    let curses = |g: &CommandGame| g.commands.enchantments().tagged("minecraft:curse").map(|e| e.id.clone()).collect::<Vec<_>>();
    let both = ["minecraft:binding_curse", "minecraft:vanishing_curse"];
    assert_eq!(curses(&g), both, "前提：官方的两种诅咒");
    let curse = "data/minecraft/tags/enchantment/curse.json";
    g.write(curse, r#"{"values":[{"id":"foo:nope","required":false}]}"#);
    g.reload();
    assert_eq!(curses(&g), both, "不是必需的跳过");
    g.write(curse, r#"{"values":["foo:nope"]}"#);
    g.reload();
    assert_eq!(curses(&g), Vec::<String>::new(), "少了必需的，整个标签没有");

    let table = |options: &str| {
        format!(r#"{{"pools":[{{"rolls":1,"entries":[{{"type":"minecraft:item","name":"minecraft:book","modifier":{{"type":"minecraft:enchant_randomly","options":{options}}}}}]}}]}}"#)
    };
    g.write("data/t/loot_table/good.json", &table(r#"["minecraft:sharpness"]"#));
    g.write("data/t/loot_table/bad.json", &table(r#"["minecraft:sharpness","foo:nope"]"#));
    g.reload();
    assert!(g.commands.roll_table(&mut g.host, "t:good", None, 1).is_some());
    assert!(g.commands.roll_table(&mut g.host, "t:bad", None, 1).is_none(), "整张表读不出来");
}

/// 能力 enchantments / 登记原版的附魔 / 写了没有的附魔：每个标签各算各的（`TagLoader.build`）
#[test]
fn a_broken_tag_does_not_hurt_its_neighbours() {
    let mut g = modded();
    let write = |name: &str, values: &str| g.write(&format!("data/t/tags/enchantment/{name}.json"), &format!(r#"{{"values":[{values}]}}"#));
    write("c", r#""minecraft:sharpness""#);
    write("b", r##""#t:c","foo:nope""##);
    write("d", r##""#t:b","minecraft:smite""##);
    write("a", r##"{"id":"#t:b","required":false},"#t:c""##);
    write("e", r##"{"id":"#t:b","required":false},"#t:d","minecraft:mending""##);
    write("f", r##""#t:c","minecraft:smite","#t:c""##);
    // 绕回来的引用当作找不到；必需的先连，所以 p、q 断在 p 那里，从哪个标签问起都一样
    write("loop", r##""#t:loop","minecraft:sharpness""##);
    write("p", r##"{"id":"#t:q","required":false},"minecraft:sharpness""##);
    write("q", r##""#t:p","minecraft:smite""##);
    write("x", r##""#t:p","#t:q""##);
    write("w", r##""#t:q","foo:nope""##);
    write("z", r##"{"id":"#t:w","required":false},"#t:p""##);
    // 十二个互相引用：每条路都走一遍的话有上亿条，打开世界就卡死
    let ring: Vec<String> = (0..12).map(|i| format!("ring{i}")).collect();
    for me in &ring {
        let others: Vec<String> = ring.iter().filter(|r| *r != me).map(|r| format!(r##"{{"id":"#t:{r}","required":false}}"##)).collect();
        write(me, &format!(r#"{},"minecraft:sharpness""#, others.join(",")));
    }
    g.reload();
    let tagged = |t: &str| g.commands.enchantments().tagged(&format!("t:{t}")).map(|e| e.id.clone()).collect::<Vec<_>>();
    assert_eq!(tagged("a"), ["minecraft:sharpness"], "b 坏了，c 照样算");
    assert_eq!(tagged("f"), ["minecraft:sharpness", "minecraft:smite"], "前提：平常的展开，不重复");
    assert_eq!(tagged("p"), ["minecraft:sharpness"]);
    assert_eq!(tagged("q"), ["minecraft:sharpness", "minecraft:smite"]);
    assert_eq!(tagged("x"), ["minecraft:sharpness", "minecraft:smite"]);
    assert_eq!(tagged("z"), ["minecraft:sharpness"]);
    for t in &ring {
        assert_eq!(tagged(t), ["minecraft:sharpness"], "{t}");
    }
    for t in ["b", "d", "e", "loop", "w"] {
        assert_eq!(tagged(t), Vec::<String>::new(), "{t}");
    }
}

/// 能力 enchantments / 登记原版的附魔 / 写了没有的附魔：写得不对的标签文件留下空标签（`TagLoader.load`），不算没有
#[test]
fn a_malformed_tag_is_empty_not_missing() {
    let mut g = modded();
    let write = |name: &str, text: &str| g.write(&format!("data/t/tags/enchantment/{name}.json"), text);
    write("bad_id", r#"{"values":["Bad Id"]}"#);
    write("not_json", r#"{"values":["#);
    write("uses_bad_id", r##"{"values":["#t:bad_id","minecraft:smite"]}"##);
    write("uses_not_json", r##"{"values":["#t:not_json","minecraft:smite"]}"##);
    g.reload();
    let tagged = |t: &str| g.commands.enchantments().tagged(&format!("t:{t}")).map(|e| e.id.clone()).collect::<Vec<_>>();
    assert_eq!(tagged("uses_bad_id"), ["minecraft:smite"]);
    assert_eq!(tagged("uses_not_json"), Vec::<String>::new(), "连 JSON 都不是的才算没有");
}

/// 能力 enchantments / 登记原版的附魔 / 写了没有的附魔：同一个引用写十万遍，照样马上算完（每一遍都连的话要几分钟）
#[test]
fn a_reference_repeated_many_times() {
    let mut g = modded();
    let many = |r: &str| format!(r#"{{"values":[{}]}}"#, vec![format!("\"#t:{r}\""); 100_000].join(","));
    g.write("data/t/tags/enchantment/x.json", r#"{"values":["minecraft:smite"]}"#);
    g.write("data/t/tags/enchantment/y.json", &many("x"));
    g.write("data/t/tags/enchantment/z.json", &many("y"));
    g.reload();
    assert_eq!(g.commands.enchantments().tagged("t:z").map(|e| e.id.clone()).collect::<Vec<_>>(), ["minecraft:smite"]);
}

/// 能力 enchantments / 登记原版的附魔 / 重读数据包不换附魔：没装模组时原版的附魔用到才读，那时标签坏着的，标签好了就好了
#[test]
fn first_used_while_a_tag_is_broken() {
    crate::vanilla_extra::setup();
    let mut g = CommandGame::with_mods(&[], Some(&jar()));
    let table = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:iron_sword","modifier":{"type":"minecraft:enchant_randomly","options":["minecraft:sharpness"]}}]}]}"#;
    let set = "data/minecraft/tags/enchantment/exclusive_set/damage.json";
    g.write("data/t/loot_table/sword.json", table);
    g.write(set, r#"{"values":["foo:nope"]}"#);
    g.reload();
    let enchanted = |g: &mut CommandGame| {
        let got = known(g.commands.roll_table(&mut g.host, "t:sword", None, 1).expect("表读得出来"));
        assert_eq!(got.len(), 1, "一把剑");
        has(&got[0], "minecraft:enchantments")
    };
    assert!(!enchanted(&mut g), "前提：锋利的互斥标签没有，读不出来");
    g.write(set, r#"{"values":[]}"#);
    g.reload();
    assert!(enchanted(&mut g));
}

// ---------------- enchant 命令 ----------------

/// 能力 commands-items / enchant 命令 / 附上原版的附魔
#[test]
fn enchant_applies_official() {
    let mut g = modded();
    hold_sword(&mut g);
    assert_eq!(g.ok("enchant @s sharpness 2"), 1);
    assert_eq!(on_sword(&g), Some(tag(r#"{"minecraft:sharpness":2}"#)));
}

/// 能力 commands-items / enchant 命令 / 附不上
#[test]
fn enchant_refuses_official() {
    check_refused(&mut modded());
}

// ---------------- 战利品里的附魔 ----------------

/// 引擎有的那些；没有的物品照样掷随机数，只是最后不给（同 sim 的 `jar_loot_tables`）。
fn known(t: Tag) -> Vec<Tag> {
    let Tag::List(l) = t else { panic!("不是列表：{t}") };
    l.into_iter().filter(|t| t.as_compound().and_then(|c| c.get("id")?.as_str()).is_some_and(|id| world::reg().item(id).is_some())).collect()
}

/// 这叠东西有没有组件 `key`。
fn has(t: &Tag, key: &str) -> bool {
    t.as_compound().and_then(|c| c.get("components")?.as_compound()).is_some_and(|c| c.contains_key(key))
}

/// 能力 enchantments / 战利品里的附魔 / 箱子的表
///
/// 没装模组时的对照在 sim 的 `jar_loot_tables::same_seed_same_items`，那里没有附魔书这件物品；这里只比原版掷出了附魔的行。
#[test]
fn same_seed_same_enchantments() {
    const ROLLS: &str = include_str!("../../../../crates/sim/tests/data/loot_rolls.tsv");
    let mut g = modded();
    let (mut books, mut gear, mut wrong) = (0, 0, Vec::new());
    let rows: Vec<&str> = ROLLS.lines().filter(|l| l.contains("enchantments\"")).collect();
    for l in &rows {
        let [what, table, "-", _, seed, want] = l.split('\t').collect::<Vec<_>>()[..] else { panic!("这一行不对：{l}") };
        let seed: i64 = seed.parse().expect("种子");
        let want = known(snbt::parse(want).unwrap_or_else(|e| panic!("{e:?}：{l}")));
        books += want.iter().filter(|t| has(t, "minecraft:stored_enchantments")).count();
        gear += want.iter().filter(|t| has(t, "minecraft:enchantments")).count();
        let got = match what {
            "roll" => known(g.commands.roll_table(&mut g.host, table, None, seed).unwrap_or_else(|| panic!("没有表 {table}"))),
            "fill" => {
                g.ok(&format!("setblock 0 70 0 chest{{LootTable:\"{table}\",LootTableSeed:{seed}L}} replace"));
                // 数一遍里面的东西就装好了
                g.run("execute if items block 0 70 0 container.* *");
                // 和上一箱一模一样时，`set` 会报"没有改动"
                g.run("data remove storage t:t b");
                g.ok("data modify storage t:t b set from block 0 70 0");
                let b = snbt::parse(&g.storage("t:t").expect("存储")).expect("SNBT");
                g.ok("setblock 0 70 0 air");
                known(b.as_compound().and_then(|c| c.get("b")?.as_compound()?.get("Items").cloned()).expect("箱子里应有东西"))
            }
            w => panic!("没见过的种类 {w}"),
        };
        if got != want {
            wrong.push(format!("{what} {table} {seed}\n  原版 {}\n  这里 {}", Tag::List(want), Tag::List(got)));
        }
    }
    // 附魔书一本都没有因为引擎没有这件物品而略过
    assert_eq!(books, ROLLS.matches("\"minecraft:stored_enchantments\"").count(), "对照数据里的附魔书都要比到");
    assert!(books > 20 && gear > 100, "比的太少：{books} 本附魔书、{gear} 件附了魔的东西");
    assert!(wrong.is_empty(), "{} 行里 {} 行和原版不一样，前 30 行：\n{}", rows.len(), wrong.len(), wrong[..wrong.len().min(30)].join("\n"));
}

/// 能力 enchantments / 战利品里的附魔 / 书
#[test]
fn official_sharpness_on_a_book() {
    check_book(&mut modded());
}
