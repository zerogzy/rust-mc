//! 场景测试：探险地图指向结构（openspec 变更 vanilla-extra-maps，specs/vanilla-extra-maps/spec.md）
//! 「探险地图指向结构」「同一座结构只给一次」「水陆的轮廓」。
//!
//! - 战利品函数 `exploration_map` 都经 `/item modify`、`/loot give` 走到，不直接调里面的函数。
//! - 默认世界是 `villages_jar::WITH`（种子 12345，启用五个结构集）。断言找不到宝藏的测试只启用村庄；固定的水陆图
//!   要改群系，「没选中的也记上」装上仓库里的测试数据包 `structures-pack` 来启用测试用的两个结构集。
//!   找不到官方 26.3 jar 就失败。
//! - 期望的村庄在这里照 26.3 `ChunkGenerator.findNearestMapStructure`、`getNearestGeneratedStructure` 的次序用
//!   `structure_starts` 自己找：从里往外一圈一圈，一圈里先 x 后 z，碰到的头一座就是。所以同一圈里后找到的可能更近，
//!   这里比的是「就是那一座」，不比距离。
//! - 期望的颜色在这里照 26.3 `MapItem.renderBiomePreviewMap` 重算。

use crate::banners::{game as world_with_player, save_edit_open, stack, tick};
use crate::vanilla_extra::setup;
use crate::villages_jar::{JAR, WITH, build, build_with, spread};
use glam::DVec3;
use modtest::commandhost::{CommandGame, text};
use modtest::sim;
use server::world::save::LevelData;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components;
use sim::item::Stack;
use sim::level::Level;
use sim::map::{Map, SIZE};
use sim::player::GameMode;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use world::generator::{Registry, installed};
use world::terrain_gen::Terrain;
use world::{BiomeKey, Identifier};

type Chunk = (i32, i32);

const ITEM: &str = "plains_village_map";
const PLAINS: &str = "minecraft:village_plains";
const DECORATIONS: &str = "minecraft:map_decorations";
/// `data/minecraft/worldgen/structure_set/villages.json`：spacing 34，separation 8。
const SPACING: i32 = 34;
const SEPARATION: i32 = 8;
/// 最小的图。画轮廓要算图里每个区块的群系，默认的比例有 32×32 个区块，这个只有 8×8 个。
const SMALL: &str = ",zoom:0";
/// 最小的图，不跳过找过的。
const SMALL_SAME: &str = ",zoom:0,skip_existing_chunks:false";

// ---------------- 一局、走函数 ----------------

/// 只启用村庄，供断言找不到埋藏宝藏的场景共用。
static VILLAGES_ONLY: LazyLock<Arc<Terrain>> = LazyLock::new(|| {
    setup();
    let mut registry = Registry::builtin();
    registry.enable_structure_set(Identifier::parse("minecraft:villages").unwrap());
    let terrain = build(&registry);
    assert_eq!(terrain.structure_sets(), ["minecraft:villages"]);
    terrain
});

/// 世界是 [`WITH`] 的一局，玩家在 (0.5, 64, 0.5)。
fn game() -> CommandGame {
    setup();
    let mut g = CommandGame::with_mods(&[&vanilla_extra::MOD], None);
    g.host.terrain = Some(WITH.clone());
    g
}

/// 手里放一张新的 `plains_village_map`，在玩家的位置用函数处理一次。`more` 是函数别的参数。
#[track_caller]
fn process_for(g: &mut CommandGame, destination: &str, more: &str) -> Stack {
    g.host.items[0] = Some(stack(ITEM, 1));
    let line = format!(r#"item modify entity @s weapon {{type:"minecraft:exploration_map",destination:"{destination}"{more}}}"#);
    let o = g.run(&line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    g.host.items[0].clone().expect("手里还有东西")
}

/// 同 [`process_for`]，找平原村庄。不看图的测试带 [`SMALL`]。
#[track_caller]
fn process(g: &mut CommandGame, more: &str) -> Stack {
    process_for(g, "#minecraft:on_plains_village_maps", more)
}

#[track_caller]
fn drawn<'a>(g: &'a CommandGame, s: &Stack) -> &'a Map {
    assert_ne!(s.tag, 0, "应有编号");
    g.host.game.lv.map(s.tag).unwrap_or_else(|| panic!("世界里应有 {} 号地图", s.tag))
}

