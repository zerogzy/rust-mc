//! 每种职业五级的全部交易，和从官方 26.3 jar 导出的 `villager_trades.tsv` 逐笔比
//! （openspec 变更 vanilla-extra-villager-mob，规格 villager-trading 的「一级里掷出哪几笔」）。
//! 读本机的官方 jar，找不到 jar 就失败。数据里要的个数超过这种物品一叠的，照原版 `TradeCost.toItemCost` 压到一叠（书与笔写 2 个，要 1 个）。

use crate::vanilla_extra::{game, kind};
use modtest::commandhost::CommandGame;
use modtest::sim::commands::Commands;
use modtest::sim::commands::packs::Packs;
use modtest::sim::trading::MerchantOffer;
use std::collections::BTreeSet;
use vanilla_extra::villager::Villager;
use vanilla_extra::zombie_villager::TYPES;

/// 还没有的物品，和哪条线做。那条线合进来以后这里去掉它，不然「还没有」那句就失败。
const WAITING: [(&str, &str); 11] = [
    // 旗帜和盾牌
    ("shield", "旗帜"),
    // 村庄（探险地图）
    ("plains_village_map", "村庄"),
    ("desert_village_map", "村庄"),
    ("savanna_village_map", "村庄"),
    ("snowy_village_map", "村庄"),
    ("taiga_village_map", "村庄"),
    ("jungle_pyramid_map", "村庄"),
    ("swamp_hut_map", "村庄"),
    ("ocean_monument_map", "村庄"),
    ("woodland_mansion_map", "村庄"),
    ("buried_trial_chambers_map", "村庄"),
];

/// 每种村民每一级掷几次：最长的一级有 37 笔、一次两笔，800 次里漏掉一笔的机会不到 10⁻¹⁷。
const ROLLS: usize = 800;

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

/// 每一级、每种村民掷很多次：掷出来的都在表里，表里物品已经有的都掷得出来。
fn check(job: &str) {
    let jar = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let (game, _rules) = game();
    let mut g = CommandGame::new();
    g.host.game = game;
    let packs = Packs::open(Some(g.datapacks.clone()), None).with_jar(Some(jar));
    g.commands = Commands::with_packs(packs, &g.host.game.hooks);
    let id = g.mob(kind("villager"), modapi::DVec3::new(0.5, 64.0, 0.5));

    let lacks = |name: &str| world::blocks::reg().item(name).is_none();
    for (item, line) in WAITING {
        assert!(lacks(item), "{item}（{line}）已经有了，从 WAITING 里去掉");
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
            let waits = |t: &Trade| [t.0, t.2, t.4].iter().any(|i| WAITING.iter().any(|w| w.0 == *i));
            let (wait, lost): (Vec<_>, Vec<_>) = missing.into_iter().partition(waits);
            assert!(lost.is_empty(), "{name} 的 {job} 第 {level} 级没掷出：{lost:?}");
            assert_eq!(wait.len(), mine.iter().filter(|r| waits(&r.trade)).count(), "等着的那几笔不该出现：{name} 的 {job} 第 {level} 级");
        }
    }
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
