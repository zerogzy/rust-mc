//! 场景测试：enchantment-loot 的「附了魔的工具挖方块」「精准采集的别的作用」「抢夺」「火焰附加烤熟掉落」
//! （openspec 变更 enchantment-loot，任务 2.1、3.1）。附魔和战利品表从官方 26.3 jar 里读，找不到 jar 就失败；
//! CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 数次数的用 `modtest::Game` 连着挖、连着打，中间不走刻；随机数的种子固定，每次跑结果一样。
//! 「一下打死」要看点火和掉落谁先谁后，走 `game::Game` 的真路径。
//! 「没有附魔的不变」由 sim 的单元测试钉着。

use crate::enchantment_effects_jar::{AHEAD, Ench, NONE, Play, carries, text};
use crate::vanilla_extra::kind;
use glam::{DVec3, IVec3};
use modapi::EquipmentSlot;
use modtest::commandhost::CommandGame;
use modtest::sim;
use modtest::{Game, block};
use sim::commands::nbt::Tag;
use sim::components::get;
use sim::gamerules::Rule;
use sim::item::{Slot, Stack};
use sim::level::{Event, View};
use sim::mob::bee::{Guest, Hive};
use sim::mob::{Kind, PLAYER, Pickup};
use std::collections::BTreeSet;
use std::path::PathBuf;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

const SILK: Ench<'static> = &[("silk_touch", 1)];
const FORTUNE: Ench<'static> = &[("fortune", 3)];
const LOOTING: Ench<'static> = &[("looting", 3)];
const FIRE: Ench<'static> = &[("fire_aspect", 1)];

/// 挖的方块放在这一格，下面是石头，玩家不挡着。
const AT: IVec3 = IVec3::new(0, 64, 2);
/// 打的生物站在这里。
const NEAR: DVec3 = DVec3::new(0.5, 64.0, 2.5);

/// 掉的东西：(名字, 几个)，一堆一条。
type Drops = Vec<(&'static str, u32)>;

fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

/// 装着 `vanilla_extra`、附魔从 jar 里读的一局：玩家是生存模式，不自然生成生物。
fn field() -> CommandGame {
    let mut c = crate::enchantments::game(Some(&jar()));
    let all = c.commands.enchantments().clone();
    assert!(all.len() >= 43, "前提：读到了 jar 里的附魔");
    let g = &mut c.host.game;
    g.lv.enchantments = all;
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    c
}

/// 用命令造一件，附魔正好是这些。
#[track_caller]
fn make(c: &mut CommandGame, item: &str, ench: Ench) -> Slot {
    c.ok(&format!("item replace entity @s weapon.mainhand with {}", text(item, ench)));
    let s = c.host.items[0].clone();
    carries(s.clone(), item, ench);
    s
}

fn list(stacks: &[Stack]) -> Drops {
    stacks.iter().map(|s| (s.name(), s.count as u32)).collect()
}

/// 掉了几个 `name`。
fn count(d: &[(&str, u32)], name: &str) -> u32 {
    d.iter().filter(|x| x.0 == name).map(|x| x.1).sum()
}

/// 事件里掉出来的东西；事件都取走。
fn thrown(events: &mut Vec<Event>) -> Vec<Stack> {
    let all = std::mem::take(events).into_iter();
    all.filter_map(|e| if let Event::Throw { stack, .. } | Event::Pop { stack, .. } = e { Some(stack) } else { None }).collect()
}

/// `n` 在 `total` 里占的份和 `want` 差不到 `tolerance`。
#[track_caller]
fn share(what: &str, n: usize, total: usize, want: f64, tolerance: f64) {
    let got = n as f64 / total as f64;
    assert!((got - want).abs() < tolerance, "{what}：{total} 次里 {n} 次，占 {got:.4}，应是 {want} 上下 {tolerance}");
}

/// 平均数和 `want` 差不到 `tolerance`。
#[track_caller]
fn mean(what: &str, sum: u32, total: usize, want: f64, tolerance: f64) {
    let got = sum as f64 / total as f64;
    assert!((got - want).abs() < tolerance, "{what}：平均 {got:.4}，应是 {want} 上下 {tolerance}");
}

/// 在 [`AT`] 放一块，用 `tool` 挖掉，得到掉的东西。
#[track_caller]
fn dig_stacks(g: &mut Game, b: BlockId, tool: Slot) -> Vec<Stack> {
    g.held = tool;
    g.world.set(AT, b);
    assert_eq!(View::block(&g.world, AT), b, "前提：方块放好了");
    g.lv.events.clear();
    assert!(g.dig(AT), "前提：挖掉了");
    thrown(&mut g.lv.events)
}

#[track_caller]
fn dig(g: &mut Game, b: BlockId, tool: Slot) -> Drops {
    list(&dig_stacks(g, b, tool))
}

/// 手里换成 `tool`，走一刻，生物那边才看得到附魔的注册表和这身装备。
#[track_caller]
fn arm(g: &mut Game, tool: Slot) {
    wipe(g);
    g.held = tool.clone();
    g.mob_ticks(1);
    assert!(g.mobs.enchantments.len() >= 43, "前提：生物那边有附魔的注册表");
    assert_eq!(g.mobs.gear[&PLAYER][EquipmentSlot::MainHand as usize], tool, "前提：生物那边知道玩家手里是什么");
}

/// 清掉生物、箭和记下的事，连着打几万只也不越积越多。
fn wipe(g: &mut Game) {
    g.mobs.list.clear();
    g.mobs.shots.clear();
    g.mobs.slain.clear();
    g.mobs.out = Default::default();
}

/// 玩家用手里的（先 [`arm`]）一下打死一只没着火的，得到掉的东西。
#[track_caller]
fn slay(g: &mut Game, kind: Kind, helmet: Slot) -> Drops {
    let id = g.mobs.spawn(kind, NEAR, false, false);
    let m = g.mobs.get_mut(id).unwrap();
    m.set_item_slot(EquipmentSlot::Head, helmet);
    assert!(m.alive() && m.fire <= 0, "前提：活着，没着火");
    let d = list(&g.kill(id, true));
    assert!(!g.mobs.get(id).unwrap().alive(), "前提：打死了");
    wipe(g);
    d
}

/// 拿着 `bow` 射一支箭，飞到一半手里换成 `then`，箭射死一头没着火的牛，得到掉的东西。
#[track_caller]
fn shoot_then_hold(g: &mut Game, bow: Slot, then: Slot) -> Drops {
    wipe(g);
    // 箭头一刻飞 3 格，第二刻才碰到
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 5.5), false, false);
    let m = g.mobs.get_mut(cow).unwrap();
    (m.health, m.on_ground) = (1.0, true);
    g.held = bow.clone();
    // 低头 10 度，打在牛身上
    (g.player.y_rot, g.player.x_rot) = (0.0, 10.0);
    let arrow = Stack::named("arrow", 1).expect("有箭").id;
    let id = g.mobs.shoot_arrow_by_player(PLAYER, &g.player, arrow, 3.0, 0.0, false, Pickup::Disallowed);
    g.mobs.fired_from(id, bow);
    g.mob_ticks(1);
    assert!(g.mobs.shots.len() == 1 && g.mobs.get(cow).is_some_and(|m| m.alive()), "前提：箭还在飞，牛还活着");
    g.held = then;
    for _ in 0..5 {
        g.mob_ticks(1);
        if g.mobs.shots.is_empty() {
            break;
        }
    }
    let m = g.mobs.get(cow).expect("牛的尸体还在");
    assert!(!m.alive() && g.mobs.shots.is_empty(), "前提：箭射死了牛");
    assert!(m.fire <= 0, "前提：牛没着火");
    list(&thrown(&mut g.mobs.out.events))
}