/// 目标标记的坐标，也就是找到的结构报的位置。
#[track_caller]
fn target(s: &Stack) -> (i32, i32) {
    let all = components::get(s, DECORATIONS).expect("应有组件");
    let one = all.as_compound().and_then(|c| c.get("+")).unwrap_or_else(|| panic!("应有键是 + 的标记：{all}"));
    let of = |k: &str| {
        let v = one.as_compound().and_then(|c| c.get(k)).and_then(Tag::as_f64).unwrap_or_else(|| panic!("标记应有 {k}：{one}"));
        assert_eq!(v.fract(), 0.0, "结构报的位置是整格");
        v as i32
    };
    (of("x"), of("z"))
}

/// 物品上的标记正好是这一个。
#[track_caller]
pub(crate) fn assert_mark(s: &Stack, kind: &str, (x, z): (i32, i32)) {
    let want = snbt::parse(&format!(r#"{{"+":{{type:"minecraft:{kind}",x:{x}d,z:{z}d,rotation:180f}}}}"#)).expect("写法是对的");
    let got = components::get(s, DECORATIONS).expect("应有组件");
    assert!(components::equal(&got, &want), "{got} 应是 {want}");
}

/// `/locate structure #minecraft:on_plains_village_maps` 报的 (x, z)。
#[track_caller]
fn locate(g: &mut CommandGame) -> (i32, i32) {
    let line = "locate structure #minecraft:on_plains_village_maps";
    let o = g.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    // commands.locate.structure.success(#… (minecraft:village_plains), [x, ~, z], 距离)
    let said = text(o.feedback.first().expect("找到了要有一句话"));
    let inside = said.split_once('[').and_then(|s| s.1.split_once(']')).unwrap_or_else(|| panic!("看不懂的反馈：{said}")).0;
    let xyz: Vec<&str> = inside.split(", ").collect();
    let number = |s: &str| s.parse::<i32>().unwrap_or_else(|_| panic!("看不懂的反馈：{said}"));
    (number(xyz[0]), number(xyz[2]))
}

// ---------------- 照原版的次序找村庄 ----------------

/// 一座平原村庄：起点的区块、包围盒的两角。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Village {
    chunk: Chunk,
    min: [i32; 3],
    max: [i32; 3],
}

impl Village {
    /// `StructurePlacement.getLocatePos`：起点区块的西北角。
    fn pos(&self) -> (i32, i32) {
        (self.chunk.0 * 16, self.chunk.1 * 16)
    }

    fn center(&self) -> [i32; 3] {
        [0, 1, 2].map(|i| (self.min[i] + self.max[i]).div_euclid(2))
    }

    fn claim(&self) -> (String, Chunk) {
        (PLAINS.to_string(), self.chunk)
    }
}

/// 34×34 区块的这一格里的平原村庄；没有村庄、是别的种类都是 None。一格最多一个起点，在前 26×26 个区块里。
fn village_in(region: Chunk) -> Option<Village> {
    static SEEN: Mutex<Option<HashMap<Chunk, Option<Village>>>> = Mutex::new(None);
    if let Some(v) = SEEN.lock().unwrap().get_or_insert_default().get(&region) {
        return *v;
    }
    let span = SPACING - SEPARATION;
    let mut chunks = (0..span).flat_map(|z| (0..span).map(move |x| (region.0 * SPACING + x, region.1 * SPACING + z)));
    let start = chunks.find_map(|(x, z)| WITH.structure_starts(x, z).into_iter().find(|s| &*s.structure == PLAINS));
    let found = start.map(|s| {
        let (a, b) = (s.bounding_box.min, s.bounding_box.max);
        Village { chunk: (s.chunk.x, s.chunk.z), min: [a.x, a.y, a.z], max: [b.x, b.y, b.z] }
    });
    SEEN.lock().unwrap().get_or_insert_default().insert(region, found);
    found
}

fn region_of(x: i32, z: i32) -> Chunk {
    ((x >> 4).div_euclid(SPACING), (z >> 4).div_euclid(SPACING))
}

/// 从方块 (x, z) 起，跳过 `skip` 以后 26.3 会找到哪一座。
fn expected(x: i32, z: i32, skip: &[Village]) -> Village {
    let (rx, rz) = region_of(x, z);
    for r in 0i32..=50 {
        for dx in -r..=r {
            for dz in (-r..=r).filter(|dz| dx.abs() == r || dz.abs() == r) {
                if let Some(v) = village_in((rx + dx, rz + dz)).filter(|v| !skip.contains(v)) {
                    return v;
                }
            }
        }
    }
    panic!("前提不成立：({x}, {z}) 周围 50 圈里没有平原村庄");
}

// ---------------- 探险地图指向结构 ----------------

// vanilla-extra-maps / 探险地图指向结构 / 指着最近的村庄
#[test]
fn points_at_the_nearest_village() {
    let mut g = game();
    let want = locate(&mut g);
    assert_eq!(expected(0, 0, &[]).pos(), want, "前提：这里照原版的次序找到的和 /locate 报的一样");

    let s = process(&mut g, "");
    assert_eq!((s.name(), s.count), (ITEM, 1), "还是同一种物品");
    assert_mark(&s, "mansion", want);
    let m = drawn(&g, &s);
    // `createFresh`：一张图 128 << 2 = 512 格，按 −64 起的格子对齐
    let center = |v: i32| (v + 64).div_euclid(512) * 512 + 256 - 64;
    assert_eq!((m.center, m.scale), ([center(want.0), center(want.1)], 2));
    assert!(m.unlimited && !m.locked, "不限距离，没锁");
    assert_eq!(m.banners, []);
}

// vanilla-extra-maps / 探险地图指向结构 / 参数
#[test]
fn zoom_and_decoration() {
    let mut g = game();
    let s = process(&mut g, r#",zoom:1,decoration:"minecraft:red_x""#);
    let want = expected(0, 0, &[]).pos();
    assert_mark(&s, "red_x", want);
    let center = |v: i32| (v + 64).div_euclid(256) * 256 + 128 - 64;
    let m = drawn(&g, &s);
    assert_eq!((m.center, m.scale), ([center(want.0), center(want.1)], 1));
}

// vanilla-extra-maps / 探险地图指向结构：需求里的"找不到、世界没有结构时物品 SHALL 原样返回"
#[test]
fn unchanged_when_nothing_is_found() {
    let fresh = stack(ITEM, 1);
    let mut g = game();
    g.host.terrain = Some(VILLAGES_ONLY.clone());
    assert_eq!(process_for(&mut g, "#minecraft:on_treasure_maps", ""), fresh, "找不到");
    g.host.terrain = Some(Arc::new(Terrain::flat()));
    assert_eq!(process(&mut g, ""), fresh, "世界没有结构");
    g.host.terrain = None;
    assert_eq!(process(&mut g, ""), fresh, "没有地形");
    assert!(g.host.game.lv.maps.is_empty(), "没有多出地图");
    assert!(g.host.game.lv.claimed_structures.is_empty(), "什么都没记");

    g.host.terrain = Some(VILLAGES_ONLY.clone());
    assert_ne!(process(&mut g, SMALL).tag, 0, "对照：同一局里找得到的有编号");
}

/// 掷一次 `table`，返回掷出来的东西。
#[track_caller]
pub(crate) fn roll(g: &mut CommandGame, table: &str) -> Vec<Stack> {
    g.host.items.fill(None);
    let line = format!("loot give @s loot {table}");
    let o = g.run(&line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    g.host.items.iter().flatten().cloned().collect()
}

// vanilla-extra-maps / 探险地图指向结构 / 找不到就没有
#[test]
fn shipwreck_chest_without_treasure() {
    // 官方 jar 的 `chests/shipwreck_map.json`：第二组从这六种里掷 3 次，每次至少一个
    let usual = ["compass", "map", "clock", "paper", "feather", "book"];
    setup();
    for n in usual.into_iter().chain(["buried_treasure_map"]) {
        assert!(Stack::named(n, 1).is_some(), "前提：有物品 {n}");
    }
    let mut g = CommandGame::with_mods(&[&vanilla_extra::MOD], Some(&JAR));
    g.host.terrain = Some(VILLAGES_ONLY.clone());
    for i in 0..10 {
        let got = roll(&mut g, "minecraft:chests/shipwreck_map");
        assert!(got.iter().all(|s| s.name() != "buried_treasure_map"), "第 {i} 次：{got:?}");
        let n: u32 = got.iter().filter(|s| usual.contains(&s.name())).map(|s| s.count as u32).sum();
        assert!(n >= 3, "第 {i} 次：别的东西应有 3 组，{got:?}");
    }

    // 对照：同样写法的一组，找得到的留着，带着编号；所以上面没有是因为没找到
    for (name, tag) in [("found", "on_plains_village_maps"), ("missing", "on_treasure_maps")] {
        let table = format!(
            r##"{{"type":"minecraft:chest","pools":[{{"rolls":1,"entries":[{{"type":"minecraft:item","name":"minecraft:{ITEM}","modifier":[
                {{"type":"minecraft:exploration_map","decoration":"minecraft:red_x","destination":"#minecraft:{tag}","skip_existing_chunks":false,"zoom":1}},
                {{"type":"minecraft:filtered","item_filter":{{"predicates":{{"minecraft:map_id":{{}}}}}},"on_fail":{{"type":"minecraft:discard"}}}}
            ]}}]}}]}}"##
        );
        g.write(&format!("data/t/loot_table/{name}.json"), &table);
    }
    g.reload();
    let got = roll(&mut g, "t:found");
    let [s] = &got[..] else { panic!("应正好一张地图：{got:?}") };
    assert_eq!(s.name(), ITEM);
    assert_mark(s, "red_x", expected(0, 0, &[]).pos());
    assert_eq!(roll(&mut g, "t:missing"), []);
}

