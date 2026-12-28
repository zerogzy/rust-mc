//! 场景测试：区块数据、光照、网格三块各自能单独用（openspec 变更 streamer-split，specs/chunk-store/spec.md 的
//! 4 条需求、13 个场景，一个场景一个测试）。
//!
//! 需求「区块数据那一半单独能用」
//! - `store_alone_reads_edits_and_records`：只建数据那一半
//! - `edit_back_to_original_leaves_no_edit`：改回原样不留改动
//! - `far_columns_unload_but_edits_stay`：出了范围的列卸掉
//!
//! 需求「数据那一半把变化放进队列」
//! - `queue_has_one_load_per_column`：列到了
//! - `queue_has_one_blocks_per_real_change`：改了方块
//! - `queue_has_unload_for_each_loaded_column`：列卸了
//!
//! 需求「网格那一半只靠队列」
//! - `second_mesher_gets_same_meshes`：另一份网格和原来的一样
//! - `edit_remeshes_at_once`：改方块当场重建
//! - `unload_reaches_renderer`：卸载传到渲染端
//! - `mesher_edits_without_column_shell`：没有列外壳也能改
//!
//! 需求「光照只算一遍、不靠网格」
//! - `lights_work_without_mesher`：没有网格也有光照
//! - `single_player_lights_computed_once`：单人只算一遍
//! - `no_light_outside_window`：窗口外不算
//!
//! 全部用超平坦地形，不读本机的 jar。等待一律是循环调 update、每次睡 2 毫秒、带总超时。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::chunks::{Change, ChunkStore};
use world::height::cell;
use world::lights::Lights;
use world::mesh::BUCKETS;
use world::mesher::{Event, Mesher};
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::{AIR, BlockId, id_of};

// ---------------- 辅助 ----------------

/// 等一件事最多等多久。
const WAIT: Duration = Duration::from_secs(60);
/// 这么久没有新东西出来，才算在途的结果都收完了。
const QUIET: Duration = Duration::from_millis(300);
const STILL: (f64, f64) = (0.0, 0.0);
/// 「40 列以外」的新中心。
const FAR: (i32, i32) = (50, 0);

fn pools() -> Arc<jobs::Pools> {
    Arc::new(jobs::build_pools(&jobs::topology()))
}

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn nap() {
    std::thread::sleep(Duration::from_millis(2));
}

/// 以 `c` 为圆心、半径 `view` 列以内的列。
fn disc(c: (i32, i32), view: i32) -> Vec<(i32, i32)> {
    let mut v = Vec::new();
    for dz in -view..=view {
        for dx in -view..=view {
            if dx * dx + dz * dz <= view * view {
                v.push((c.0 + dx, c.1 + dz));
            }
        }
    }
    v
}

/// 半径 `view` 列以内的列是不是都有数据。
fn loaded(store: &ChunkStore, c: (i32, i32), view: i32) -> bool {
    disc(c, view).iter().all(|&(x, z)| store.column(x, z).is_some())
}

/// `c` 周围（比加载范围大一圈的方框里）现在有数据的列。
fn with_data(store: &ChunkStore, c: (i32, i32)) -> BTreeSet<(i32, i32)> {
    let r = store.view() + 8;
    let mut v = BTreeSet::new();
    for z in c.1 - r..=c.1 + r {
        for x in c.0 - r..=c.0 + r {
            if store.column(x, z).is_some() {
                v.insert((x, z));
            }
        }
    }
    v
}

/// 只有数据那一半：转到加载完，队列里出过的东西按先后放进 `seen`。
fn load(store: &mut ChunkStore, c: (i32, i32), seen: &mut Vec<Change>) {
    let start = Instant::now();
    loop {
        store.update(c, STILL);
        seen.append(&mut store.out);
        if loaded(store, c, store.view()) {
            return;
        }
        assert!(start.elapsed() < WAIT, "等数据那一半把 {c:?} 周围 {} 列以内加载完，超时", store.view());
        nap();
    }
}

