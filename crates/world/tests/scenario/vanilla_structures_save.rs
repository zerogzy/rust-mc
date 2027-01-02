//! 场景测试：拼图式结构和存档的配合（openspec 变更 terrain-structures，specs/vanilla-structures/spec.md 的
//! 「去过的地方不变」「结构里的生物」，一个场景一个测试；design.md D1、D7）。
//!
//! - 走 `world::stream::Streamer`，用法同客户端（`crates/client/src/session.rs`）：`generated.set_current(feature_set())`、
//!   `load_edits`、设 `generated`，每圈 `update`。
//! - 「存盘再开」= 取出旧 `Streamer` 的改动和生成记录（记录过一遍 `encode`/`decode`），新建生成器和 `Streamer` 再放进去。
//!   存档文件怎么写是 client 的事，不在这里。
//! - 生物只测 `world` 这一半（排进 `Streamer::spawned`）；真正生成、引擎没有的种类计数是客户端做的。
//! - 数据包是 `tests/data/structures-pack`（见里面的 `说明.md`），种子 12345。要本机的官方 26.3 jar，没有就失败。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use structure::{BoundingBox, StructureStart};
use world::generated::Generated;
use world::generator::{GeneratorContext, Mob, Registry};
use world::height::uncell;
use world::stream::{ColumnEdits, Streamer};
use world::terrain_gen::Terrain;
use world::vanilla::{STRUCTURE_SET, block_for};
use world::{BlockId, Column, SAND, STONE};

pub(super) type At = (i32, i32);
pub(super) type Edits = HashMap<At, Arc<ColumnEdits>>;

const SEED: i64 = 12345;
/// 视距（列）。`Streamer` 生成到 视距 + 2。
const VIEW: i32 = 1;
pub(super) const RADIUS: i32 = VIEW + 2;
/// 等一片列生成最多等这么久。
const LIMIT: Duration = Duration::from_secs(300);

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));
static POOLS: LazyLock<Arc<jobs::Pools>> =
    LazyLock::new(|| Arc::new(jobs::build_pools(&jobs::Topology { performance: vec![0; 10], efficiency: vec![0; 6], detected: false })));
/// 装了测试数据包的新世界。
static PACKED: LazyLock<Arc<Terrain>> = LazyLock::new(|| build(true, &Generated::default()));
/// 没装包的新世界。
static PLAIN: LazyLock<Arc<Terrain>> = LazyLock::new(|| build(false, &Generated::default()));
static PLANKS: LazyLock<BlockId> = LazyLock::new(|| known("minecraft:oak_planks"));
static COBBLE: LazyLock<BlockId> = LazyLock::new(|| known("minecraft:cobblestone"));

fn known(name: &str) -> BlockId {
    let id = block_for(name);
    assert_ne!(id, STONE, "前提：引擎里有 {name}");
    id
}

