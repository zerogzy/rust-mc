use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use world::chunks::{Change, ChunkStore};
use world::generated::Generated;
use world::terrain_gen::Terrain;
use world::{AIR, GRASS};

type At = (i32, i32);

const FROM: At = (10_000, 10_000);
const TO: At = (10_127, 10_127);
const OUTSIDE: At = (9_999, 10_000);
const CENTER: At = (10_010, 10_010);
const VIEW: i32 = 8;
const STILL: (f64, f64) = (0.0, 0.0);
const WAIT: Duration = Duration::from_secs(60);

fn pools() -> Arc<jobs::Pools> {
    let pools = jobs::build_pools(&jobs::Topology { performance: vec![0, 1, 2, 3], efficiency: vec![0], detected: false });
    assert_eq!(pools.background_threads, 1, "前提：后台只有一个线程，生成任务按派发顺序执行");
    Arc::new(pools)
}

fn flat() -> Arc<Terrain> {
    Arc::new(super::world_generator::create(&world::generator::Registry::builtin(), "minecraft:flat", None))
}

fn reserved_store(pools: Arc<jobs::Pools>) -> ChunkStore {
    let mut store = ChunkStore::new(flat(), VIEW, pools);
    store.reserve(FROM, TO);
    store
}

fn reserved((x, z): At) -> bool {
    (FROM.0..=TO.0).contains(&x) && (FROM.1..=TO.1).contains(&z)
}

fn update_until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < WAIT, "等区块加载完成超时");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn load_forced(store: &mut ChunkStore, columns: &[At]) {
    store.set_forced(columns.iter().copied().collect());
    update_until(|| {
        store.update_all(&[]);
        columns.iter().all(|&(x, z)| store.column(x, z).is_some())
    });
}

// reserved-chunks / 划出来的区块不归生成器管 / 是空的
#[test]
fn forced_reserved_chunk_is_all_air() {
    let mut store = reserved_store(pools());
    load_forced(&mut store, &[FROM, OUTSIDE]);
    assert!(!store.is_current(FROM), "客户端不能按种子还原划出来的列");
    assert!(store.is_current(OUTSIDE), "区外的列仍可按种子还原");

    let outside = store.column(OUTSIDE.0, OUTSIDE.1).expect("区外的强制加载列应已加载");
    for z in 0..16 {
        for x in 0..16 {
            assert_eq!(outside.get(x, -61, z), GRASS, "区外第 −61 层的 ({x}, {z}) 应为草方块");
        }
    }

    let inside = store.column(FROM.0, FROM.1).expect("划区内的强制加载列应已加载");
    for y in store.height().ys() {
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(inside.get(x, y, z), AIR, "划区内列的 ({x}, {y}, {z}) 应为空气");
            }
        }
    }
}

// level-set / 世界事件每个世界一次 / 处理器改方块：邻列没加载，强制列也要在模拟前读到新的亮度。
#[test]
fn ticket_light_follows_deferred_neighbor() {
    let mut store = ChunkStore::new(flat(), VIEW, pools());
    let mut lights = world::stream::Lights::new(store.height(), store.pools().clone());
    let cave = world::Identifier::parse("rmc_test:cave").unwrap();
    store.add_dimension(cave, flat());
    assert!(store.turn_to(cave, &mut lights));
    store.generated.set_current(Vec::new());
    let glow = world::id_of("glowstone").unwrap();
    assert!(store.set_block(16, 5, 8, glow));
    assert!(store.generated.dirty);
    assert_eq!(store.generated.index_of((1, 0)), None);
    store.set_forced([(0, 0)].into_iter().collect());
    let mut step = |store: &mut ChunkStore, expected| {
        store.update_all(&[]);
        for change in std::mem::take(&mut store.out) {
            lights.apply(&change, store);
        }
        lights.update((0, 0), store);
        assert_eq!(lights.light_at(15, 5, 8).1, expected);
        assert_eq!(store.columns().count(), 1);
        assert!(!store.column_loaded(16, 8));
    };
    step(&mut store, 14);
    assert!(store.set_block(16, 5, 8, AIR));
    step(&mut store, 0);
    assert!(store.set_block(16, 5, 8, glow));
    step(&mut store, 14);
    step(&mut store, 14);
    assert_eq!(lights.computed, 3);
}

#[test]
fn remote_reserved_boundary_lights_without_players() {
    let mut store = reserved_store(pools());
    let mut lights = world::stream::Lights::new(store.height(), store.pools().clone());
    load_forced(&mut store, &[FROM]);
    let (x, z) = (FROM.0 * 16, FROM.1 * 16);
    assert!(store.set_block(x, 0, z, world::id_of("torch").unwrap()));
    for change in &store.out {
        lights.apply(change, &store);
    }
    lights.update_all(&[], &store);
    assert_eq!(lights.computed, 1);
    update_until(|| {
        lights.update_all(&[], &store);
        lights.lit(FROM).is_some()
    });
    assert_eq!(lights.light_at(x + 1, 0, z).1, 13);
    assert_eq!(store.columns().count(), 1);
}