// ---------------- 同一座结构只给一次 ----------------

// vanilla-extra-maps / 同一座结构只给一次 / 连着两次
// 同一圈里先碰到的不一定更近，所以比的是圈，不比直线距离，见文件头
#[test]
fn twice_gives_two_villages() {
    let mut g = game();
    let nearest = locate(&mut g);
    let (one, two) = (process(&mut g, SMALL), process(&mut g, SMALL));
    let first = expected(0, 0, &[]);
    let second = expected(0, 0, &[first]);
    assert_eq!((target(&one), target(&two)), (first.pos(), second.pos()));
    assert_ne!(target(&one), target(&two), "不同的村庄");
    assert_ne!(one.tag, two.tag, "各有各的图");
    let ring = |v: &Village| {
        let ((ax, az), (bx, bz)) = (region_of(0, 0), region_of(v.pos().0, v.pos().1));
        (ax - bx).abs().max((az - bz).abs())
    };
    assert!(ring(&second) >= ring(&first), "第二座不会在更里面的一圈");
    assert_eq!(g.host.game.lv.claimed_structures, BTreeSet::from([first.claim(), second.claim()]));
    // 需求里的"`/locate` SHALL NOT 受影响"
    assert_eq!(locate(&mut g), nearest, "/locate 还是报最近的");
}