// ---------------- 附了魔的工具挖方块 ----------------

// enchantment-loot / 附了魔的工具挖方块 / 精准采集
#[test]
fn 精准采集() {
    let mut c = field();
    let (silk, plain) = (make(&mut c, "diamond_pickaxe", SILK), make(&mut c, "diamond_pickaxe", NONE));
    let g = &mut c.host.game;
    for name in ["stone", "diamond_ore", "glass", "grass_block", "ice", "sea_lantern"] {
        assert_eq!(dig(g, block(name), silk.clone()), [(name, 1)], "精准采集挖 {name}");
    }
    assert_eq!(dig(g, block("stone"), plain.clone()), [("cobblestone", 1)]);
    assert_eq!(dig(g, block("diamond_ore"), plain.clone()), [("diamond", 1)]);
    assert_eq!(dig(g, block("glass"), plain), [], "没有附魔时玻璃不掉");
}

// enchantment-loot / 附了魔的工具挖方块 / 时运挖矿
// `ApplyBonusCount.OreDrops`：1 × (max(0, nextInt(3 + 2) − 1) + 1)
#[test]
fn 时运挖矿() {
    let mut c = field();
    let pick = make(&mut c, "diamond_pickaxe", FORTUNE);
    let g = &mut c.host.game;
    let ore = block("diamond_ore");
    let mut seen = [0usize; 5];
    for _ in 0..5000 {
        let d = dig(g, ore, pick.clone());
        let [("diamond", n @ 1..=4)] = d[..] else { panic!("每次掉 1～4 个钻石：{d:?}") };
        seen[n as usize] += 1;
    }
    for (n, want) in [(1, 0.4), (2, 0.2), (3, 0.2), (4, 0.2)] {
        share(&format!("掉 {n} 个"), seen[n], 5000, want, 0.03);
    }
}

