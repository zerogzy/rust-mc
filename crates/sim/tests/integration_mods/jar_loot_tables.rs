//! 命令用的战利品引擎和原版 26.3 的对照（openspec 变更 commands-items，任务 3.2）。
//!
//! 读官方 jar，缺了直接失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。对照数据 `data/loot_rolls.tsv` 由
//! `tools/命令导出/战利品.sh` 让原版自己按固定种子掷出来：同一个种子掷出的物品、个数、组件、次序都要一样。

use modtest::commandhost::CommandGame;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::item::Slot;
use std::collections::BTreeSet;
use world::blocks::reg;

fn game() -> CommandGame {
    let jar = assets::find_jar(None).expect("找不到 26.3 的官方 jar");
    CommandGame::with_jar(&jar)
}

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 官方 jar
#[test]
fn every_file_parses() {
    let (n, bad) = game().commands.check_loot();
    // 1447 张表、3 个谓词、43 个附魔
    assert!(n >= 1493, "只有 {n} 份");
    assert!(bad.is_empty(), "读不懂 {} 份：{bad:#?}", bad.len());
}

/// 能力 commands-items / 战利品表、谓词、修饰器从哪里读 / 官方 jar 的表
#[test]
fn official_table_drops_items() {
    let mut g = game();
    let n = g.ok("loot spawn ~ ~ ~ loot minecraft:chests/simple_dungeon");
    assert!(n > 0, "什么都没掉");
    assert_eq!(g.host.drops.len(), n as usize, "一叠一个掉落物");
    assert!(g.host.drops.iter().all(|d| d.pos == g.host.game.player.pos), "{:?}", g.host.drops);

    // 对照：官方 jar 里也没有的，和没给 jar 的
    assert_eq!(g.fail("loot spawn ~ ~ ~ loot minecraft:chests/rmc_nosuch"), "argument.resource_or_id.no_such_element");
    let mut bare = CommandGame::new();
    assert_eq!(bare.fail("loot spawn ~ ~ ~ loot minecraft:chests/simple_dungeon"), "argument.resource_or_id.no_such_element");
    assert!(bare.host.drops.is_empty());
}

/// 引擎有的那些：没有的物品照样占权重、照样掷随机数，只是最后不给。
fn known(t: Tag) -> Vec<Tag> {
    let Tag::List(l) = t else { panic!("不是列表：{t}") };
    l.into_iter().filter(|t| t.as_compound().and_then(|c| c.get("id")?.as_str()).is_some_and(|id| reg().item(id).is_some())).collect()
}

fn tool(g: &mut CommandGame, name: &str) -> Slot {
    let line = match name {
        "hand" => return None,
        "silk" => "diamond_pickaxe[enchantments={silk_touch:1}]",
        "fortune" => "diamond_pickaxe[enchantments={fortune:3}]",
        n => panic!("没见过的工具 {n}"),
    };
    g.host.items[0] = None;
    g.ok(&format!("give @s {line}"));
    g.host.items[0].take()
}

/// 能力 commands-items / 战利品表怎么掷 / 和原版一样
#[test]
fn same_seed_same_items() {
    let mut g = game();
    let tools: Vec<(&str, Slot)> = ["hand", "silk", "fortune"].map(|n| (n, tool(&mut g, n))).to_vec();
    let mut wrong = Vec::new();
    let mut tables = BTreeSet::new();
    let (mut lines, mut given) = (0, 0);
    for l in include_str!("../data/loot_rolls.tsv").lines() {
        let [what, table, block, with, seed, want] = l.split('\t').collect::<Vec<_>>()[..] else { panic!("这一行不对：{l}") };
        let block = match block {
            "-" => None,
            b => match reg().find(b) {
                // 引擎没有的方块掷不了
                None => continue,
                Some(b) => Some((b.base, tools.iter().find(|t| t.0 == with).expect("工具").1.clone())),
            },
        };
        let seed: i64 = seed.parse().expect("种子");
        let want = known(snbt::parse(want).unwrap_or_else(|e| panic!("{e:?}：{l}")));
        let got = match what {
            "roll" => known(g.commands.roll_table(&mut g.host, table, block, seed).unwrap_or_else(|| panic!("没有表 {table}"))),
            "fill" => {
                g.ok(&format!("setblock 0 70 0 chest{{LootTable:\"{table}\",LootTableSeed:{seed}L}} replace"));
                // 数一遍里面的东西就装好了
                g.run("execute if items block 0 70 0 container.* *");
                // 和上一箱一模一样时，`set` 会报"没有改动"
                g.run("data remove storage t:t b");
                g.ok("data modify storage t:t b set from block 0 70 0");
                let b = snbt::parse(&g.storage("t:t").expect("存储")).expect("SNBT");
                g.ok("setblock 0 70 0 air");
                known(b.as_compound().and_then(|c| c.get("b")?.as_compound()?.get("Items").cloned()).unwrap_or(Tag::List(Vec::new())))
            }
            w => panic!("没见过的种类 {w}"),
        };
        lines += 1;
        given += want.len();
        tables.insert(table);
        if got != want {
            wrong.push(format!("{what} {table} {with} {seed}\n  原版 {}\n  这里 {}", Tag::List(want), Tag::List(got)));
        }
    }
    println!("{} 张表，{lines} 行，{given} 叠", tables.len());
    assert!(tables.len() > 1000 && given > 4000, "比的太少：{} 张表、{given} 叠", tables.len());
    assert!(wrong.is_empty(), "{lines} 行里 {} 行和原版不一样，前 30 行：\n{}", wrong.len(), wrong[..wrong.len().min(30)].join("\n"));
}

/// 对照数据里真有要紧的几种：附魔、箱子里打散、和工具有关的。
#[test]
fn rolls_cover_the_hard_parts() {
    let all = include_str!("../data/loot_rolls.tsv");
    assert!(all.lines().filter(|l| l.starts_with("fill")).count() > 100);
    assert!(all.lines().filter(|l| l.contains("stored_enchantments")).count() > 20);
    let ore = |tool: &str| all.lines().find(|l| l.starts_with("roll\tminecraft:blocks/diamond_ore\t") && l.contains(&format!("\t{tool}\t1\t"))).expect("钻石矿").to_string();
    assert!(ore("silk").contains("minecraft:diamond_ore\"") && !ore("fortune").contains("minecraft:diamond_ore\""));
}