// vanilla-extra-maps / 同一座结构只给一次 / 就在村庄里
#[test]
fn not_the_village_you_are_in() {
    // 站在正中间时，不跳的话找到的就是这一座
    let origins = [(0, 0), (6000, 0), (0, 6000), (-6000, 0), (0, -6000)];
    let here = origins.iter().map(|&(x, z)| expected(x, z, &[])).find(|v| expected(v.center()[0], v.center()[2], &[]) == *v);
    let here = here.expect("前提：五个地方里有一座村庄，正中间找到的是它自己");
    let [x, y, z] = here.center();
    let mut g = game();
    g.host.game.player.pos = DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5);
    assert_eq!(target(&process(&mut g, SMALL_SAME)), here.pos(), "对照：不跳时指着脚下这一座");

    let s = process(&mut g, SMALL);
    let other = expected(x, z, &[here]);
    assert_ne!(target(&s), here.pos(), "不是脚下这一座");
    assert_eq!(target(&s), other.pos());
    assert_eq!(g.host.game.lv.claimed_structures, BTreeSet::from([here.claim(), other.claim()]), "脚下的也记上");
}

/// 测试数据包 `structures-pack` 里 `#ws:houses` 的两种结构，次序同标签。各在一个结构集里，盐不同，
/// spacing 24、separation 12，哪种群系都有：24×24 区块的每一格里两种各有一座（`说明.md`「结构集」）。
const HOUSES: [&str; 2] = ["ws:thin", "ws:box"];
const HOUSE_SPACING: i32 = 24;

/// 24×24 区块的这一格里，[`HOUSES`] 的两座起点在哪个区块。
#[track_caller]
fn houses_in(terrain: &Terrain, region: Chunk) -> [Chunk; 2] {
    // spacing − separation = 12：起点只在前 12×12 个区块里
    let chunks: Vec<Chunk> = (0..12).flat_map(|z| (0..12).map(move |x| (region.0 * HOUSE_SPACING + x, region.1 * HOUSE_SPACING + z))).collect();
    let starts = spread(&chunks, |&(x, z)| terrain.structure_starts(x, z)).concat();
    HOUSES.map(|name| {
        let of: Vec<Chunk> = starts.iter().filter(|s| &*s.structure == name).map(|s| (s.chunk.x, s.chunk.z)).collect();
        let [one] = of[..] else { panic!("前提：格子 {region:?} 里应正好一座 {name}：{of:?}") };
        one
    })
}