// enchantment-loot / 附了魔的工具挖方块 / 时运挖红石和作物
// 红石矿石：4～5 加 nextInt(3 + 1)；胡萝卜（jar 的 blocks/carrots.json）：两个池各 1 个，长熟了的那个池再加 3 + 3 次、
// 每次 0.5714286，没有附魔时是 3 次，所以是 2～8 个和 2～5 个，平均多 1.714 个。
// 海晶灯：2～3 加 0～3，最多 5
#[test]
fn 时运挖红石和作物() {
    let mut c = field();
    let (pick, plain) = (make(&mut c, "diamond_pickaxe", FORTUNE), make(&mut c, "diamond_pickaxe", NONE));
    let g = &mut c.host.game;
    for (name, item, want) in [("redstone_ore", "redstone", 4..=8), ("sea_lantern", "prismarine_crystals", 2..=5)] {
        let b = block(name);
        let mut seen = BTreeSet::new();
        for _ in 0..2000 {
            let d = dig(g, b, pick.clone());
            assert!(d.len() == 1 && d[0].0 == item, "{name} 掉的是 {item}：{d:?}");
            seen.insert(d[0].1);
        }
        assert_eq!(seen, want.collect::<BTreeSet<u32>>(), "{name} 掉过哪些个数");
    }

    // 紫水晶簇：镐挖是 4 个，乘 1～4。这张表用的物品标签规则表里没有，从 jar 里读
    let cluster = block("amethyst_cluster");
    let seen: BTreeSet<u32> = (0..500).map(|_| count(&dig(g, cluster, pick.clone()), "amethyst_shard")).collect();
    assert_eq!(seen, [4, 8, 12, 16].into(), "紫水晶簇掉过哪些个数");

    let carrots = reg().with(block("carrots"), "age", "7");
    assert!(reg().is(carrots, "age", "7"), "前提：长熟了");
    let mut average = |tool: Slot, n: usize, most: u32| -> f64 {
        let mut sum = 0;
        for _ in 0..n {
            let d = dig(g, carrots, tool.clone());
            let k = count(&d, "carrot");
            assert!(d.iter().all(|x| x.0 == "carrot") && (2..=most).contains(&k), "{d:?}");
            sum += k;
        }
        sum as f64 / n as f64
    };
    // 没有附魔的多挖一些，对照的平均数才准
    let (more, base) = (average(pick, 2000, 8), average(plain, 10_000, 5));
    assert!((1.6..=1.8).contains(&(more - base)), "有时运平均 {more}，没有 {base}，差 {}", more - base);
}

// enchantment-loot / 附了魔的工具挖方块 / 时运挖树叶和沙砾
// jar 的 blocks/gravel.json、oak_leaves.json：`table_bonus` 的第四档分别是 1.0、0.1
#[test]
fn 时运挖树叶和沙砾() {
    let mut c = field();
    let (shovel, hoe) = (make(&mut c, "diamond_shovel", FORTUNE), make(&mut c, "diamond_hoe", FORTUNE));
    let g = &mut c.host.game;
    let (gravel, leaves) = (block("gravel"), block("oak_leaves"));
    for _ in 0..200 {
        assert_eq!(dig(g, gravel, shovel.clone()), [("flint", 1)]);
    }
    let mut saplings = 0;
    for _ in 0..5000 {
        let d = dig(g, leaves, hoe.clone());
        assert_eq!(count(&d, "oak_leaves"), 0, "时运不掉树叶自己：{d:?}");
        saplings += (count(&d, "oak_sapling") > 0) as usize;
    }
    share("橡树叶掉树苗", saplings, 5000, 0.1, 0.02);
}

// enchantment-loot / 附了魔的工具挖方块 / 精准采集和时运都有
#[test]
fn 精准采集和时运都有() {
    let mut c = field();
    let pick = make(&mut c, "diamond_pickaxe", &[("fortune", 3), ("silk_touch", 1)]);
    let g = &mut c.host.game;
    for _ in 0..50 {
        assert_eq!(dig(g, block("diamond_ore"), pick.clone()), [("diamond_ore", 1)]);
    }
}

// enchantment-loot / 附了魔的工具挖方块 / 工具不对
#[test]
fn 工具不对() {
    let mut c = field();
    let (wood, iron) = (make(&mut c, "wooden_pickaxe", FORTUNE), make(&mut c, "iron_pickaxe", FORTUNE));
    let g = &mut c.host.game;
    let ore = block("diamond_ore");
    for _ in 0..50 {
        assert!(count(&dig(g, ore, iron.clone()), "diamond") > 0, "前提：同样的附魔，铁镐挖得出来");
        assert_eq!(dig(g, ore, wood.clone()), [], "木镐挖不出来");
    }
}

// ---------------- 精准采集的别的作用 ----------------

