//! 场景测试：区块只发改动，客户端自己生成其余的（openspec 变更 gen-delta，`specs/gen-delta/spec.md`，一个场景一个测试）。
//!
//! 台子是区块同步的那个：真的 [`server::Server`]、真的区块，客户端经回环地址上的 QUIC 连进来。两端怎么确认地形一样在
//! `scenario_gen_handshake`，这里直接给客户端一份地形。名字以 `jar_` 开头的要读本机的官方 26.3 jar，找不到就失败。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::thread::ThreadId;
use std::time::Instant;

use glam::IVec3;
use net::Scheme;
use sim::level::{BlockEntity, Sign};
use world::chunks::{Change, Columns};
use world::climate::Climate;
use world::generator::{ChunkGenerator, GeneratorContext, Registry};
use world::terrain_gen::{Ground, Terrain};
use world::{BlockId, Column};

use crate::scenario_chunk_sync::{Col, QUIET, Random, Stage, WAIT, id, nap, scribble, varied, view};

const RADIUS: i32 = 4;

fn plain() -> Terrain {
    varied(Default::default(), Default::default())
}

/// 第 `i` 个客户端的地形建好了，服务器知道。
fn ready(s: &mut Stage, i: usize, terrain: Terrain) {
    s.clients[i].replica.generator.set(Arc::new(terrain));
    s.server.players[i].seen.chunk.generates = true;
}

fn join(s: &mut Stage, name: &str) -> usize {
    s.views.insert(name.into(), view(s.center, RADIUS));
    s.join(name, Scheme::Quic)
}

/// 走刻，到每个人视野里的列都有了，没有正在生成的。
#[track_caller]
pub(crate) fn settle(s: &mut Stage) {
    let start = Instant::now();
    loop {
        s.finish();
        let views = s.views.values().map(|v| v.columns().count()).collect::<Vec<_>>();
        if s.clients.iter().zip(views).all(|(c, n)| c.replica.chunk.making() == 0 && c.replica.chunk.columns().count() == n) {
            return s.fence();
        }
        assert!(start.elapsed() < WAIT, "列一直没齐");
        nap();
    }
}

/// 第 `i` 个客户端收到过的列：（整列的，只有改动的）。
fn received(s: &Stage, i: usize) -> (BTreeSet<Col>, BTreeSet<Col>) {
    let of = |delta: bool| s.clients[i].replica.chunk.received.iter().filter(|r| r.1 == delta).map(|r| r.0).collect();
    (of(false), of(true))
}

fn around() -> BTreeSet<Col> {
    view((0, 0), RADIUS).columns().collect()
}

// ---------------- 只发改动 ----------------

fn vanilla(jar: &PathBuf) -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").unwrap().clone();
    let ctx = GeneratorContext { seed: 20_261_227, settings: &p.overworld.settings, dimension: &p.overworld.dimension, jar: Some(jar), bare: &[], generated: &Default::default(), table: None, biome_tags: &r.biome_tags, packs: &[] };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap()
}

fn jar() -> PathBuf {
    assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它")
}

// gen-delta / 只发改动 / 没人动过的地方
#[test]
fn jar_没人动过的地方() {
    let jar = jar();
    let mut s = Stage::with(Arc::new(vanilla(&jar)), RADIUS + 2, Default::default());
    s.load(around());
    let (a, b) = (join(&mut s, "A"), join(&mut s, "B"));
    ready(&mut s, a, vanilla(&jar));
    settle(&mut s);
    s.same(a);
    s.same(b);
    assert_eq!(received(&s, a), (BTreeSet::new(), around()), "A 收到的都是改动");
    assert_eq!(received(&s, b), (around(), BTreeSet::new()), "B 收到的都是整列");
    let bytes = |i: usize| s.clients[i].replica.chunk.received.iter().map(|r| r.2).sum::<usize>();
    let (delta, whole) = (bytes(a), bytes(b));
    println!("{} 列：整列 {whole} 字节，改动 {delta} 字节", around().len());
    // 只是量一下，写进收尾说明用：换一份没算过的地形，一个线程上生成一列多久
    let (t, start) = (vanilla(&jar), Instant::now());
    (0..32).for_each(|i| drop(t.column(100 + i % 8, i / 8, 0)));
    println!("生成一列 {:.1} 毫秒", start.elapsed().as_secs_f64() * 1000.0 / 32.0);
    assert!(delta * 10 < whole, "改动 {delta} 字节，整列 {whole} 字节");
}