// vanilla-extra-maps / 同一座结构只给一次 / 没选中的也记上
//
// 26.3 `getStructureGeneratingAt` 边找边 `tryAddReference`：一圈里每个结构集都找到头一座、记上，最后才比哪座近
#[test]
fn the_farther_set_is_claimed_too() {
    let pack = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/world/tests/data/structures-pack"));
    assert!(pack.join("pack.mcmeta").is_file(), "前提：测试数据包在 {pack:?}");
    setup();
    let terrain = build_with(&installed(), &[pack]);
    let sets = terrain.structure_sets();
    assert!(HOUSES.iter().all(|n| sets.iter().any(|s| s == *n)), "前提：两个结构集都启用了：{sets:?}");

    let claims = |at: [Chunk; 2]| [0, 1].map(|i| (HOUSES[i].to_string(), at[i]));
    // 第 0 圈就是玩家所在的那一格，两种各有一座。先扫到的近、后扫到的近，两种都要试
    for near in [0, 1] {
        // 站在 `near` 那一座报的位置的正上方：离它最近。房子都在地面上，y = 300 不在哪座里，不会先记上脚下的
        let here = houses_in(&terrain, (0, 0));
        let (a, b) = (here[near], here[1 - near]);
        let (x, z) = (a.0 * 16, a.1 * 16);
        let far = |c: Chunk| (c.0 * 16 - x).pow(2) + (c.1 * 16 - z).pow(2);
        assert!(far(a) < far(b), "前提：{} 近", HOUSES[near]);

        let mut g = game();
        g.host.terrain = Some(terrain.clone());
        g.host.game.player.pos = DVec3::new(x as f64 + 0.5, 300.0, z as f64 + 0.5);
        let first = process_for(&mut g, "#ws:houses", SMALL_SAME);
        assert_eq!(target(&first), (a.0 * 16, a.1 * 16), "对照：不跳时指着近的");
        assert!(g.host.game.lv.claimed_structures.is_empty(), "对照：不跳时不记");

        let one = process_for(&mut g, "#ws:houses", SMALL);
        assert_eq!(target(&one), (a.0 * 16, a.1 * 16), "指着近的那座");
        assert_eq!(g.host.game.lv.claimed_structures, BTreeSet::from(claims(here)), "两座都记上");

        // 所以第二张不会指着刚才没选中的那座，要到外面一圈去找：先 x 后 z，头一格就两种都有
        let next = houses_in(&terrain, (-1, -1));
        assert_ne!(far(next[0]), far(next[1]), "前提：分得出远近");
        let want = if far(next[0]) < far(next[1]) { next[0] } else { next[1] };
        let two = process_for(&mut g, "#ws:houses", SMALL);
        assert_eq!(target(&two), (want.0 * 16, want.1 * 16), "第二张指着外面一圈的");
        let all: BTreeSet<_> = claims(here).into_iter().chain(claims(next)).collect();
        assert_eq!(g.host.game.lv.claimed_structures, all, "又记上两座");
    }
}

// vanilla-extra-maps / 同一座结构只给一次 / 为假
#[test]
fn without_skipping_the_same_village() {
    let mut g = game();
    let first = expected(0, 0, &[]);
    for i in 0..2 {
        assert_eq!(target(&process(&mut g, SMALL_SAME)), first.pos(), "第 {i} 张");
    }
    assert!(g.host.game.lv.claimed_structures.is_empty(), "不记");
    assert_eq!(target(&process(&mut g, SMALL)), first.pos(), "没记过，跳过的那种也还给这一座");
    assert_eq!(g.host.game.lv.claimed_structures.len(), 1, "前提：这回记上了");
    assert_eq!(target(&process(&mut g, SMALL_SAME)), first.pos(), "记过也不看");
}

fn level_json(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join("level.json")).expect("应有 level.json")).expect("应是 JSON")
}

/// 存盘再打开，换成新的一局。打开之前先用 `edit` 改主世界的维度目录。
fn reopen(lv: &Level, edit: impl FnOnce(&Path)) -> CommandGame {
    let (mut back, _) = save_edit_open(LevelData::capture(lv, None), &HashMap::new(), |dir| {
        edit(&server::world::save::dimension_dir(dir, lv.dimension));
    });
    let mut g = game();
    back.set_hooks(g.host.game.hooks.clone());
    g.host.game.lv = back;
    g
}