#[test]
fn ordinary_column_next_to_unloaded_reservation_gets_light() {
    let mut store = reserved_store(pools());
    let mut lights = world::stream::Lights::new(store.height(), store.pools().clone());
    let (cx, cz) = OUTSIDE;
    let cols: Vec<_> = (cx - 1..=cx + 1).flat_map(|x| (cz - 1..=cz + 1).map(move |z| (x, z))).filter(|&c| !reserved(c)).collect();
    load_forced(&mut store, &cols);
    let (x, z) = (cx * 16 + 14, cz * 16 + 8);
    assert!(store.set_block(x, 0, z, world::id_of("torch").unwrap()));
    for change in &store.out {
        lights.apply(change, &store);
    }
    lights.update(OUTSIDE, &store);
    assert!(lights.computed > 0);
    update_until(|| {
        lights.update(OUTSIDE, &store);
        lights.lit(OUTSIDE).is_some()
    });
    assert_eq!(lights.light_at(x + 1, 0, z).1, 13);
    assert_eq!(store.columns().count(), cols.len());
}

#[test]
fn torch_in_isolated_reserved_column() {
    let mut store = reserved_store(pools());
    let mut lights = world::stream::Lights::new(store.height(), store.pools().clone());
    load_forced(&mut store, &[CENTER]);
    let (x, z) = (CENTER.0 * 16 + 8, CENTER.1 * 16 + 8);
    assert!(store.set_block(x, 0, z, world::id_of("torch").unwrap()));
    for change in &store.out {
        lights.apply(change, &store);
    }
    lights.update(CENTER, &store);
    assert!(lights.computed > 0, "没有玩家加载周围八列也要能算光");
    update_until(|| {
        lights.update(CENTER, &store);
        lights.lit(CENTER).is_some()
    });
    assert_eq!(lights.light_at(x + 1, 0, z).1, 13);
    assert_eq!(store.columns().count(), 1);
}

#[test]
fn removing_ticket_unloads_even_in_view() {
    let mut store = reserved_store(pools());
    assert_eq!(store.peek(CENTER.0, CENTER.1).unwrap().get(0, -61, 0), AIR);
    assert!(store.column(CENTER.0, CENTER.1).is_none());
    load_forced(&mut store, &[CENTER]);
    store.update(CENTER, STILL);
    assert!(store.set_block(CENTER.0 * 16, -61, CENTER.1 * 16, world::STONE));
    store.set_forced(Default::default());
    store.update(CENTER, STILL);
    assert!(store.column(CENTER.0, CENTER.1).is_none());
    assert_eq!(store.peek(CENTER.0, CENTER.1).unwrap().get(0, -61, 0), world::STONE);
    load_forced(&mut store, &[CENTER]);
    assert!(store.set_block(CENTER.0 * 16, -61, CENTER.1 * 16, AIR));
    assert!(store.edits().get(&CENTER).is_none_or(|e| e.is_empty()));
}

// reserved-chunks / 划出来的区块不归生成器管 / 没点名的不加载
#[test]
fn player_view_does_not_load_reserved_chunks() {
    let pools = pools();
    let mut control = ChunkStore::new(flat(), VIEW, pools.clone());
    let mut store = reserved_store(pools.clone());
    let visible: Vec<At> = (-VIEW..=VIEW)
        .flat_map(|z| (-VIEW..=VIEW).map(move |x| (x, z)))
        .filter(|&(x, z)| x * x + z * z <= VIEW * VIEW)
        .map(|(x, z)| (CENTER.0 + x, CENTER.1 + z))
        .collect();
    assert!(visible.iter().copied().all(reserved), "前提：视野内的列都在划区内");

    let mut update_reserved = || {
        store.update(CENTER, STILL);
        for change in store.out.drain(..) {
            if let Change::Load(at, _) = change {
                assert!(!reserved(at), "没有点名却发出了划区内 {at:?} 的加载事件");
            }
        }
        assert!(store.columns().all(|(at, _)| !reserved(at)), "没有点名却留下了划区内的列");
    };

    // 两边用同一个中心更新，直到未划区的对照把视野内的列加载齐。
    update_until(|| {
        update_reserved();
        control.update(CENTER, STILL);
        control.out.clear();
        visible.iter().all(|&(x, z)| control.column(x, z).is_some())
    });
    // 等排在空任务前的后台任务完成，再收一次结果。
    pools.background.install(|| ());
    update_reserved();
}

/// 测试结束或断言失败时自动删除自己建的存档目录。
struct SaveDir(PathBuf);

impl SaveDir {
    fn new() -> Self {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("rmc-test-{}-reserved-generated-{stamp}", std::process::id()));
        fs::create_dir(&path).expect("创建测试存档目录");
        Self(path)
    }
}

impl Drop for SaveDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// reserved-chunks / 划出来的区块不归生成器管 / 没有生成记录
#[test]
fn generated_save_omits_reserved_chunks() {
    let mut store = reserved_store(pools());
    let features = store.terrain().feature_set();
    store.generated.set_current(features);
    assert!(store.generated.tracking(), "前提：已开启生成记录");
    assert!(store.generated.index_of(OUTSIDE).is_none(), "前提：区外的对照列尚未生成");

    // 同时点名划区的两个端点和区外的一列，检验闭区间和生成记录的正对照。
    load_forced(&mut store, &[FROM, TO, OUTSIDE]);
    let dir = SaveDir::new();
    let path = dir.0.join("generated.json");
    fs::write(&path, store.generated.encode()).expect("写入生成记录");
    let bytes = fs::read(&path).expect("读取生成记录");
    let saved = Generated::decode(&bytes).expect("解码生成记录");
    assert!(saved.index_of(OUTSIDE).is_some(), "真正生成的区外列应有记录");
    for z in FROM.1..=TO.1 {
        for x in FROM.0..=TO.0 {
            assert!(saved.index_of((x, z)).is_none(), "划区内的 ({x}, {z}) 不应有生成记录");
        }
    }
}