/// 数据那一半出的事递给光照。返回递了几条。
fn feed(store: &mut ChunkStore, lights: &mut Lights) -> usize {
    let out = std::mem::take(&mut store.out);
    for change in &out {
        lights.apply(change, store);
    }
    out.len()
}

/// 只有数据和光照：转到加载完、窗口里的列都算好、之后一段时间没有新东西。
fn settle_lights(store: &mut ChunkStore, lights: &mut Lights, c: (i32, i32)) {
    let start = Instant::now();
    let mut last = Instant::now();
    loop {
        store.update(c, STILL);
        let mut n = feed(store, lights);
        lights.update(c, store);
        n += lights.out.drain(..).count();
        if n > 0 {
            last = Instant::now();
        }
        if loaded(store, c, store.view()) && lights.settled(store) && last.elapsed() > QUIET {
            return;
        }
        assert!(start.elapsed() < WAIT, "等数据加载完、光照窗口里的列都算好，超时");
        nap();
    }
}

/// 整个 `Streamer`：转到网格、光照都做完、之后一段时间没有新事件。返回这期间交给渲染端的事件（每帧先 events 后 urgent）。
fn settle(s: &mut Streamer, c: (i32, i32)) -> Vec<Event> {
    let start = Instant::now();
    let mut last = Instant::now();
    let mut seen = Vec::new();
    loop {
        s.update(c, STILL);
        let before = seen.len();
        seen.extend(s.mesh.events.drain(..));
        seen.extend(s.mesh.urgent.drain(..));
        if seen.len() > before {
            last = Instant::now();
        }
        if s.settled() && s.lights.settled(&s.store) && last.elapsed() > QUIET {
            return seen;
        }
        assert!(start.elapsed() < WAIT, "等 Streamer 的网格和光照做完，超时");
        nap();
    }
}

/// 渲染端手里的网格：区段 → (面, 各桶的数)。
type Meshes = BTreeMap<[i32; 3], (Vec<u64>, [u32; BUCKETS])>;

/// 把一个网格器两条队列里的事件收进渲染端的表。返回有没有收到东西。
fn collect(m: &mut Mesher, into: &mut Meshes) -> bool {
    let events: Vec<Event> = m.events.drain(..).chain(m.urgent.drain(..)).collect();
    let any = !events.is_empty();
    for e in events {
        match e {
            Event::Mesh(m) => {
                into.insert(m.pos, (m.faces, m.counts));
            }
            Event::Remove(p) => {
                into.remove(&p);
            }
            Event::Unload(c, ys) => {
                for y in ys {
                    into.remove(&[c[0], y, c[1]]);
                }
            }
            Event::Ready(_) | Event::Light(..) => {}
        }
    }
    any
}

/// `Streamer` 里转手的那一步，多递一份给第二个网格器。
fn relay(s: &mut Streamer, second: &mut Mesher) {
    for change in std::mem::take(&mut s.store.out) {
        s.lights.apply(&change, &s.store);
        second.apply(change.clone());
        s.mesh.apply(change);
    }
    for lit in s.lights.out.drain(..) {
        second.light(lit.clone());
        s.mesh.light(lit);
    }
}

/// 手工走 `Streamer::update` 的三步，两个网格器都转到做完、之后一段时间没有新事件。
fn settle_both(s: &mut Streamer, second: &mut Mesher, c: (i32, i32), a: &mut Meshes, b: &mut Meshes) {
    let start = Instant::now();
    let mut last = Instant::now();
    loop {
        s.store.update(c, STILL);
        relay(s, second);
        s.lights.update(c, &s.store);
        relay(s, second);
        s.mesh.update(c, STILL);
        second.update(c, STILL);
        let got = collect(&mut s.mesh, a) | collect(second, b);
        if got {
            last = Instant::now();
        }
        if s.mesh.settled() && second.settled() && s.lights.settled(&s.store) && last.elapsed() > QUIET {
            return;
        }
        assert!(start.elapsed() < WAIT, "等两个网格器都做完，超时");
        nap();
    }
}

