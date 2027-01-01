//! 每种职业五级的全部交易，和从官方 26.3 jar 导出的 `villager_trades.tsv` 逐笔比
//! （openspec 变更 vanilla-extra-villager-mob，规格 villager-trading 的「一级里掷出哪几笔」）。
//! 读本机的官方 jar，找不到 jar 就失败。数据里要的个数超过这种物品一叠的，照原版 `TradeCost.toItemCost` 压到一叠（书与笔写 2 个，要 1 个）。

use crate::vanilla_extra::{game, kind};
use crate::villages_jar::WITH;
use modtest::commandhost::CommandGame;
use modtest::sim::commands::Commands;
use modtest::sim::commands::packs::Packs;
use modtest::sim::components;
use modtest::sim::trading::MerchantOffer;
use std::collections::BTreeSet;
use vanilla_extra::villager::Villager;
use vanilla_extra::zombie_villager::TYPES;

/// 探险地图的交易。指向的结构找不到时原版丢掉这一笔（`filtered` 的 `on_fail: discard`），
/// 所以在没有结构的世界里一笔也掷不出来；有村庄的世界见 [`village_maps`]。
const UNLOCATABLE: [&str; 10] = [
    "plains_village_map",
    "desert_village_map",
    "savanna_village_map",
    "snowy_village_map",
    "taiga_village_map",
    "jungle_pyramid_map",
    "swamp_hut_map",
    "ocean_monument_map",
    "woodland_mansion_map",
    "buried_trial_chambers_map",
];

/// 每种村民每一级掷几次：最长的一级有 37 笔、一次两笔，800 次里漏掉一笔的机会不到 10⁻¹⁷。
const ROLLS: usize = 800;
/// [`village_maps`] 每种村民最多掷几次：一次出两笔，这么多次足够掷全。
const VILLAGE_ROLLS: usize = 100;

/// 表里的一行。
struct Row {
    level: u8,
    /// 哪些种类的村民才有；空的是都有。
    types: Vec<&'static str>,
    /// 掷附魔会加价：付的个数只比下限。
    dearer: bool,
    trade: Trade,
}

/// (付什么, 几个, 再付什么, 几个, 得什么, 几个, 能换几次, 经验, 系数)
type Trade = (&'static str, i32, &'static str, i32, &'static str, i32, i32, i32, &'static str);