// enchantment-loot / 精准采集的别的作用 / 挖冰
#[test]
fn 挖冰() {
    let mut c = field();
    let (silk, plain) = (make(&mut c, "diamond_pickaxe", SILK), make(&mut c, "diamond_pickaxe", NONE));
    let g = &mut c.host.game;
    assert!(!g.actor().creative(), "前提：生存模式");
    assert_eq!(View::block(&g.world, AT - IVec3::Y), STONE, "前提：冰的下面是石头");

    let d = dig(g, block("ice"), silk);
    assert_eq!(View::block(&g.world, AT), AIR, "精准采集不留下水");
    assert_eq!(d, [("ice", 1)]);

    let d = dig(g, block("ice"), plain);
    assert!(reg().same_block(View::block(&g.world, AT), block("water")), "没有附魔的留下水");
    assert_eq!(d, []);
}

// enchantment-loot / 精准采集的别的作用 / 带着蜜蜂搬走
#[test]
fn 带着蜜蜂搬走() {
    let mut c = field();
    let (silk, plain) = (make(&mut c, "diamond_axe", SILK), make(&mut c, "diamond_axe", NONE));
    let g = &mut c.host.game;
    let nest = reg().with(block("bee_nest"), "honey_level", "3");
    assert!(reg().is(nest, "honey_level", "3"), "前提：蜂蜜 3 级");
    let bee = Guest { min: 600, health: 10.0, ..Guest::default() };
    let home = Hive { bees: vec![bee, Guest { nectar: true, ..bee }] };
    let flying = |g: &Game| g.mobs.list.iter().filter(|m| m.kind == Kind::Bee).count();

    // 前提：没有附魔时，20 刻里两只都出来了，蜂巢不掉
    g.mobs.hives.insert(AT, home.clone());
    assert_eq!(dig(g, nest, plain), []);
    g.mob_ticks(20);
    assert_eq!(flying(g), 2, "前提：没有附魔的挖掉，蜜蜂出来");

    wipe(g);
    g.mobs.hives.clear();
    g.mobs.hives.insert(AT, home);
    let got = dig_stacks(g, nest, silk);
    assert_eq!(list(&got), [("bee_nest", 1)]);
    let item = got.into_iter().next().unwrap();
    let bees = get(&item, "minecraft:bees");
    assert!(matches!(&bees, Some(Tag::List(l)) if l.len() == 2), "物品里有两只蜜蜂：{bees:?}");
    let honey = Tag::Compound([("honey_level".to_string(), Tag::String("3".into()))].into());
    assert_eq!(get(&item, "minecraft:block_state"), Some(honey), "物品上写着蜂蜜 3 级");
    g.mob_ticks(20);
    assert_eq!(flying(g), 0, "没有蜜蜂出来");
    assert!(!g.mobs.hives.contains_key(&AT), "原来那一格不再记着蜂巢");

    // 换一格放，不会是原来那一格留着的
    let on = AT + IVec3::new(2, -1, 0);
    let (p, id) = g.place_stack(item, on).expect("放得下");
    assert_eq!(p, on + IVec3::Y);
    assert_eq!(View::block(&g.world, p), id, "前提：真的放在世界里了");
    assert!(reg().same_block(id, nest) && reg().is(id, "honey_level", "3"), "蜂蜜还是 3 级：{:?}", reg().get(id, "honey_level"));
    assert_eq!(g.mobs.hives.get(&p).map(|h| h.bees.len()), Some(2), "还是两只蜜蜂");
    assert_eq!(flying(g), 0, "放下时也没有蜜蜂出来");
}

// ---------------- 抢夺 ----------------

// enchantment-loot / 抢夺 / 多掉东西
// 表里 0～2 张，抢夺加 round(3 × 0～1)，平均 1 + 1.5
#[test]
fn 多掉东西() {
    let mut c = field();
    let (looting, plain) = (make(&mut c, "diamond_sword", LOOTING), make(&mut c, "diamond_sword", NONE));
    let g = &mut c.host.game;
    // 没有附魔的规格没写容差：标准差 0.816 / √2000 = 0.018，留 5 个
    for (sword, most, want, tolerance) in [(looting, 5, 2.5, 0.15), (plain, 2, 1.0, 0.1)] {
        arm(g, sword);
        let (mut sum, mut seen) = (0, BTreeSet::new());
        for _ in 0..2000 {
            let n = count(&slay(g, Kind::Cow, None), "leather");
            sum += n;
            seen.insert(n);
        }
        assert_eq!(seen, (0..=most).collect::<BTreeSet<u32>>(), "每头掉过几张皮革");
        mean("皮革", sum, 2000, want, tolerance);
    }
}