/// 改动表里 (x, y, z) 这一格记的方块。
fn edit_at(store: &ChunkStore, x: i32, y: i32, z: i32) -> Option<BlockId> {
    store.edits().get(&(x >> 4, z >> 4)).and_then(|e| e.get(&cell(x, y, z)).copied())
}

// ---------------- 区块数据那一半单独能用 ----------------

// 场景：只建数据那一半
#[test]
fn store_alone_reads_edits_and_records() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    // 开世界时的做法（client 的 session.rs）：先交给它现在的地物名单，之后生成的列才记
    store.generated.set_current(Default::default());
    load(&mut store, (0, 0), &mut Vec::new());
    let glass = id("glass");
    let (x, z) = (3, 5);
    let y = store.roof(x, z) - 1;
    assert_ne!(store.block(x, y, z), Some(glass), "地面本来就是玻璃，这个测试测不出东西");
    assert!(store.set_block(x, y, z, glass), "地面这一格没改成");

    assert_eq!(store.block(x, y, z), Some(glass), "读这一格不是玻璃");
    assert_eq!(edit_at(&store, x, y, z), Some(glass), "改动表里 (0,0) 这一列没有这一格");
    assert!(store.dirty_regions.contains(&(0, 0)), "这一格所在的区域不在要存的区域里：{:?}", store.dirty_regions);
    assert!(store.generated.index_of((0, 0)).is_some(), "(0,0) 没记在生成过的列里");
}

// 场景：改回原样不留改动
#[test]
fn edit_back_to_original_leaves_no_edit() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    load(&mut store, (0, 0), &mut Vec::new());
    let glass = id("glass");
    let (x, z) = (7, 7);
    let y = store.roof(x, z) - 1;
    let was = store.block(x, y, z).expect("(0,0) 加载完了却读不到方块");
    assert_ne!(was, glass, "地面本来就是玻璃，这个测试测不出东西");

    assert!(store.set_block(x, y, z, glass));
    assert_eq!(edit_at(&store, x, y, z), Some(glass), "改成玻璃以后改动表里应该有这一格");
    assert!(store.set_block(x, y, z, was));

    assert_eq!(store.block(x, y, z), Some(was));
    assert_eq!(edit_at(&store, x, y, z), None, "改回原来的方块以后改动表里还留着这一格");
}

// 场景：出了范围的列卸掉
#[test]
fn far_columns_unload_but_edits_stay() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    load(&mut store, (0, 0), &mut Vec::new());
    let glass = id("glass");
    let (x, z) = (3, 5);
    let y = store.roof(x, z) - 1;
    assert!(store.set_block(x, y, z, glass));
    assert_eq!(store.block(x, y, z), Some(glass));

    store.update(FAR, STILL);

    assert_eq!(store.block(x, y, z), None, "中心挪走以后原来中心的那一列还读得到方块");
    assert!(store.column(0, 0).is_none(), "中心挪走以后 (0,0) 还有数据");
    assert!(!store.column_loaded(x, z));
    assert_eq!(edit_at(&store, x, y, z), Some(glass), "列卸掉以后改动表里它的改动没了");
}

// ---------------- 数据那一半把变化放进队列 ----------------

// 场景：列到了
#[test]
fn queue_has_one_load_per_column() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    let mut seen = Vec::new();
    load(&mut store, (0, 0), &mut seen);

    let mut loads: HashMap<(i32, i32), Vec<Arc<world::Column>>> = HashMap::new();
    for change in &seen {
        match change {
            Change::Load(k, col) => loads.entry(*k).or_default().push(col.clone()),
            Change::Blocks { .. } => panic!("没改方块，队列里却有 Blocks"),
            Change::Unload(k) => panic!("中心没动，队列里却有 Unload({k:?})"),
        }
    }
    let have = with_data(&store, (0, 0));
    assert!(have.len() >= disc((0, 0), 4).len(), "有数据的列只有 {} 个", have.len());
    for &k in &have {
        let got = loads.get(&k).map_or(&[][..], |v| &v[..]);
        assert_eq!(got.len(), 1, "有数据的列 {k:?} 在队列里有 {} 条 Load", got.len());
        let col = store.column(k.0, k.1).unwrap();
        assert!(Arc::ptr_eq(&got[0], &col), "{k:?} 的 Load 带的数据和 column() 返回的不是同一个 Arc");
    }
    // 反过来：没有数据的列不该有 Load
    for k in loads.keys() {
        assert!(have.contains(k), "{k:?} 有 Load，column() 却没有数据");
    }
}