// vanilla-extra-maps / 同一座结构只给一次 / 存盘再开
#[test]
fn claimed_villages_survive_saving() {
    let mut g = game();
    let first = expected(0, 0, &[]);
    assert_eq!(target(&process(&mut g, SMALL)), first.pos(), "前提：头一张");

    let mut again = reopen(&g.host.game.lv, |_| ());
    assert_eq!(target(&process(&mut again, SMALL)), expected(0, 0, &[first]).pos(), "第二张指着另一座");

    // 旧存档：没有这一项。它是哪一项：同一个世界记没记过，存出来不一样的那一项
    let claimed = std::mem::take(&mut g.host.game.lv.claimed_structures);
    let mut without = serde_json::Value::Null;
    let _ = reopen(&g.host.game.lv, |dir| without = level_json(dir));
    g.host.game.lv.claimed_structures = claimed;
    let mut old = reopen(&g.host.game.lv, |dir| {
        let mut v = level_json(dir);
        let level = v["level"].as_object_mut().expect("level 是一个对象");
        let keys: Vec<String> = level.iter().filter(|(k, v)| without["level"].get(k.as_str()) != Some(*v)).map(|(k, _)| k.clone()).collect();
        assert_eq!(keys.len(), 1, "前提：存出来只有一项不同：{keys:?}");
        level.remove(&keys[0]);
        std::fs::write(dir.join("level.json"), v.to_string()).expect("写得成");
        // 备份也删掉，免得读到它
        let _ = std::fs::remove_file(dir.join("level.json.bak"));
    });
    assert_eq!(old.host.game.lv.maps.len(), 1, "前提：读到的是改过的存档，图还在");
    assert_eq!(target(&process(&mut old, SMALL)), first.pos(), "旧存档当一座都没记过");
}

// ---------------- 水陆的轮廓 ----------------

/// 26.3 `Mth.sin`：65536 格的 float 表。
fn sin(v: f64) -> f32 {
    const SCALE: f64 = 10430.378350470453;
    let i = (v * SCALE) as i64 & 65535;
    (i as f64 / SCALE).sin() as f32
}

/// 照 26.3 `MapItem.renderBiomePreviewMap` 算整张图。`water(列, 行)`。没画的是 0。
///
/// 颜色的编号是 `MapColor.id << 2 | Brightness.id`：COLOR_ORANGE 15，COLOR_BROWN 26；LOW 0，NORMAL 1，HIGH 2，LOWEST 3。
fn outline(water: impl Fn(i32, i32) -> bool) -> Vec<u8> {
    const ORANGE: u8 = 15 << 2;
    const BROWN: u8 = 26 << 2;
    const LOW: u8 = 0;
    const NORMAL: u8 = 1;
    const HIGH: u8 = 2;
    const LOWEST: u8 = 3;
    let wet: Vec<bool> = (0..128 * 128).map(|i| water(i % 128, i / 128)).collect();
    let wet = |x: i32, z: i32| wet[(z * 128 + x) as usize];
    let mut out = vec![0; SIZE * SIZE];
    for mx in 1..127 {
        for mz in 1..127 {
            let around = (-1..2).flat_map(|dx| (-1..2).map(move |dz| (dx, dz))).filter(|d| *d != (0, 0));
            let n = around.filter(|(dx, dz)| wet(mx + dx, mz + dz)).count();
            let color = if wet(mx, mz) {
                match n {
                    8 if mz % 2 == 0 => {
                        ORANGE
                            | match (mx + (sin(mz as f64) * 7.0) as i32) / 8 % 5 {
                                0 | 4 => LOW,
                                1 | 3 => NORMAL,
                                2 => HIGH,
                                _ => LOWEST,
                            }
                    }
                    8 => 0,
                    6 | 7 => ORANGE | NORMAL,
                    2..=5 => ORANGE | LOW,
                    _ => ORANGE | LOWEST,
                }
            } else {
                match n {
                    0 => 0,
                    1..=3 => BROWN | LOWEST,
                    _ => BROWN | NORMAL,
                }
            };
            out[(mz * 128 + mx) as usize] = color;
        }
    }
    out
}

#[track_caller]
fn assert_pixels(got: &[u8], want: &[u8]) {
    let wrong: Vec<_> = (0..SIZE * SIZE).filter(|&i| got[i] != want[i]).map(|i| (i % SIZE, i / SIZE, got[i], want[i])).collect();
    assert!(wrong.is_empty(), "{} 个像素不对，头几个 (列, 行, 画的, 应是)：{:?}", wrong.len(), &wrong[..wrong.len().min(8)]);
}