// enchantment-loot / 抢夺 / 稀有掉落
// jar 的 entities/zombie.json：没有附魔 0.025，有的 0.035 + 0.01 × (级数 − 1)
#[test]
fn 稀有掉落() {
    let mut c = field();
    let (looting, plain) = (make(&mut c, "diamond_sword", LOOTING), make(&mut c, "diamond_sword", NONE));
    let g = &mut c.host.game;
    let zombie = kind("zombie");
    for (what, sword, want) in [("抢夺 III", looting, 0.055), ("没有附魔", plain, 0.025)] {
        arm(g, sword);
        let mut rare = 0;
        for _ in 0..20_000 {
            let d = slay(g, zombie, None);
            let n: u32 = ["iron_ingot", "carrot", "potato"].iter().map(|x| count(&d, x)).sum();
            assert!(n <= 1, "三样里至多掉一个：{d:?}");
            rare += n as usize;
        }
        share(what, rare, 20_000, want, 0.006);
    }
}

// enchantment-loot / 抢夺 / 身上的装备
// `DEFAULT_EQUIPMENT_DROP_CHANCE` 0.085，looting.json 的 `equipment_drops` 每级加 0.01
#[test]
fn 身上的装备() {
    let mut c = field();
    let helmet = make(&mut c, "iron_helmet", NONE);
    let (looting, plain) = (make(&mut c, "diamond_sword", LOOTING), make(&mut c, "diamond_sword", NONE));
    let g = &mut c.host.game;
    let zombie = kind("zombie");
    let id = g.mobs.spawn(zombie, NEAR, false, false);
    assert_eq!(g.mobs.get(id).unwrap().drop_chances().0, [0.085; 6], "前提：装备掉落的概率是默认的");
    for (what, sword, want) in [("抢夺 III", looting, 0.115), ("没有附魔", plain, 0.085)] {
        arm(g, sword);
        let mut helmets = 0;
        for _ in 0..20_000 {
            helmets += count(&slay(g, zombie, helmet.clone()), "iron_helmet") as usize;
        }
        share(what, helmets, 20_000, want, 0.009);
    }
}

// enchantment-loot / 抢夺 / 换成别的再打死
// 反过来的也看：射的时候拿着抢夺的剑、箭到的时候空着手，不算
#[test]
fn 换成别的再打死() {
    let mut c = field();
    let (bow, sword) = (make(&mut c, "bow", NONE), make(&mut c, "diamond_sword", LOOTING));
    let g = &mut c.host.game;
    // 标准差是 1.258 / √1000 = 0.04 和 0.816 / √1000 = 0.026，留 5 个以上；抢夺 II 平均是 2，分得开
    for (what, first, then, want) in [("射完换成抢夺 III", &bow, &sword, 2.5), ("射完换成空手", &sword, &None, 1.0)] {
        let sum = (0..1000).map(|_| count(&shoot_then_hold(g, first.clone(), then.clone()), "leather")).sum();
        mean(what, sum, 1000, want, 0.2);
    }
}

// enchantment-loot / 抢夺 / 不是谁打死的
#[test]
fn 不是谁打死的() {
    let mut c = field();
    let sword = make(&mut c, "diamond_sword", LOOTING);
    let g = &mut c.host.game;
    arm(g, sword.clone());
    // 400 头一起从 30 格高摔下来，隔 3 格一头，都在玩家身边 64 格以内
    for i in 0..400 {
        let at = DVec3::new((i % 20 - 10) as f64 * 3.0 + 2.0, 94.0, (i / 20 - 10) as f64 * 3.0 + 2.0);
        let id = g.mobs.spawn(Kind::Cow, at, false, false);
        assert_eq!(g.mobs.get(id).unwrap().attacker, 0, "前提：没有谁打过它");
    }
    let mut got = Drops::new();
    for _ in 0..100 {
        g.mob_ticks(1);
        got.extend(list(&thrown(&mut g.mobs.out.events)));
        if g.mobs.list.iter().all(|m| !m.alive()) {
            break;
        }
    }
    assert!(g.mobs.list.iter().all(|m| !m.alive()), "前提：都摔死了");
    assert_eq!(g.mobs.gear[&PLAYER][EquipmentSlot::MainHand as usize], sword, "前提：玩家一直拿着剑");
    // 一头掉一堆：皮革 0～2，生牛肉 1～3。按抢夺 III 算的，400 头里总有更多的
    assert_eq!(got.iter().filter(|d| d.0 == "beef").count(), 400, "前提：每头掉一堆生牛肉");
    let most = |name: &str| got.iter().filter(|d| d.0 == name).map(|d| d.1).max();
    assert_eq!((most("leather"), most("beef")), (Some(2), Some(3)));
    // 标准差 0.816 / √400 = 0.041，留 5 个
    mean("皮革", count(&got, "leather"), 400, 1.0, 0.2);
}

// ---------------- 火焰附加烤熟掉落 ----------------