fn build(pack: bool, generated: &Generated) -> Arc<Terrain> {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let stem = p.overworld.clone();
    let settings = stem.settings.clone();
    let packs = if pack { vec![world::PackAt::Path(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/structures-pack"))] } else { Vec::new() };
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs,
    };
    let t = r.create(p.id, stem, &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    let has = t.feature_set().iter().any(|n| n.starts_with(STRUCTURE_SET));
    assert_eq!(has, pack, "前提：名单里有没有 `{STRUCTURE_SET}…` 跟着装没装包走，实际 {:?}", t.feature_set());
    Arc::new(t)
}

/// 区块 0..64 那一片里的 `ws:thin` 起点，只留包围盒不和别的起点相交的（数生物、比方块时不混进别的结构）。
static THIN: LazyLock<Vec<Arc<StructureStart>>> = LazyLock::new(|| {
    let all: Vec<Arc<StructureStart>> = (0..64).flat_map(|cz| (0..64).map(move |cx| (cx, cz))).flat_map(|(cx, cz)| PACKED.structure_starts(cx, cz)).collect();
    assert!(all.len() >= 72, "前提：这一片照 说明.md 至少有 72 个起点，实际 {}", all.len());
    let alone = |s: &Arc<StructureStart>| all.iter().all(|o| Arc::ptr_eq(o, s) || !o.bounding_box.intersects(&s.bounding_box));
    let thin: Vec<_> = all.iter().filter(|s| &*s.structure == "ws:thin" && alone(s)).cloned().collect();
    assert!(thin.len() >= 2, "前提：至少要两个不和别的结构挨着的 ws:thin 起点，实际 {}", thin.len());
    for s in &thin {
        assert_eq!(s.pieces.len(), 2, "前提：ws:thin 是 hut + annex 两片（起点 {:?}）", s.chunk);
    }
    thin
});

/// 两个起点：小屋中心所在的列相隔够远，绕着一个生成的列碰不到另一个。
fn two_starts() -> (Arc<StructureStart>, Arc<StructureStart>) {
    let a = THIN[0].clone();
    let far = |s: &&Arc<StructureStart>| {
        let (p, q) = (hut_col(&a), hut_col(s));
        (p.0 - q.0).abs().max((p.1 - q.1).abs()) > 2 * RADIUS + 4
    };
    let b = THIN.iter().find(far).expect("前提：有第二个离得够远的 ws:thin 起点").clone();
    (a, b)
}

/// 起始片（小屋）的包围盒。
fn hut(s: &StructureStart) -> BoundingBox {
    s.pieces[0].bounding_box
}

/// 小屋中心所在的列：地板中心是木板，7×7 的小屋至少有一面墙落在这一列里。
fn hut_col(s: &StructureStart) -> At {
    let c = hut(s).center();
    (c.x >> 4, c.z >> 4)
}

/// 相机在 `center` 时 `Streamer` 会生成的列。
pub(super) fn around(center: At) -> Vec<At> {
    let r = RADIUS;
    (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (dx, dz))).filter(|(dx, dz)| dx * dx + dz * dz <= r * r).map(|(dx, dz)| (center.0 + dx, center.1 + dz)).collect()
}

/// 这一列和包围盒在水平方向上有没有重叠。
fn covers(b: &BoundingBox, (cx, cz): At) -> bool {
    (b.min.x >> 4..=b.max.x >> 4).contains(&cx) && (b.min.z >> 4..=b.max.z >> 4).contains(&cz)
}

/// 同客户端 `session::open`：读进改动和生成记录；`track` = 新生成的列记进现在这份名单。
pub(super) fn open(t: Arc<Terrain>, edits: Edits, mut generated: Generated, track: bool) -> Streamer {
    if track {
        generated.set_current(t.feature_set());
    }
    let mut s = Streamer::new(t, VIEW, POOLS.clone());
    s.load_edits(edits);
    s.store.generated = generated;
    s
}

/// 相机放在 `center`，一圈一圈 `update` 到周围的列都有方块数据为止；每圈把 `spawned` 取走加进 `mobs`。
/// 结构的差别是在收到一列的同一圈里并进去的，所以列都有数据时方块就是最后的样子（网格、光照不等）。
pub(super) fn drive(s: &mut Streamer, center: At, mobs: &mut Vec<Mob>) {
    let (start, want) = (Instant::now(), around(center));
    loop {
        s.update(center, (0.0, 0.0));
        mobs.append(&mut s.store.spawned);
        s.mesh.events.clear();
        s.mesh.urgent.clear();
        s.store.top_changes.clear();
        let missing = want.iter().filter(|c| s.column(c.0, c.1).is_none()).count();
        if missing == 0 {
            return;
        }
        assert!(start.elapsed() < LIMIT, "等了 {LIMIT:?}，{center:?} 周围 {} 列里还有 {missing} 列没生成", want.len());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `center` 周围每一列现在的方块。
pub(super) fn snapshot(s: &Streamer, center: At) -> HashMap<At, Arc<Column>> {
    around(center).into_iter().map(|c| (c, s.column(c.0, c.1).unwrap_or_else(|| panic!("列 {c:?} 没加载")))).collect()
}

/// 两列第一处不一样的地方；逐方块相同是 None。
pub(super) fn differ(a: &Column, b: &Column) -> Option<String> {
    assert_eq!(a.height, b.height, "两列的世界高度不一样");
    for y in a.height.ys() {
        for z in 0..16 {
            for x in 0..16 {
                let (p, q) = (a.get(x, y, z), b.get(x, y, z));
                if p != q {
                    return Some(format!("({x}, {y}, {z}) 一边是 {}，一边是 {}", world::name_of(p), world::name_of(q)));
                }
            }
        }
    }
    None
}

/// `old` 里的每一列现在逐方块和原来相同。
pub(super) fn assert_unchanged(old: &HashMap<At, Arc<Column>>, s: &Streamer, what: &str) {
    for (c, was) in old {
        let now = s.column(c.0, c.1).unwrap_or_else(|| panic!("{what}：列 {c:?} 没加载"));
        if let Some(d) = differ(was, &now) {
            panic!("{what}：列 {c:?} 变了，{d}（前一个是原来的）");
        }
    }
}

fn count(col: &Column, id: BlockId) -> usize {
    col.height.ys().map(|y| (0..256).filter(|k| col.get(k & 15, y, k >> 4) == id).count()).sum()
}

/// 这一列比没结构的列多出木板和圆石（小屋的地板和墙）。
fn has_hut(col: &Column, c: At) -> bool {
    let plain = PLAIN.column(c.0, c.1, 0).expect("原版地形不用等数据");
    count(col, *PLANKS) > count(&plain, *PLANKS) && count(col, *COBBLE) > count(&plain, *COBBLE)
}

/// 「存盘」：取出改动和生成记录；记录照存档那样写出来再读回，核对读回来的和原来的一样。
pub(super) fn save(s: &Streamer, visited: &[At]) -> (Edits, Generated) {
    let back = Generated::decode(&s.store.generated.encode()).expect("生成记录写出来读不回去");
    assert_eq!(back.sets(), s.store.generated.sets(), "读回来的名单变了");
    for &c in visited {
        assert!(s.store.generated.index_of(c).is_some(), "去过的列 {c:?} 没记进生成记录");
        assert_eq!(back.set_of(c), s.store.generated.set_of(c), "列 {c:?} 读回来的名单变了");
    }
    (s.edits().clone(), back)
}

fn has_structure_set(g: &Generated, c: At) -> bool {
    g.set_of(c).is_some_and(|set| set.iter().any(|n| n.starts_with(STRUCTURE_SET)))
}

/// 位置落在包围盒里的生物的种类，排好序。
fn mobs_in(mobs: &[Mob], b: &BoundingBox) -> Vec<String> {
    let inside = |m: &&Mob| {
        let p = m.pos.map(|v| v.floor() as i32);
        (b.min.x..=b.max.x).contains(&p[0]) && (b.min.y..=b.max.y).contains(&p[1]) && (b.min.z..=b.max.z).contains(&p[2])
    };
    let mut ids: Vec<String> = mobs.iter().filter(inside).map(|m| m.id.clone()).collect();
    ids.sort();
    ids
}

// 能力 vanilla-structures / 需求 去过的地方不变 / 场景 老世界装包
#[test]
fn old_world_then_pack() {
    let (a, b) = two_starts();
    let (ca, cb) = (hut_col(&a), hut_col(&b));
    let visited = around(ca);
    // 前提：去过的列里有被这个起点的包围盒盖到的，装了包的话那里本来会不一样
    assert!(visited.iter().any(|&c| covers(&a.bounding_box, c)), "前提：去过的列碰不到起点 {:?} 的包围盒", a.chunk);
    assert!(PACKED.structures(ca.0, ca.1).is_some_and(|d| !d.blocks.is_empty()), "前提：装了包时列 {ca:?} 有结构的差别");
    assert!(PACKED.structures(cb.0, cb.1).is_some_and(|d| !d.blocks.is_empty()), "前提：装了包时列 {cb:?} 有结构的差别");

    // 没有包的时候去过 a 周围
    let mut none = Vec::new();
    let mut s = open(PLAIN.clone(), Edits::new(), Generated::default(), true);
    drive(&mut s, ca, &mut none);
    let before = snapshot(&s, ca);
    assert!(!has_hut(&before[&ca], ca), "前提：没装包时列 {ca:?} 没有小屋");
    let (edits, generated) = save(&s, &visited);
    assert!(edits.is_empty(), "没有包的世界不该有结构的改动：{:?}", edits.keys().collect::<Vec<_>>());
    assert!(!has_structure_set(&generated, ca), "前提：去过的列记的名单里没有结构集");
    for c in around(cb) {
        assert!(generated.index_of(c).is_none(), "前提：列 {c:?} 没去过");
    }
    drop(s);

    // 放进数据包再打开
    let mut s = open(build(true, &generated), edits, generated, true);
    drive(&mut s, ca, &mut none);
    assert_unchanged(&before, &s, "装包以后去过的列");
    assert!(visited.iter().all(|c| !s.edits().contains_key(c)), "去过的列多了改动");
    assert!(none.is_empty(), "去过的列又放了生物：{none:?}");

    // 没去过的地方有结构
    let mut mobs = Vec::new();
    drive(&mut s, cb, &mut mobs);
    let col = s.column(cb.0, cb.1).unwrap();
    let plain = PLAIN.column(cb.0, cb.1, 0).unwrap();
    assert!(differ(&col, &plain).is_some(), "没去过的列 {cb:?} 和没装包时一样，没有结构");
    assert!(has_hut(&col, cb), "没去过的列 {cb:?} 里没有小屋的木板和圆石");
    assert!(has_structure_set(&s.store.generated, cb), "新生成的列 {cb:?} 记的名单里没有结构集");
}

// 能力 vanilla-structures / 需求 去过的地方不变 / 场景 卸包
#[test]
fn pack_removed() {
    let (a, b) = two_starts();
    let (ca, cb) = (hut_col(&a), hut_col(&b));
    let visited = around(ca);
    assert!(PACKED.structures(cb.0, cb.1).is_some_and(|d| !d.blocks.is_empty()), "前提：装着包时列 {cb:?} 有结构的差别");

    // 装着包生成 a 周围
    let mut mobs = Vec::new();
    let mut s = open(PACKED.clone(), Edits::new(), Generated::default(), true);
    drive(&mut s, ca, &mut mobs);
    let before = snapshot(&s, ca);
    assert!(has_hut(&before[&ca], ca), "前提：装着包时列 {ca:?} 有小屋");
    let (edits, generated) = save(&s, &visited);
    assert!(edits.get(&ca).is_some_and(|e| !e.is_empty()), "结构的差别没有并进列 {ca:?} 的改动");
    assert!(has_structure_set(&generated, ca), "前提：去过的列记的名单里有结构集");
    for c in around(cb) {
        assert!(generated.index_of(c).is_none() && !edits.contains_key(&c), "前提：列 {c:?} 没去过、没有改动");
    }
    drop(s);

    // 拿掉包再打开
    let mut none = Vec::new();
    let mut s = open(build(false, &generated), edits.clone(), generated, true);
    drive(&mut s, ca, &mut none);
    assert_unchanged(&before, &s, "卸包以后去过的列");
    for c in &visited {
        assert_eq!(s.edits().get(c), edits.get(c), "去过的列 {c:?} 的改动变了");
    }

    // 没去过的地方没有结构
    drive(&mut s, cb, &mut none);
    for c in around(cb) {
        let (col, plain) = (s.column(c.0, c.1).unwrap(), PLAIN.column(c.0, c.1, 0).unwrap());
        if let Some(d) = differ(&col, &plain) {
            panic!("卸包以后新生成的列 {c:?} 和没有包的世界不一样：{d}");
        }
        assert!(!s.edits().contains_key(&c), "卸包以后新生成的列 {c:?} 多了改动");
        assert!(s.store.generated.index_of(c).is_some() && !has_structure_set(&s.store.generated, c), "列 {c:?} 该记进没有结构集的名单");
    }
    assert!(none.is_empty(), "没有包的世界放了生物：{none:?}");
}

// 能力 vanilla-structures / 需求 去过的地方不变 / 场景 玩家的改动优先
#[test]
fn earlier_edit_wins() {
    let (a, _) = two_starts();
    let ca = hut_col(&a);
    let diff = PACKED.structures(ca.0, ca.1).unwrap_or_else(|| panic!("前提：列 {ca:?} 有结构的差别"));
    // 结构要占的一格：小屋的一块木板。先在那里写沙子（列还没生成，比如命令在没加载的列里放的）
    let &(cell, _) = diff.blocks.iter().find(|(_, id)| *id == *PLANKS).unwrap_or_else(|| panic!("前提：列 {ca:?} 的差别里有木板"));
    assert_ne!(*PLANKS, SAND);
    let mut want: ColumnEdits = diff.blocks.iter().copied().collect();
    assert_eq!(want.len(), diff.blocks.len(), "前提：差别里一格只出现一次");
    assert!(want.len() > 1, "前提：差别里除了先写的那一格还有别的");
    want.insert(cell, SAND);

    let early: Edits = HashMap::from([(ca, Arc::new(ColumnEdits::from([(cell, SAND)])))]);
    let mut s = open(PACKED.clone(), early, Generated::default(), true);
    assert!(s.store.generated.index_of(ca).is_none() && s.column(ca.0, ca.1).is_none(), "前提：这一列还没生成");
    drive(&mut s, ca, &mut Vec::new());

    let got = s.edits().get(&ca).unwrap_or_else(|| panic!("列 {ca:?} 没有改动"));
    assert_eq!(got.get(&cell), Some(&SAND), "先写的那一格被结构盖掉了");
    for (k, id) in &want {
        assert_eq!(got.get(k), Some(id), "改动里 {:?} 这一格不对（该是 {}）", uncell(*k), world::name_of(*id));
    }
    assert_eq!(got.len(), want.len(), "改动里多了结构差别以外的格子");
    let col = s.column(ca.0, ca.1).unwrap();
    for (k, id) in &want {
        let (x, y, z) = uncell(*k);
        assert_eq!(col.get(x, y, z), *id, "列里 ({x}, {y}, {z}) 这一格该是 {}", world::name_of(*id));
    }
}

// 能力 vanilla-structures / 需求 结构里的生物 / 场景 放一次
// 这里测 world 这一半：第一次生成时排进 `spawned` 各一次，再开以后不排。按种类生成、给村民计数是客户端的事。
#[test]
fn mobs_queued_once() {
    let (a, _) = two_starts();
    let ca = hut_col(&a);
    let visited = around(ca);
    let both = vec!["minecraft:cat".to_string(), "minecraft:villager".to_string()];

    let mut mobs = Vec::new();
    let mut s = open(PACKED.clone(), Edits::new(), Generated::default(), true);
    assert!(s.store.generated.tracking(), "前提：在记生成记录");
    drive(&mut s, ca, &mut mobs);
    assert!(has_hut(&s.column(ca.0, ca.1).unwrap(), ca), "前提：列 {ca:?} 有小屋");
    // 小屋里正好一只猫、一个村民，位置在起始片的包围盒里
    assert_eq!(mobs_in(&mobs, &hut(&a)), both, "小屋（{:?}）里排队的生物不对，全部排队的：{mobs:?}", hut(&a));
    // 再转几圈也不会多
    for _ in 0..20 {
        drive(&mut s, ca, &mut mobs);
    }
    assert_eq!(mobs_in(&mobs, &hut(&a)), both, "同一个世界里多转几圈，生物又排了一次");
    let before = snapshot(&s, ca);
    let (edits, generated) = save(&s, &visited);
    drop(s);

    // 存盘再开：那些列再加载出来，什么也不排
    let mut again = Vec::new();
    let mut s = open(build(true, &generated), edits, generated, true);
    drive(&mut s, ca, &mut again);
    assert!(again.is_empty(), "再开以后又排了生物：{again:?}");
    assert_unchanged(&before, &s, "再开以后");
}

// 能力 vanilla-structures / 需求 结构里的生物 / 场景 放一次（反面：不记生成记录的世界不排生物，方块照样有）
#[test]
fn no_mobs_without_generated_record() {
    let (a, _) = two_starts();
    let ca = hut_col(&a);
    // 前提：记着生成记录时这里是会排生物的（`mobs_queued_once` 断言了），这里只是没 `set_current`
    assert!(PACKED.structures(ca.0, ca.1).is_some_and(|d| !d.mobs.is_empty()), "前提：列 {ca:?} 的结构带着生物");
    let mut mobs = Vec::new();
    let mut s = open(PACKED.clone(), Edits::new(), Generated::default(), false);
    assert!(!s.store.generated.tracking(), "前提：没在记生成记录");
    drive(&mut s, ca, &mut mobs);
    assert!(mobs.is_empty(), "不记生成记录的世界排了生物：{mobs:?}");
    assert!(has_hut(&s.column(ca.0, ca.1).unwrap(), ca), "不记生成记录的世界里列 {ca:?} 没有小屋");
    assert!(s.edits().get(&ca).is_some_and(|e| !e.is_empty()), "结构的差别没有并进列 {ca:?} 的改动");
}