/// 固定的水陆图：左一半是水（下半截是两种沼泽），里面有个 5×5 的小岛；右一半是陆地，第 40 行有一条一格宽的河。
fn biome_at(col: i32, row: i32) -> &'static str {
    match (col, row) {
        (20..25, 30..35) => "minecraft:beach",
        (..32, 64..) => "minecraft:swamp",
        (32..64, 64..) => "minecraft:mangrove_swamp",
        (..64, _) => "minecraft:ocean",
        (_, 40) => "minecraft:river",
        _ => "minecraft:plains",
    }
}

/// 比例 3 的图里第几个像素取的方块坐标，减去图的西北角：一个像素 8 格，取的是 8 的倍数那一格。
///
/// 群系按四分之一格（4 格一个）存，边界还有随机的抖动：8 的倍数那一点只会取到它两边的两个四分之一格，
/// 也就是 −4..4 这 8 格（26.3 `BiomeManager.getBiome`），y = 63 只会取到 60..68。把这一整块都换掉，取到的就是定好的。
/// 比例再小，相邻两个像素会取到同一个四分之一格，图就定不住了。
const PIXEL: i32 = 8;

/// 群系照 [`biome_at`] 换过的世界里（换法和 `/fillbiome` 一样）得到的那张新图。单独建一个世界，不改 [`WITH`]。
static FIXED: LazyLock<Map> = LazyLock::new(|| {
    let mut g = game();
    let terrain = build(&installed());
    let (x, z) = expected(0, 0, &[]).pos();
    // 128 << 3 = 1024 格一张
    let corner = [x, z].map(|v| (v + 64).div_euclid(1024) * 1024 - 64);

    let fill = |lo: [i32; 2], hi: [i32; 2], to: &str| terrain.generator().fill_biomes([lo[0], 60, lo[1]], [hi[0], 67, hi[1]], to, &|_| true);
    // 先全部换成平原，八个线程分着算；一条宽一个区块，两条不碰同一个区块
    let strips: Vec<i32> = (-1..64).map(|i| corner[0] + i * 16).collect();
    spread(&strips, |&x| fill([x, corner[1] - 16], [x + 15, corner[1] + 1023], "minecraft:plains"));
    // 再照图一行一行地换，一行里连着的一段一起
    for row in 0..128 {
        let mut col = 0;
        while col < 128 {
            let to = biome_at(col, row);
            let end = (col..128).find(|c| biome_at(*c, row) != to).unwrap_or(128);
            if to != "minecraft:plains" {
                let z = corner[1] + row * PIXEL;
                fill([corner[0] + col * PIXEL - 4, z - 4], [corner[0] + end * PIXEL - 5, z + 3], to);
            }
            col = end;
        }
    }
    for (col, row) in [(0, 0), (22, 32), (63, 63), (64, 63), (31, 64), (32, 127), (100, 39), (100, 40), (100, 41), (127, 127)] {
        let got = terrain.biome(corner[0] + col * PIXEL, 63, corner[1] + row * PIXEL);
        assert_eq!(got, Some(BiomeKey::of(biome_at(col, row))), "前提：({col}, {row}) 换好了");
    }

    g.host.terrain = Some(terrain);
    let s = process(&mut g, ",zoom:3");
    let m = drawn(&g, &s).clone();
    assert_eq!((m.center, m.scale), (corner.map(|v| v + 512), 3), "前提：图的位置");
    m
});

// vanilla-extra-maps / 水陆的轮廓 / 和原版的算法一样
#[test]
fn outline_of_a_fixed_map() {
    let want = outline(|col, row| !matches!(biome_at(col, row), "minecraft:beach" | "minecraft:plains"));
    // 先拿手算的几个核对上面照抄的算法
    let at = |x: usize, z: usize| want[z * SIZE + x];
    let by_hand = [
        // 水里：偶数行是横线，(10 + (int)(sin 2 × 7 = 6.37)) / 8 % 5 = 2，HIGH；(40 + (int)(−5.30)) / 8 % 5 = 4，LOW；奇数行空着
        ((10, 2), 62),
        ((40, 4), 60),
        ((40, 3), 0),
        // 岸边的水：竖直的岸周围 5 格水，LOW；小岛角外面 7 格水，NORMAL
        ((63, 20), 60),
        ((19, 29), 61),
        // 岸边的陆地是棕色：周围 3 格水 LOWEST，小岛的角 5 格水 NORMAL；里面空着
        ((64, 20), 107),
        ((20, 30), 105),
        ((22, 32), 0),
        ((100, 20), 0),
        // 一格宽的河：周围 2 格水，LOW；两岸 3 格水
        ((100, 40), 60),
        ((100, 39), 107),
        ((100, 41), 107),
        // 最外一圈不画
        ((0, 20), 0),
        ((127, 40), 0),
    ];
    for ((x, z), color) in by_hand {
        assert_eq!(at(x, z), color, "照抄的算法在 ({x}, {z})");
    }
    assert_pixels(&FIXED.pixels, &want);
}