// enchantment-loot / 火焰附加烤熟掉落 / 一下打死
// 真的打：火焰附加在打伤以后才点火（`EnchantmentHelper.doPostAttackEffects`），掉落那时还没着火
#[test]
fn 一下打死() {
    let mut p = Play::new();
    // (哪种, 生的, 熟的, 肉最多几个, 别的掉落的结尾, 最多几个)
    let animals = [
        (Kind::Cow, "beef", "cooked_beef", 3, "leather", 2),
        (Kind::Pig, "porkchop", "cooked_porkchop", 3, "", 0),
        (Kind::Sheep, "mutton", "cooked_mutton", 2, "_wool", 1),
        (Kind::Chicken, "chicken", "cooked_chicken", 1, "feather", 2),
    ];
    for (ench, hot) in [(NONE, false), (FIRE, true)] {
        p.hold("diamond_sword", ench);
        for (animal, raw, cooked, meat, other, most) in animals {
            let (want, mut others) = (if hot { cooked } else { raw }, 0);
            // 皮革、羽毛三次里有一次不掉，20 次总有掉的
            for _ in 0..20 {
                p.g.mobs.list.clear();
                p.g.mobs.out.events.clear();
                p.g.lv.events.clear();
                // `Play::mob` 看过没着火
                let id = p.mob(animal, AHEAD);
                p.g.mobs.get_mut(id).unwrap().health = 1.0;
                p.attack(id);
                assert!(!p.g.mobs.get(id).unwrap().alive(), "前提：一下打死了");
                let mut d = list(&thrown(&mut p.g.mobs.out.events));
                d.extend(list(&thrown(&mut p.g.lv.events)));
                let (food, rest): (Drops, Drops) = d.into_iter().partition(|x| x.0 == raw || x.0 == cooked);
                assert!(food.len() == 1 && food[0].0 == want && (1..=meat).contains(&food[0].1), "{ench:?}：掉的肉应是 {want}，是 {food:?}");
                let n: u32 = rest.iter().map(|x| x.1).sum();
                assert!(n <= most && rest.iter().all(|x| x.0.ends_with(other)), "{ench:?}：别的照旧，是 {rest:?}");
                others += n;
            }
            assert_eq!(others > 0, most > 0, "{ench:?}：打 {raw} 的那种，别的掉了 {others} 个");
        }
    }
}

// enchantment-loot / 火焰附加烤熟掉落 / 拿着剑射死
// 直接碰到牛的是箭，箭没有装备
#[test]
fn 拿着剑射死() {
    let mut c = field();
    let (bow, sword) = (make(&mut c, "bow", NONE), make(&mut c, "diamond_sword", FIRE));
    let g = &mut c.host.game;
    arm(g, sword.clone());
    assert!(count(&slay(g, Kind::Cow, None), "cooked_beef") > 0, "前提：拿这把剑直接打死的是熟的");
    for _ in 0..50 {
        let d = shoot_then_hold(g, bow.clone(), sword.clone());
        assert!(count(&d, "beef") > 0 && count(&d, "cooked_beef") == 0, "射死的掉生的：{d:?}");
    }
}

// ---------------- 和 26.3 源码对照以后补的 ----------------

// enchantment-loot / 精准采集的别的作用 / 挖一窝龟蛋
#[test]
fn 挖一窝龟蛋() {
    let mut c = field();
    let (silk, plain) = (make(&mut c, "diamond_pickaxe", SILK), make(&mut c, "diamond_pickaxe", NONE));
    let g = &mut c.host.game;
    for (tool, each) in [(silk, vec![("turtle_egg", 1)]), (plain, vec![])] {
        g.held = tool;
        g.world.set(AT, reg().with(block("turtle_egg"), "eggs", "4"));
        for left in [3, 2, 1, 0] {
            g.lv.events.clear();
            assert!(g.dig(AT), "前提：挖得动");
            assert_eq!(list(&thrown(&mut g.lv.events)), each, "还剩 {left} 个时");
            let now = View::block(&g.world, AT);
            let eggs = if now == AIR { 0 } else { reg().get(now, "eggs").and_then(|n| n.parse().ok()).expect("还是龟蛋") };
            assert_eq!(eggs, left);
        }
    }
}

/// 像玩家那样在 `game::Game` 里挖掉 [`AT`] 那一格，还没走刻。
fn dig_in(p: &mut Play, tool: Slot) -> Vec<&Stack> {
    let from = p.g.lv.events.len();
    let sight = game::access::Sight(&p.w);
    let mut e = sim::place::Edits::new(&sight, &mut p.g.lv);
    e.dig_quiet(AT, tool, false);
    let l = e.finish();
    drop(e);
    game::access::EditWorld::apply(&mut p.w, &l);
    p.g.lv.events[from..].iter().filter_map(|e| if let Event::Pop { stack, .. } = e { Some(stack) } else { None }).collect()
}