// 场景：改了方块
#[test]
fn queue_has_one_blocks_per_real_change() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    load(&mut store, (0, 0), &mut Vec::new());
    store.out.clear();
    let glass = id("glass");
    let (x, z) = (3, 5);
    let y = store.roof(x, z); // 地面上面一格
    assert_eq!(store.block(x, y, z), Some(AIR), "地面上面一格不是空气");

    assert!(store.set_block(x, y, z, glass), "空气改成玻璃应该算真的改了");
    assert!(!store.set_block(x, y, z, glass), "玻璃再改成玻璃不算改了");

    assert_eq!(store.out.len(), 1, "队列里应该只有一条，实际 {} 条", store.out.len());
    let Change::Blocks { rev, cols, blocks, relight } = &store.out[0] else { panic!("队列里那一条不是 Blocks") };
    assert_eq!(*rev, 1, "第一次改动的序号");
    assert_eq!(blocks, &vec![([x, y, z], glass)], "格子表");
    // 玻璃要按能不能算 AO 暗格另看，这里只认它是表里的格子
    assert!(relight.iter().all(|p| *p == [x, y, z]), "要重算光照的格子不在格子表里：{relight:?}");
    let col = cols.iter().find(|(k, _)| *k == (0, 0)).map(|(_, c)| c).expect("列表里没有这一格所在的列 (0,0)");
    assert_eq!(col.get(x as usize, y, z as usize), glass, "列表里 (0,0) 的数据里这一格不是玻璃");
}

// 场景：列卸了
#[test]
fn queue_has_unload_for_each_loaded_column() {
    let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 4, pools());
    load(&mut store, (0, 0), &mut Vec::new());
    let had = with_data(&store, (0, 0));
    assert!(had.len() >= disc((0, 0), 4).len(), "有数据的列只有 {} 个", had.len());
    store.out.clear();

    store.update(FAR, STILL);

    let mut unloads: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    for change in &store.out {
        if let Change::Unload(k) = change {
            *unloads.entry(*k).or_default() += 1;
        }
    }
    for k in &had {
        assert_eq!(unloads.get(k).copied().unwrap_or(0), 1, "原来有数据的列 {k:?} 的 Unload 条数");
    }
    // 只对有数据的列出
    for k in unloads.keys() {
        assert!(had.contains(k), "{k:?} 原来没有数据，却出了 Unload");
    }
}

// ---------------- 网格那一半只靠队列 ----------------