/// 比例 2 的图里从西北角 `corner` 起，每 `step` 个像素取一点，是不是水：先行后列。
///
/// 哪些算水照官方 jar 的 `tags/worldgen/biome/water_on_map_outlines.json`。
fn wet(corner: [i32; 2], step: usize) -> Vec<bool> {
    let data = WITH.biome_data().expect("原版世界有群系");
    let rows: Vec<i32> = (0..128).step_by(step).collect();
    let of = |&row: &i32| {
        let one = |col: i32| {
            let b = WITH.biome(corner[0] + col * 4, 63, corner[1] + row * 4).expect("原版世界有群系");
            ["#is_ocean", "#is_river", "swamp", "mangrove_swamp"].iter().any(|n| data.is(b, n))
        };
        (0..128).step_by(step).map(one).collect::<Vec<_>>()
    };
    spread(&rows, of).concat()
}

// vanilla-extra-maps / 水陆的轮廓 / 和原版的算法一样：真的生成的世界，默认的比例
#[test]
fn outline_of_a_generated_world() {
    let corner = |(x, z): (i32, i32)| [x, z].map(|v| (v + 64).div_euclid(512) * 512 - 64);
    // 稀稀地看一眼，挑一座图里有水有陆的
    let origins = [(0, 0), (6000, 0), (0, 6000), (-6000, 0), (0, -6000), (6000, 6000), (-6000, 6000), (6000, -6000), (-6000, -6000)];
    let both = |&(x, z): &(i32, i32)| {
        let some = wet(corner(expected(x, z, &[]).pos()), 8);
        let n = some.iter().filter(|w| **w).count();
        n * 20 >= some.len() && n * 20 <= some.len() * 19
    };
    let (x, z) = origins.into_iter().find(both).expect("前提：九个地方里有一座村庄，周围有水有陆");

    let mut g = game();
    g.host.game.player.pos = DVec3::new(x as f64 + 0.5, 64.0, z as f64 + 0.5);
    let s = process(&mut g, "");
    let m = drawn(&g, &s);
    let corner = corner(expected(x, z, &[]).pos());
    assert_eq!((m.center, m.scale), (corner.map(|v| v + 256), 2));
    let all = wet(corner, 1);
    let want = outline(|col, row| all[(row * 128 + col) as usize]);
    let of = |id: u8| want.iter().filter(|p| **p >> 2 == id).count();
    assert!(of(15) > 0 && of(26) > 0, "前提：有橙色有棕色：{}、{}", of(15), of(26));
    assert_pixels(&m.pixels, &want);
}

// vanilla-extra-maps / 水陆的轮廓 / 走过去以后
#[test]
fn walking_there_draws_the_terrain() {
    const STONE: u8 = 11;
    let (mut g, mut w) = world_with_player(GameMode::Survival);
    let tag = g.lv.add_map(FIXED.clone());
    g.inv.items[0] = Some(Stack { tag, ..stack(ITEM, 1) });
    // 图的正中，像素 (64, 64)；比例 3 时画人周围 128 / 8 = 16 个像素（`MapItem.update`）
    let [x, z] = FIXED.center.map(|v| v as f64 + 0.5);
    g.player.pos = DVec3::new(x, 64.0, z);
    (0..20).for_each(|_| tick(&mut g, &mut w));
    let now = &g.lv.map(tag).expect("图还在").pixels;
    let (mut near, mut far) = (0, 0);
    for i in 0..SIZE * SIZE {
        let (x, z) = ((i % SIZE) as i32, (i / SIZE) as i32);
        let (was, now) = (FIXED.pixels[i], now[i]);
        match (x - 64).pow(2) + (z - 64).pow(2) {
            // 14 个像素以内每个都画
            ..=196 => {
                assert_eq!(now >> 2, STONE, "({x}, {z}) 在人周围，应是石头的颜色，原来是 {was}");
                near += (was != 0) as u32;
            }
            256.. => {
                assert_eq!(now, was, "({x}, {z}) 在远处，应还是轮廓");
                far += (was != 0) as u32;
            }
            // 边上一圈隔一个画一个
            _ => {}
        }
    }
    assert!(near > 50 && far > 1000,"前提：两边原来都有轮廓：{near}、{far}");
}