/// [`AT`] 放一个住着 `n` 只蜜蜂的蜂巢，走一刻。
fn nest_in(p: &mut Play, n: usize) {
    game::access::EditWorld::apply(&mut p.w, &[(AT.to_array(), block("bee_nest"))]);
    p.g.mobs.hives.insert(AT, Hive { bees: vec![Guest { min: 60_000, health: 10.0, ..Guest::default() }; n] });
    p.tick();
    assert_eq!(p.g.mobs.hives[&AT].bees.len(), n, "前提：都在里面");
}

// `BeehiveBlock.playerDestroy`：没有精准采集的当刻全放出来，不等 10 刻一次的检查，紧接着在原处放别的蜂巢也不会丢
#[test]
fn 拆了蜂巢蜜蜂当刻出来() {
    let mut p = Play::new();
    nest_in(&mut p, 3);
    dig_in(&mut p, None);
    p.tick();
    assert_eq!(p.g.mobs.list.iter().filter(|m| m.kind == Kind::Bee).count(), 3);
    assert!(p.g.mobs.hives.get(&AT).is_none_or(|h| h.bees.is_empty()));
}

// 冻结着时生物不动，人照样能搬蜂巢；这时存盘，蜜蜂只在物品里，不能世界里也有一份
#[test]
fn 冻结着搬蜂巢() {
    let mut p = Play::new();
    p.hold("diamond_axe", SILK);
    let silk = p.g.inv.items[0].clone();
    nest_in(&mut p, 2);
    p.g.lv.tick.set_frozen(true);
    p.tick();
    let got = dig_in(&mut p, silk);
    assert!(matches!(get(got[0], "minecraft:bees"), Some(Tag::List(l)) if l.len() == 2), "蜜蜂在物品里：{got:?}");
    p.tick();
    assert!(!p.g.mobs.hives.contains_key(&AT), "世界里不再记着");
}

// `BeehiveBlockEntity.applyImplicitComponents`：命令写了五只就住五只；原处还有没放出来的也不盖掉
#[test]
fn 物品里的蜜蜂一只不少() {
    let mut c = field();
    let silk = make(&mut c, "diamond_axe", SILK);
    let g = &mut c.host.game;
    let bee = Guest { min: 60_000, health: 10.0, ..Guest::default() };
    g.mobs.hives.insert(AT, Hive { bees: vec![bee; 5] });
    let item = dig_stacks(g, block("bee_nest"), silk).into_iter().next().unwrap();
    let (p, _) = g.place_stack(item.clone(), AT - IVec3::Y).expect("放得下");
    assert_eq!((p, g.mobs.hives[&p].bees.len()), (AT, 5));
    // 方块没了、还没轮到检查，又放回一个
    g.world.set(AT, AIR);
    g.place_stack(item, AT - IVec3::Y).expect("放得下");
    assert_eq!(g.mobs.hives[&AT].bees.len(), 10);
}

// `HealOrHarmMobEffect`：扔的药水，直接碰到它的是药水，不是手里那把剑；抢夺看的是扔的人，照样算
#[test]
fn 药水毒死的不烤熟() {
    let mut c = field();
    let sword = make(&mut c, "diamond_sword", &[("fire_aspect", 2), ("looting", 3)]);
    let g = &mut c.host.game;
    arm(g, sword);
    let potion = sim::damage_type::indirect_magic(sim::damage_type::By::Player);
    let mut most = 0;
    for _ in 0..200 {
        g.mobs.spawn(Kind::Pig, NEAR, false, false);
        assert!(g.mobs.hurt_from(&g.world, 0, 1000.0, potion, PLAYER, None, 0.0), "前提：打得着");
        let d = list(&thrown(&mut g.mobs.out.events));
        assert_eq!(count(&d, "cooked_porkchop"), 0, "{d:?}");
        most = most.max(count(&d, "porkchop"));
        wipe(g);
    }
    assert!(most > 3, "抢夺照样多掉：最多 {most} 块");
}

// `EnchantedCountIncreaseFunction` 认任何活的：僵尸拿着抢夺剑打死骷髅。官方最高 3 级，用命令给 255 级才一眼分得出
#[test]
fn 生物打死的也看它手里的() {
    let mut c = field();
    let sword = make(&mut c, "diamond_sword", &[("looting", 255)]);
    let g = &mut c.host.game;
    arm(g, None);
    let mut most = 0;
    for _ in 0..5 {
        wipe(g);
        let zombie = g.mobs.spawn(kind("zombie"), NEAR, false, false);
        g.mobs.get_mut(zombie).unwrap().set_item_slot(EquipmentSlot::MainHand, sword.clone());
        let bones = g.mobs.spawn(kind("skeleton"), NEAR + DVec3::X, false, false);
        // 骷髅先打它一下，它才还手
        let (i, k) = (g.mobs.find(zombie).unwrap(), kind("skeleton"));
        assert!(g.mobs.hurt_from(&g.world, i, 1.0, sim::vitals::Cause::Mob(k), bones, Some(NEAR + DVec3::X), 0.0));
        g.mobs.get_mut(bones).unwrap().health = 1.0;
        let mut d = Vec::new();
        for _ in 0..200 {
            g.mob_ticks(1);
            d.extend(list(&thrown(&mut g.mobs.out.events)));
            if g.mobs.get(bones).is_none_or(|m| !m.alive()) {
                break;
            }
        }
        assert!(g.mobs.get(bones).is_none_or(|m| !m.alive()), "前提：僵尸打死了骷髅");
        most = most.max(count(&d, "bone"));
    }
    assert!(most > 20, "255 级抢夺，最多才掉 {most} 根骨头");
}