// 场景：另一份网格和原来的一样
#[test]
fn second_mesher_gets_same_meshes() {
    let pools = pools();
    let terrain = Arc::new(Terrain::flat());
    let view = 4;
    let mut s = Streamer::new(terrain.clone(), view, pools.clone());
    let mut second = Mesher::new(terrain.height(), view, pools);
    let (mut a, mut b) = (Meshes::new(), Meshes::new());

    // 加载
    settle_both(&mut s, &mut second, (0, 0), &mut a, &mut b);
    assert!(!a.is_empty(), "加载完以后 Streamer 一块网格也没交出来");

    // 放一个火把
    let y = s.store.roof(3, 5);
    assert!(s.store.set_block(3, y, 5, id("torch")), "火把没放上");
    relay(&mut s, &mut second);
    settle_both(&mut s, &mut second, (0, 0), &mut a, &mut b);

    // 挖一格
    let y = s.store.roof(8, 8) - 1;
    let before = a.get(&[0, y >> 4, 0]).cloned();
    assert!(s.store.set_block(8, y, 8, AIR), "地面没挖掉");
    relay(&mut s, &mut second);
    settle_both(&mut s, &mut second, (0, 0), &mut a, &mut b);
    assert_ne!(a.get(&[0, y >> 4, 0]).cloned(), before, "挖了一格，Streamer 这边那个区段的网格没变");

    assert!(!a.is_empty() && !b.is_empty(), "两边的网格表：{} 个、{} 个区段", a.len(), b.len());
    let (ka, kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
    assert_eq!(ka, kb, "两边的区段不一样");
    for (pos, m) in &a {
        assert!(b[pos] == *m, "区段 {pos:?} 两边的面不一样（{} 个面对 {} 个面）", m.0.len(), b[pos].0.len());
    }
}

// 场景：改方块当场重建
#[test]
fn edit_remeshes_at_once() {
    let mut s = Streamer::new(Arc::new(Terrain::flat()), 4, pools());
    settle(&mut s, (0, 0));
    s.mesh.events.clear();
    s.mesh.urgent.clear();
    let (x, z) = (3, 5);
    let y = s.roof(x, z) - 1;
    let section = [x >> 4, y >> 4, z >> 4];

    let start = Instant::now();
    assert!(s.set_block(x, y, z, AIR), "地面没挖掉");
    loop {
        // 后台整列网格的队列里不该有这个区段
        for e in s.mesh.events.drain(..) {
            if let Event::Mesh(m) = e {
                assert_ne!(m.pos, section, "这个区段的网格是从后台整列网格的队列来的");
            }
        }
        let got = s.mesh.urgent.drain(..).any(|e| matches!(e, Event::Mesh(m) if m.pos == section));
        if got {
            break;
        }
        assert!(start.elapsed() < Duration::from_millis(150), "挖掉以后 150 毫秒，urgent 里还没有区段 {section:?} 的新网格");
        nap();
        s.update((0, 0), STILL);
    }
}

// 场景：卸载传到渲染端
#[test]
fn unload_reaches_renderer() {
    let view = 4;
    let mut s = Streamer::new(Arc::new(Terrain::flat()), view, pools());
    // 渲染端手里每一列有哪些区段
    let mut shown: BTreeMap<[i32; 2], BTreeSet<i32>> = BTreeMap::new();
    for e in settle(&mut s, (0, 0)) {
        match e {
            Event::Mesh(m) => {
                shown.entry([m.pos[0], m.pos[2]]).or_default().insert(m.pos[1]);
            }
            Event::Remove(p) => {
                shown.entry([p[0], p[2]]).or_default().remove(&p[1]);
            }
            Event::Unload(c, _) => panic!("中心没动，渲染端却收到 {c:?} 的 Unload"),
            Event::Ready(_) | Event::Light(..) => {}
        }
    }
    let r = view + 8;
    let meshed: Vec<[i32; 2]> = (-r..=r).flat_map(|z| (-r..=r).map(move |x| [x, z])).filter(|c| s.meshed(c[0], c[1])).collect();
    assert!(meshed.len() >= disc((0, 0), view).len(), "做好网格的列只有 {} 个", meshed.len());
    assert!(shown.get(&[0, 0]).is_some_and(|ys| !ys.is_empty()), "(0,0) 一个区段的网格也没有");

    // 中心挪走；收到每一列的 Unload 为止
    let mut unloads: BTreeMap<[i32; 2], Vec<Vec<i32>>> = BTreeMap::new();
    let start = Instant::now();
    loop {
        s.update(FAR, STILL);
        for e in s.mesh.events.drain(..).chain(s.mesh.urgent.drain(..)) {
            if let Event::Unload(c, ys) = e {
                unloads.entry(c).or_default().push(ys);
            }
        }
        if meshed.iter().all(|c| unloads.contains_key(c)) {
            break;
        }
        assert!(start.elapsed() < WAIT, "等渲染端的队列里出现每一列的 Unload，超时（{}/{}）", unloads.len(), meshed.len());
        nap();
    }
    for c in &meshed {
        let got = &unloads[c];
        assert_eq!(got.len(), 1, "{c:?} 的 Unload 条数");
        let ys: BTreeSet<i32> = got[0].iter().copied().collect();
        assert_eq!(ys.len(), got[0].len(), "{c:?} 的 Unload 里区段有重复：{:?}", got[0]);
        assert_eq!(ys, shown.get(c).cloned().unwrap_or_default(), "{c:?} 的 Unload 带的区段和渲染端手里的不一样");
    }
}

// 场景：没有列外壳也能改
#[test]
fn mesher_edits_without_column_shell() {
    let terrain = Terrain::flat();
    let h = terrain.height();
    let col = terrain.column(0, 0, 0).expect("超平坦给不出 (0,0) 这一列");
    let glass = id("glass");
    // 地面上面一格
    let y = (h.min_y()..h.end()).rev().find(|&y| col.get(3, y, 5) != AIR).expect("(0,0) 整列是空的") + 1;
    assert_eq!(col.get(3, y, 5), AIR);

    let mut mesher = Mesher::new(h, 4, pools());
    mesher.apply(Change::Load((0, 0), col.clone()));
    assert_eq!(mesher.block(3, y, 5), Some(AIR), "收到 Load 以后网格器自己那一份里读不到这一格");
    mesher.apply(Change::Blocks { rev: 1, cols: vec![], blocks: vec![([3, y, 5], glass)], relight: vec![[3, y, 5]] });

    assert_eq!(mesher.block(3, y, 5), Some(glass), "只有格子表的 Blocks 没改到网格器自己那一份");
}

// ---------------- 光照只算一遍、不靠网格 ----------------

// 场景：没有网格也有光照
#[test]
fn lights_work_without_mesher() {
    let pools = pools();
    let terrain = Arc::new(Terrain::flat());
    let mut lights = Lights::new(terrain.height(), pools.clone());
    let mut store = ChunkStore::new(terrain, 4, pools);
    settle_lights(&mut store, &mut lights, (0, 0));
    assert!(lights.column(0, 0).is_some(), "窗口里的 (0,0) 没有光照结果");

    let (x, z) = (3, 5);
    let y = store.roof(x, z); // 地面上面一格
    assert_eq!(store.block(x, y, z), Some(AIR));
    assert_eq!(lights.light_at(x, y, z).1, 0, "放火把以前这一格就有方块光");
    assert_eq!(lights.light_at(x, y, z).0, 15, "露天的格子天空光");

    assert!(store.set_block(x, y, z, id("torch")), "火把没放上");
    feed(&mut store, &mut lights);
    settle_lights(&mut store, &mut lights, (0, 0));

    assert_eq!(lights.light_at(x, y, z).1, 14, "火把那一格的方块光");
    assert_eq!(lights.light_at(x + 3, y, z).1, 11, "往旁边 3 格的方块光");
    assert_eq!(lights.light_at(x + 3, y, z).0, 15, "火把旁边露天的格子天空光");
    assert_eq!(lights.light_at(40, store.roof(40, 40), 40), (15, 0), "远处露天的格子");
}

/// 周围 9 列现在的光照，每格都读出来（往下往上各多看一段）。
fn around(lights: &Lights, h: world::height::LevelHeight) -> Vec<u16> {
    let mut out = Vec::new();
    for (cx, cz) in (-1..=1).flat_map(|z| (-1..=1).map(move |x| (x, z))) {
        let l = lights.column(cx, cz).expect("九列都算好了");
        for y in h.ys() {
            out.extend((0..256).map(|i| l.get(i & 15, y, i >> 4)));
        }
    }
    out
}

// crowd-tick / 不影响光照的改动不重算光照：两个场景接着做
#[test]
fn edits_that_keep_the_light_are_not_relit() {
    let pools = pools();
    let terrain = Arc::new(Terrain::flat());
    let h = terrain.height();
    let mut lights = Lights::new(h, pools.clone());
    let mut store = ChunkStore::new(terrain.clone(), 4, pools.clone());
    settle_lights(&mut store, &mut lights, (0, 0));
    let y = store.roof(3, 5) - 1;
    // 先露出来：头一次挖开的地方可能带出矿
    assert!(store.set_block(3, y, 5, id("dirt")));
    feed(&mut store, &mut lights);
    settle_lights(&mut store, &mut lights, (0, 0));
    let (was, before) = (lights.computed, around(&lights, h));

    // 泥土变成草方块
    assert!(store.set_block(3, y, 5, id("grass_block")));
    let rev = match &store.out[..] {
        [Change::Blocks { rev, relight, .. }] => {
            assert!(relight.is_empty(), "草方块和泥土的光照属性一样：{relight:?}");
            *rev
        }
        other => panic!("队列里应该只有一条 Blocks，有 {} 条", other.len()),
    };
    lights.out.clear();
    feed(&mut store, &mut lights);
    let mut got: Vec<_> = lights.out.drain(..).map(|l| (l.col, l.rev)).collect();
    got.sort();
    let want: Vec<_> = (-1..=1).flat_map(|x| (-1..=1).map(move |z| ((x, z), rev))).collect();
    assert_eq!(got, want, "周围 9 列各收到一份标着这次编号的");
    settle_lights(&mut store, &mut lights, (0, 0));
    assert_eq!(lights.computed, was, "一列都不该重算");
    assert!(around(&lights, h) == before, "光照变了");
    assert_eq!(lights.lit((0, 0)).map(|l| l.rev), Some(rev));

    // 同一批里又有不影响的，又有放火把的
    assert!(store.set_blocks(&[([3, y, 5], id("dirt")), ([9, y + 1, 9], id("torch"))]));
    feed(&mut store, &mut lights);
    settle_lights(&mut store, &mut lights, (0, 0));
    assert_eq!(lights.computed, was + 9, "只有火把周围的 9 列重算");
    assert_eq!(lights.light_at(9, y + 1, 9).1, 14, "火把那一格的方块光");
    let mut fresh = Lights::new(h, pools);
    settle_lights(&mut store, &mut fresh, (0, 0));
    assert!(around(&lights, h) == around(&fresh, h), "和从头算的不一样");
}

// 场景：单人只算一遍
#[test]
fn single_player_lights_computed_once() {
    let mut s = Streamer::new(Arc::new(Terrain::flat()), 4, pools());
    settle(&mut s, (0, 0));
    let from_lights = s.lights.column(0, 0).expect("Lights 手里没有 (0,0) 的光照");
    let from_mesh = s.mesh.column_light(0, 0).expect("网格那一半手里没有 (0,0) 的光照");
    assert!(Arc::ptr_eq(&from_lights, &from_mesh), "网格那一半手里 (0,0) 的光照和 Lights 手里的不是同一个 Arc");
}

// 场景：窗口外不算
#[test]
fn no_light_outside_window() {
    let pools = pools();
    let terrain = Arc::new(Terrain::flat());
    let mut lights = Lights::new(terrain.height(), pools.clone());
    let mut store = ChunkStore::new(terrain, 12, pools);
    settle_lights(&mut store, &mut lights, (0, 0));

    // 窗口里的列真的算了：有结果，地面底下是黑的
    assert!(lights.column(0, 0).is_some(), "窗口里的 (0,0) 没有光照结果");
    let ground = store.roof(3, 5) - 1;
    assert_eq!(lights.light_at(3, ground + 1, 5), (15, 0), "窗口里露天的格子");
    assert_eq!(lights.light_at(3, ground - 1, 5), (0, 0), "窗口里地面底下的格子");

    // 离中心 10 列的那一列
    assert!(store.column(10, 0).is_some(), "视距 12，离中心 10 列的那一列没有数据");
    let ground = store.roof(10 * 16 + 3, 5) - 1;
    assert_eq!(lights.light_at(10 * 16 + 3, ground + 1, 5), (15, 0), "窗口外的列查光照应该得到露天");
    assert!(lights.column(10, 0).is_none(), "Lights 有窗口外 (10,0) 的结果");
}