fn table(job: &str) -> Vec<Row> {
    let rows: Vec<Row> = include_str!("villager_trades.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|c| c[0] == job)
        .map(|c| {
            let n = |i: usize| c[i].parse::<i32>().unwrap_or_else(|e| panic!("{c:?} 第 {i} 列：{e}"));
            Row {
                level: n(1) as u8,
                types: if c[2] == "*" { Vec::new() } else { c[2].split(',').collect() },
                dearer: c[12] == "加价",
                trade: (c[3], n(4), c[5], n(6), c[7], n(8), n(9), n(10), c[11]),
            }
        })
        .collect();
    assert!((1..=5).all(|l| rows.iter().any(|r| r.level == l)), "前提：{job} 五级都有");
    rows
}

fn trade(o: &MerchantOffer, factor: &'static str) -> Trade {
    let b = o.cost_b.as_ref();
    let a = &o.base_cost_a;
    (a.stack.name(), a.count(), b.map_or("-", |c| c.stack.name()), b.map_or(0, |c| c.count()), o.result.name(), o.result.count as i32, o.max_uses, o.xp, factor)
}

/// 每一级、每种村民掷很多次：掷出来的都在表里，表里不用找结构的都掷得出来。
fn check(job: &str) {
    let jar = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let (game, _rules) = game();
    let mut g = CommandGame::new();
    g.host.game = game;
    let packs = Packs::open(Some(g.datapacks.clone()), None).with_jar(Some(jar));
    g.commands = Commands::with_packs(packs, &g.host.game.hooks);
    let id = g.mob(kind("villager"), modapi::DVec3::new(0.5, 64.0, 0.5));

    let lacks = |name: &str| world::blocks::reg().item(name).is_none();
    for item in UNLOCATABLE {
        assert!(!lacks(item), "{item} 应已经有了");
    }
    let rows = table(job);
    for (ty, (name, _)) in TYPES.iter().enumerate() {
        g.host.game.mobs.get_mut(id).and_then(|m| m.data_mut::<Villager>()).expect("村民有自己的字段").ty = ty as u8;
        for level in 1..=5 {
            let mine: Vec<&Row> = rows.iter().filter(|r| r.level == level && (r.types.is_empty() || r.types.contains(name))).collect();
            let mut seen = BTreeSet::new();
            for _ in 0..ROLLS {
                for o in g.commands.roll_offers(&mut g.host, id, &format!("minecraft:{job}/level_{level}")) {
                    let found = mine.iter().position(|r| {
                        let mut t = trade(&o, r.trade.8);
                        if r.dearer && t.1 > r.trade.1 {
                            t.1 = r.trade.1;
                        }
                        t == r.trade && (o.price_multiplier - r.trade.8.parse::<f32>().expect("系数")).abs() < 1e-6
                    });
                    seen.insert(found.unwrap_or_else(|| panic!("{name} 的 {job} 第 {level} 级掷出了表里没有的：{o:?}")));
                }
            }
            let missing: Vec<_> = mine.iter().enumerate().filter(|(i, _)| !seen.contains(i)).map(|(_, r)| r.trade).collect();
            let maps = |t: &Trade| UNLOCATABLE.contains(&t.4);
            let (absent, lost): (Vec<_>, Vec<_>) = missing.into_iter().partition(maps);
            assert!(lost.is_empty(), "{name} 的 {job} 第 {level} 级没掷出：{lost:?}");
            assert_eq!(absent.len(), mine.iter().filter(|r| maps(&r.trade)).count(), "没有结构时地图不该出现：{name} 的 {job} 第 {level} 级");
        }
    }
}

/// 能力 villager-trading / 需求「一级里掷出哪几笔」 / 场景「每种职业的全部交易」
/// 有村庄的世界里制图师第 2 级：五种村庄地图都掷得出来、带着地图；还不生成的结构的地图不出现。
#[test]
fn village_maps() {
    let jar = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let (game, _rules) = game();
    let mut g = CommandGame::new();
    g.host.game = game;
    g.host.terrain = Some(WITH.clone());
    let packs = Packs::open(Some(g.datapacks.clone()), None).with_jar(Some(jar));
    g.commands = Commands::with_packs(packs, &g.host.game.hooks);
    let id = g.mob(kind("villager"), modapi::DVec3::new(0.5, 64.0, 0.5));

    let rows = table("cartographer");
    let mut villages = BTreeSet::new();
    for (ty, (name, _)) in TYPES.iter().enumerate() {
        g.host.game.mobs.get_mut(id).and_then(|m| m.data_mut::<Villager>()).expect("村民有自己的字段").ty = ty as u8;
        let mine: Vec<&Row> = rows.iter().filter(|r| r.level == 2 && (r.types.is_empty() || r.types.contains(name))).collect();
        let want: BTreeSet<&str> = mine.iter().map(|r| r.trade.4).filter(|i| i.ends_with("_village_map")).collect();
        let mut seen = BTreeSet::new();
        for _ in 0..VILLAGE_ROLLS {
            // 每一座只给一次，清掉记录免得越找越远
            g.host.game.lv.claimed_structures.clear();
            for o in g.commands.roll_offers(&mut g.host, id, "minecraft:cartographer/level_2") {
                let item = o.result.name();
                if !item.ends_with("_map") {
                    continue;
                }
                assert!(want.contains(item), "{name} 掷出了不该有的地图：{o:?}");
                assert!(mine.iter().any(|r| trade(&o, r.trade.8) == r.trade), "和表里的不一样：{o:?}");
                assert!(components::get(&o.result, "minecraft:map_id").is_some(), "地图应带编号：{o:?}");
                seen.insert(item);
            }
            if seen == want {
                break;
            }
        }
        assert_eq!(seen, want, "{name} 没掷全");
        villages.extend(seen);
    }
    assert_eq!(villages.len(), 5, "五种村庄地图都要掷到过：{villages:?}");
}

macro_rules! jobs {
    ($($job:ident)*) => {$(
        /// 能力 villager-trading / 需求「一级里掷出哪几笔」 / 场景「每种职业的全部交易」
        #[test]
        fn $job() {
            check(stringify!($job));
        }
    )*};
}

jobs!(armorer butcher cartographer cleric farmer fisherman fletcher leatherworker librarian mason shepherd toolsmith weaponsmith);