// `LootTable.createStackSplitter`：一叠放不下的分成几叠，不截掉
#[test]
fn 很高的抢夺分成几叠() {
    let mut c = field();
    let sword = make(&mut c, "diamond_sword", &[("looting", 255)]);
    let g = &mut c.host.game;
    arm(g, sword);
    let all: Vec<Drops> = (0..20).map(|_| slay(g, Kind::Cow, None)).collect();
    assert!(all.iter().any(|d| count(d, "leather") > 64), "{all:?}");
    assert!(all.iter().flatten().all(|s| s.1 <= 64), "一叠最多 64 个");
}

// `Mob.dropCustomDeathLoot` 传给 `processEquipmentDropChance` 的是打死它的那个，
// 所以 `enchanted: victim` 看的是打死它的那个身上的（原版就这样）
#[test]
fn 受害者那一半看打死它的() {
    let mut c = field();
    c.write(
        "data/minecraft/enchantment/rmc_test_keep.json",
        r##"{"description":"x","supported_items":"#minecraft:enchantable/head_armor","weight":1,"max_level":1,"anvil_cost":1,"slots":["head"],
            "min_cost":{"base":1,"per_level_above_first":1},"max_cost":{"base":2,"per_level_above_first":1},
            "effects":{"minecraft:equipment_drops":[{"enchanted":"victim","effect":{"type":"minecraft:add","value":1.0}}]}}"##,
    );
    c.reopen();
    let (special, plain) = (make(&mut c, "iron_helmet", &[("rmc_test_keep", 1)]), make(&mut c, "iron_helmet", NONE));
    let all = c.commands.enchantments().clone();
    let g = &mut c.host.game;
    g.lv.enchantments = all;
    let zombie = kind("zombie");
    for (mine, its, want) in [(None, &special, 0.085), (special.clone(), &plain, 1.0)] {
        // `Game::armor` 从脚到头
        g.armor = [None, None, None, mine];
        arm(g, None);
        let n = (0..2000).filter(|_| count(&slay(g, zombie, its.clone()), "iron_helmet") > 0).count();
        share("头盔", n, 2000, want, 0.02);
    }
}

// 数据包改了 `#minecraft:smelts_loot`：写死的表（牛）和 jar 的表（僵尸的土豆）都照改过的
#[test]
fn 数据包改了烤熟的标签() {
    let mut c = field();
    c.write("data/minecraft/tags/enchantment/smelts_loot.json", r#"{"values":["minecraft:sharpness"]}"#);
    c.reopen();
    let sword = make(&mut c, "diamond_sword", &[("sharpness", 1)]);
    let all = c.commands.enchantments().clone();
    let g = &mut c.host.game;
    g.lv.enchantments = all;
    arm(g, sword);
    assert!(count(&slay(g, Kind::Cow, None), "cooked_beef") > 0);
    let d: Drops = (0..5000).flat_map(|_| slay(g, kind("zombie"), None)).collect();
    assert_eq!(count(&d, "potato"), 0, "没有生的");
    assert!(count(&d, "baked_potato") > 0, "有烤熟的");
}

// enchantment-loot / 附了魔的工具挖方块（需求正文：读不到官方 jar 时当没有附魔算，写一条警告）
#[test]
fn 没有官方jar当没有附魔() {
    crate::official_recipe_folders::fresh_in("enchantment_loot_jar::没有官方jar当没有附魔", || {
        let log = world::log::Capture::start();
        modjar::set_official(None);
        modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
        let dir = modtest::RulesDir::new();
        let mut g = Game::new(&[&vanilla_extra::MOD], dir.path()).unwrap_or_else(|e| panic!("没有官方 jar 也应能启动：{e}"));
        let comps = sim::components::try_load(r#"{"minecraft:enchantments":{"minecraft:silk_touch":1}}"#, usize::MAX).expect("读得懂");
        let silk = Some(Stack::named("diamond_pickaxe", 1).expect("有钻石镐").with_comps(comps));
        assert_eq!(dig(&mut g, STONE, silk), [("cobblestone", 1)]);
        let about = log.lines().into_iter().filter(|l| l.contains("读不到官方 jar，附了魔的工具")).count();
        assert_eq!(about, 1, "应有一条警告：{:?}", log.lines());
    });
}