// gen-delta / 只发改动 / 一直在改
#[test]
fn 一直在改() {
    let mut s = Stage::new(RADIUS + 3);
    s.load(around());
    let a = join(&mut s, "A");
    ready(&mut s, a, plain());
    let mut r = Random(20_261_227);
    let (mut changed, mut making) = (0, 0);
    for i in 0..160 {
        s.center = (i / 8, i / 40);
        s.views.insert("A".into(), view(s.center, RADIUS));
        let cols: Vec<Col> = view(s.center, RADIUS).columns().collect();
        let hot: Vec<[i32; 3]> = (0..12).map(|k| [s.center.0 * 16 + k * 9 - 50, 25 + k % 3, s.center.1 * 16 + 40 - k * 7]).collect();
        for _ in 0..20 {
            changed += scribble(&mut s, &mut r, &cols, &hot) as usize;
        }
        s.tick();
        making += (s.clients[a].replica.chunk.making() > 0) as usize;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(changed > 1500, "前提：真的改了很多格，只有 {changed}");
    assert!(making > 1, "前提：有好几刻是边生成边改的，只有 {making}");
    settle(&mut s);
    s.same(a);
    let (whole, delta) = received(&s, a);
    assert!(whole.is_empty() && delta.len() > around().len(), "收到整列 {whole:?}，改动 {} 列", delta.len());
}

// gen-delta / 只发改动 / 还没准备好
#[test]
fn 还没准备好() {
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    assert!(s.store.set_block(3, 50, 3, id("glass")));
    let (a, b) = (join(&mut s, "A"), join(&mut s, "B"));
    ready(&mut s, a, plain());
    settle(&mut s);
    s.same(a);
    s.same(b);
    assert_eq!(received(&s, a), (BTreeSet::new(), around()));
    assert_eq!(received(&s, b), (around(), BTreeSet::new()));
}

// gen-delta / 只发改动 / 列比告示牌晚到
#[test]
fn 列比告示牌晚到() {
    let gate: Arc<RwLock<()>> = Arc::default();
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    let p = IVec3::new(3, 40, 3);
    let mut sign = Sign::default();
    sign.text[0][1] = "你好".into();
    s.store.set_block(p.x, p.y, p.z, id("oak_sign"));
    s.game.lv.entities.insert(p, BlockEntity { sign: Some(Box::new(sign)), ..Default::default() });
    let a = join(&mut s, "A");
    ready(&mut s, a, varied(Default::default(), gate.clone()));
    let closed = gate.write().unwrap();
    s.finish();
    // 列发出去以后的下一刻才发它的方块实体
    s.tick();
    s.fence();
    assert_eq!(s.clients[a].replica.chunk.columns().count(), 0, "前提：一列也没生成完");
    drop(closed);
    settle(&mut s);
    // 列到了以后服务器没有再发一遍，字是先到的那份
    let held = s.clients[a].replica.block_entities.get(p).expect("告示牌没有字");
    assert_eq!(held.sign.as_ref().unwrap().text[0][1], "你好");
}

// ---------------- 不能这样发的照旧发整列 ----------------

// gen-delta / 不能这样发的照旧发整列 / 三种列
#[test]
fn jar_三种列() {
    let jar = jar();
    let mut s = Stage::with(Arc::new(vanilla(&jar)), RADIUS + 2, Default::default());
    let (biome, old, many) = ((1, 0), (-1, 2), (2, -2));
    s.store.generated.set_current(vec!["rmc_test:old".into()]);
    s.store.generated.mark(old);
    s.store.generated.set_current(vec!["rmc_test:new".into()]);
    s.load(around());
    let h = s.store.height();
    let x = biome.0 * 16;
    let n = s.store.terrain().generator().fill_biomes([x, h.min_y(), 0], [x + 15, h.max_y(), 15], "minecraft:desert", &|_| true);
    assert!(n > 0, "前提：真的改了群系");
    let glass = id("glass");
    let cells: Vec<([i32; 3], BlockId)> = (0..256 * 80).map(|i| ([many.0 * 16 + (i & 15), 200 + (i >> 8), many.1 * 16 + (i >> 4 & 15)], glass)).collect();
    assert!(s.store.set_blocks(&cells));
    let a = join(&mut s, "A");
    ready(&mut s, a, vanilla(&jar));
    settle(&mut s);
    s.same(a);
    let (whole, delta) = received(&s, a);
    let odd = BTreeSet::from([biome, old, many]);
    assert_eq!(whole, odd);
    assert_eq!(delta, &around() - &odd);
}

// ---------------- 对不上退回整列 ----------------

/// 有几列算出来和 `inner` 不一样：半空中多一块钻石。
struct Wrong {
    inner: Terrain,
    which: fn(Col) -> bool,
}

const MARK: [i32; 3] = [5, 70, 5];

impl ChunkGenerator for Wrong {
    fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<Column>> {
        let mut c = self.inner.column(cx, cz, open)?;
        if (self.which)((cx, cz)) {
            Arc::make_mut(&mut c).set(MARK[0] as usize, MARK[1], MARK[2] as usize, id("diamond_block"));
        }
        Some(c)
    }

    fn grounds(&self, _: i32, _: i32, _: i32, _: usize) -> Option<Vec<Ground>> {
        None
    }

    fn climate(&self, cx: i32, cz: i32) -> Climate {
        self.inner.climate(cx, cz)
    }

    fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        self.inner.unearth(col, cx, cz, which)
    }
}

fn wrong(which: fn(Col) -> bool) -> Terrain {
    let inner = plain();
    Terrain::new(inner.preset(), inner.stem().clone(), Box::new(Wrong { inner, which }))
}

/// 算错的列一次也没有以错的样子出现过。
#[track_caller]
fn never_wrong(s: &Stage, i: usize) {
    for change in &s.clients[i].log {
        if let Change::Load(c, col) = change {
            assert_ne!(col.get(MARK[0] as usize, MARK[1], MARK[2] as usize), id("diamond_block"), "{c:?} 出现过算错的样子");
        }
    }
}

// gen-delta / 对不上退回整列 / 客户端算出来的不一样
#[test]
fn 客户端算出来的不一样() {
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    let a = join(&mut s, "A");
    ready(&mut s, a, wrong(|c| matches!(c, (0, 0) | (1, 2) | (-3, 1))));
    settle(&mut s);
    s.same(a);
    never_wrong(&s, a);
    assert_eq!(received(&s, a), (BTreeSet::from([(0, 0), (1, 2), (-3, 1)]), around()));
    assert!(s.server.players[a].seen.chunk.generates, "只错几列，别的照旧发改动");
}

// gen-delta / 对不上退回整列 / 全都不一样
#[test]
fn 全都不一样() {
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    let a = join(&mut s, "A");
    ready(&mut s, a, wrong(|_| true));
    settle(&mut s);
    s.same(a);
    never_wrong(&s, a);
    assert!(!s.server.players[a].seen.chunk.generates, "错了这么多，以后都该发整列");
    assert_eq!(received(&s, a).0, around());
    // 走到新的地方，一列改动也不再发
    s.clients[a].replica.chunk.received.clear();
    s.center = (3, 0);
    s.views.insert("A".into(), view(s.center, RADIUS));
    settle(&mut s);
    s.same(a);
    assert!(received(&s, a).1.is_empty() && !received(&s, a).0.is_empty());
}

// ---------------- 生成不占画面所在的线程 ----------------

// gen-delta / 生成不占画面所在的线程 / 没生成完就走了
#[test]
fn 没生成完就走了() {
    let gate: Arc<RwLock<()>> = Arc::default();
    let threads: Arc<Mutex<Vec<ThreadId>>> = Arc::default();
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    let a = join(&mut s, "A");
    ready(&mut s, a, varied(threads.clone(), gate.clone()));
    let closed = gate.write().unwrap();
    s.finish();
    let start = Instant::now();
    // 放矿在问气候前面：记到了线程就是有一列生成到一半
    while threads.lock().unwrap().is_empty() {
        assert!(start.elapsed() < WAIT, "一直没开始生成");
        nap();
    }
    assert_eq!(s.clients[a].replica.chunk.making(), around().len(), "前提：都收到了，一列也没生成完");
    s.views.remove("A");
    s.finish();
    assert_eq!(s.clients[a].replica.chunk.making(), 0, "撤了就不等了");
    drop(closed);
    let start = Instant::now();
    while start.elapsed() < QUIET {
        s.tick();
        nap();
    }
    assert_eq!(s.clients[a].replica.chunk.columns().count(), 0);
    assert!(s.clients[a].log.is_empty(), "出过 {} 条变化", s.clients[a].log.len());
}

// gen-delta / 生成不占画面所在的线程 / 不在收包的线程上生成
#[test]
fn 不在收包的线程上生成() {
    let threads: Arc<Mutex<Vec<ThreadId>>> = Arc::default();
    let mut s = Stage::new(RADIUS + 2);
    s.load(around());
    let a = join(&mut s, "A");
    ready(&mut s, a, varied(threads.clone(), Default::default()));
    settle(&mut s);
    let threads = threads.lock().unwrap();
    // 生成一列要问一次气候、放一次埋着的矿，都会记下线程
    assert!(threads.len() >= around().len() * 2, "前提：每一列都记到了，只有 {} 次", threads.len());
    let here = std::thread::current().id();
    assert!(threads.iter().all(|t| *t != here), "在收包的线程上生成了");
}
