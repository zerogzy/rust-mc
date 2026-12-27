//! 场景测试：连着别的服务器时的远处（openspec 变更 remote-far，`specs/remote-far/spec.md`，一个场景一个测试）。
//!
//! 台子是区块同步的那个：真的 [`server::Server`]、真的区块，客户端经回环地址上的 QUIC 连进来，画面那一半照
//! `App::deliver_chunks`、`App::pump_world` 的次序走。名字以 `jar_` 开头的要读本机的官方 26.3 jar，找不到就失败。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Instant;

use net::Scheme;
use protocol::game::chunk::ServerboundLevelFar;
use server::world::recipe::{Here, Offer, Recipe};
use world::chunks::{ColumnEdits, Columns};
use world::generator::{GeneratorContext, Registry};
use world::height::uncell;
use world::lod::{LodEvent, LodStreamer};
use world::mesher::Event;
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::wire::MAX_DELTA;
use world::{AIR, BlockId};

use crate::far::Far;
use crate::scenario_chunk_sync::{Col, POOLS, QUIET, STILL, Stage, WAIT, id, nap, varied, view};

/// 服务器给他看多远，和他自己画完整方块画多远。
const RADIUS: i32 = 4;
const DRAW: i32 = 3;
/// 远景三级：到 256 格，16 个区块。
const LEVELS: u32 = 3;
const SEED: i64 = 20_261_227;

/// （级，区段）→ 排好的面。
type Tiles = BTreeMap<[i32; 4], Vec<u64>>;

fn draw(lod: &mut LodStreamer, center: Col, tiles: &mut Tiles) {
    lod.update((center.0 as f64 * 16.0 + 8.0, center.1 as f64 * 16.0 + 8.0), STILL);
    for e in lod.events.drain(..) {
        match e {
            LodEvent::Mesh(m) => {
                let mut faces = m.mesh.faces;
                faces.sort_unstable();
                let [x, y, z] = m.mesh.pos;
                tiles.insert([m.level as i32, x, y, z], faces);
            }
            LodEvent::Remove(k) => _ = tiles.remove(&k),
        }
    }
    // 交给显卡的当场就到
    lod.landed(|_| true);
}

struct Rig {
    s: Stage,
    st: Streamer,
    lod: LodStreamer,
    far: Far,
    levels: u32,
    tiles: Tiles,
}

impl Rig {
    /// 玩家站在 (0, 0)，还没给他发过区块。`edits` 是存档里早就有的改动；`loaded` = 服务端加载多远。
    fn new(terrain: Terrain, edits: HashMap<Col, Arc<ColumnEdits>>, loaded: i32) -> Rig {
        let height = terrain.height();
        let mut s = Stage::with(Arc::new(terrain), loaded, Default::default());
        s.store.load_edits(edits);
        s.load(view((0, 0), RADIUS).columns());
        s.views.insert("A".into(), view((0, 0), RADIUS));
        s.join("A", Scheme::Quic);
        let blank = Arc::new(Terrain::elsewhere(height).unwrap());
        let st = Streamer::receiver(blank.clone(), DRAW, POOLS.clone());
        let lod = LodStreamer::new(blank, ((DRAW - 1) * 16) as f32, 0, POOLS.clone());
        Rig { s, st, lod, far: Far::default(), levels: LEVELS, tiles: Tiles::new() }
    }

    /// 服务器给种子，两边装的东西一样。
    fn share(&mut self, here: Here) {
        let recipe = Recipe::new(SEED, self.s.store.terrain(), here.clone()).expect("能给");
        self.s.clients[0].replica.generator.here = Some(here);
        self.s.server.chunks.offer = Some(Offer::new(recipe));
    }

    fn go(&mut self, center: Col) {
        self.s.center = center;
        self.s.views.insert("A".into(), view(center, RADIUS));
    }

    fn step(&mut self) {
        self.s.tick();
        self.show();
    }

    /// 画面那一半的一帧。
    fn show(&mut self) {
        let (center, c) = (self.s.center, &mut self.s.clients[0]);
        assert!(c.replica.chunk.fault.is_none(), "{:?}", c.replica.chunk.fault);
        assert!(!c.replica.unknown.keys().any(|n| n.contains("level_far") || n.contains("level_sketch")), "有不认的包：{:?}", c.replica.unknown);
        self.st.update_data(center, STILL);
        let changes = std::mem::take(&mut c.log);
        self.far.frame(&mut self.st, &mut self.lod, &mut c.replica, &changes, self.levels);
        self.st.receive(changes);
        self.st.update_view(center, STILL);
        self.st.store.far_tops(256);
        for (x, z, y, id) in self.st.store.top_changes.drain(..) {
            self.lod.top_changed(x, z, y, id);
        }
        draw(&mut self.lod, center, &mut self.tiles);
        nap();
    }

    /// 走 `n` 刻：不该发生的事，给它够多的机会发生（40 刻补发一遍）。
    fn steps(&mut self, n: u32) {
        (0..n).for_each(|_| self.step());
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Rig) -> bool) {
        let (start, mut steps) = (Instant::now(), 0);
        while !done(self) {
            assert!(start.elapsed() < WAIT, "等不到：{what}，走了 {steps} 步，{}", self.state());
            self.step();
            steps += 1;
        }
    }

    /// 等不到时说明停在哪。
    fn state(&self) -> String {
        let c = &self.s.clients[0].replica.chunk;
        format!(
            "列 {} 正在生成 {} 正在比 {}；远景 {} 块 {} 段，做完了 {}，级数 {}；改过的列：他知道 {:?}，服务端 {:?}，补发过 {:?}",
            c.columns().count(),
            c.making(),
            self.st.store.comparing(),
            self.lod.tile_count(),
            self.tiles.len(),
            self.lod.settled(),
            self.lod.levels,
            self.st.edits().iter().map(|(c, e)| (*c, e.len())).collect::<BTreeMap<_, _>>(),
            self.s.store.edits().iter().map(|(c, e)| (*c, e.len())).collect::<BTreeMap<_, _>>(),
            c.received_far,
        )
    }

    /// 视野里的列都有了，比完了。
    #[track_caller]
    fn settle(&mut self) {
        self.wait("列都到了", |r| {
            let c = &r.s.clients[0].replica.chunk;
            let want: BTreeSet<Col> = view(r.s.center, RADIUS).columns().collect();
            c.making() == 0 && r.st.store.comparing() == 0 && c.columns().collect::<BTreeSet<Col>>() == want
        });
    }

    /// 他记住的改动套在地形上，和服务端的这一列逐格相同。
    fn knows(&self, c: Col) -> bool {
        let terrain = self.s.store.terrain();
        let plain = |col| world::wire::settle(terrain, c, &col);
        let real = plain(self.s.store.peek(c.0, c.1).unwrap());
        let mut mine = world::Column::clone(&plain(terrain.column(c.0, c.1, 0).unwrap()));
        for (&k, &id) in self.st.edits().get(&c).into_iter().flat_map(|e| e.iter()) {
            let (x, y, z) = uncell(k);
            mine.set(x, y, z, id);
        }
        real.height.ys().all(|y| (0..256).all(|k| mine.get(k & 15, y, k >> 4) == real.get(k & 15, y, k >> 4)))
    }

    /// 等到他的远景和单人进同一个世界时画出来的一样。
    #[track_caller]
    fn like_single(&mut self) {
        self.like_single_from(1);
    }

    /// 同上，只比第 `finest` 级和更粗的。
    #[track_caller]
    fn like_single_from(&mut self, finest: i32) {
        let mut want = self.single();
        want.retain(|k, _| k[0] >= finest);
        assert!(want.len() > 100, "前提：有远景，只有 {} 块", want.len());
        let wrong = |r: &Rig| want.iter().filter(|(k, faces)| r.tiles.get(*k) != Some(*faces)).map(|(k, _)| *k).collect::<Vec<_>>();
        let mut left = Vec::new();
        let start = Instant::now();
        self.wait("远景和单人的一样", |r| {
            left = wrong(r);
            if start.elapsed() > WAIT - QUIET && !left.is_empty() {
                eprintln!("和单人不一样的有 {} 段，头几段 {:?}", left.len(), &left[..left.len().min(8)]);
            }
            left.is_empty()
        });
    }

    /// 单人：同一份地形，知道全部改动。
    fn single(&self) -> Tiles {
        let terrain = self.s.store.terrain();
        let mut lod = LodStreamer::new(terrain.clone(), ((DRAW - 1) * 16) as f32, self.levels, POOLS.clone());
        for (&c, edits) in self.s.store.edits() {
            let col = self.s.store.peek(c.0, c.1).unwrap();
            for &k in edits.keys() {
                let (x, _, z) = uncell(k);
                let (y, id) = col.top(x, z);
                lod.top_changed(c.0 * 16 + x as i32, c.1 * 16 + z as i32, y, id);
            }
        }
        let (mut tiles, start) = (Tiles::new(), Instant::now());
        while start.elapsed() < QUIET || !lod.settled() || !lod.idle() {
            assert!(start.elapsed() < WAIT, "单人的远景一直没好");
            draw(&mut lod, self.s.center, &mut tiles);
            nap();
        }
        tiles
    }

    fn sent_far(&self, c: Col) -> bool {
        self.s.clients[0].replica.chunk.received_far.contains(&c)
    }
}

/// 一列上空的平台，16×16，从地面往上 `high` 格的地方。
fn house(c: Col, y: i32, block: BlockId) -> Vec<([i32; 3], BlockId)> {
    (0..256).map(|k| ([c.0 * 16 + (k & 15), y, c.1 * 16 + (k >> 4)], block)).collect()
}

fn saved(houses: &[Col], y: i32) -> HashMap<Col, Arc<ColumnEdits>> {
    let gold = id("gold_block");
    houses.iter().map(|&c| (c, Arc::new(house(c, y, gold).into_iter().map(|([x, y, z], id)| (world::height::cell(x, y, z), id)).collect()))).collect()
}

fn flat() -> Terrain {
    Terrain::flat()
}

// ---------------- 有地形就画得出远处 ----------------

// remote-far / 有地形就画得出远处 / 地形比进世界晚到
#[test]
fn 地形比进世界晚到() {
    let mut r = Rig::new(flat(), saved(&[(1, 1), (9, 2)], 90), RADIUS + 2);
    r.settle();
    // 近处的网格都做好
    let mut last = Instant::now();
    let mut meshes = 0;
    while last.elapsed() < QUIET {
        r.step();
        for e in r.st.mesh.events.drain(..) {
            if let Event::Mesh(_) = e {
                (last, meshes) = (Instant::now(), meshes + 1);
            }
        }
    }
    assert!(meshes > 0, "前提：近处画出来了");
    assert!(!r.far.own() && r.st.edits().is_empty(), "还没有地形");
    r.wait("先照粗的画", |r| !r.tiles.is_empty());
    r.share(Here::default());
    r.wait("地形换上了", |r| r.far.own());
    r.like_single();
    assert!(r.knows((1, 1)) && !r.sent_far((1, 1)), "手里的列自己比出来");
    assert!(!r.st.mesh.events.iter().any(|e| matches!(e, Event::Mesh(_))), "近处的又做了一遍");
}

// remote-far / 有地形就画得出远处 / 地形和区块同一次到
#[test]
fn 地形和区块同一次到() {
    let all: Vec<Col> = view((0, 0), RADIUS).columns().collect();
    let mut r = Rig::new(flat(), saved(&all, 90), RADIUS + 2);
    let start = Instant::now();
    while r.s.clients[0].log.is_empty() {
        assert!(start.elapsed() < WAIT, "一直没收到区块");
        r.s.tick();
        nap();
    }
    // 收包的时候还没有地形，收完就有了
    r.s.clients[0].replica.generator.set(Arc::new(flat()));
    r.show();
    assert!(r.far.own() && r.st.store.comparing() > 0, "前提：就是这一次换上的");
    r.settle();
    assert!(all.iter().all(|c| r.knows(*c)), "有几列改过却不知道");
}

// remote-far / 有地形就画得出远处 / 服务器没给种子
#[test]
fn 服务器没给种子() {
    let mut r = Rig::new(flat(), saved(&[(9, 2)], 90), RADIUS + 2);
    r.settle();
    r.levels = 2;
    // 就算客户端硬要，服务器也不说
    r.s.clients[0].connection.send(ServerboundLevelFar { distance: 64 }).unwrap();
    r.steps(100);
    assert!(!r.far.own());
    assert!(r.s.clients[0].replica.chunk.received_far.is_empty() && r.st.edits().is_empty());
    // 地图照样会来问占位的地形，什么高度的世界都要答得上
    let blank = Terrain::elsewhere(world::LevelHeight::new(-64, 384).unwrap()).unwrap();
    assert!(blank.column(0, 0, 0).is_none() && blank.grounds(0, 0, 1, 4).is_none());
}

/// 真的原版地形。
fn normal() -> (Terrain, PathBuf) {
    let jar: PathBuf = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它");
    let g = Registry::builtin();
    let p = g.preset("minecraft:normal").unwrap().clone();
    let ctx = GeneratorContext { seed: SEED, settings: &p.overworld.settings, dimension: &p.overworld.dimension, jar: Some(&jar), bare: &[], generated: &Default::default(), table: None, biome_tags: &g.biome_tags, packs: &[] };
    (g.create(p.id, p.overworld.clone(), &ctx).unwrap(), jar)
}

// remote-far / 有地形就画得出远处：真的原版地形，有树、有水、有结构
#[test]
fn jar_远景和单人一样() {
    let (terrain, jar) = normal();
    let mut r = Rig::new(terrain, saved(&[(1, 1), (9, 2)], 200), RADIUS + 2);
    r.share(Here { jar: Some(jar), ..Here::default() });
    r.settle();
    r.like_single();
    let edited: Vec<Col> = r.s.store.edits().keys().copied().collect();
    r.wait("改过的列都知道了", |r| edited.iter().all(|&c| r.knows(c)));
}

// ---------------- 没有地形时照粗的画 ----------------

/// 细的两级取到的高度是每 4 格一点的。
fn coarse_heights(r: &mut Rig) {
    let (mine, real) = (r.st.store.terrain().clone(), r.s.store.terrain().clone());
    let mut got = None;
    r.wait("细的也到了", |_| {
        got = mine.grounds(64, -64, 2, 16);
        got.is_some()
    });
    let want = real.grounds(64, -64, 4, 8).unwrap();
    for (i, g) in got.unwrap().iter().enumerate() {
        assert_eq!(g.top, want[i / 32 * 8 + i % 16 / 2].top, "第 {i} 个点");
    }
}

// remote-far / 没有地形时照粗的画 / 没给种子也有远景：真的原版地形，有树、有水、有结构
#[test]
fn jar_没给种子也有远景() {
    let mut r = Rig::new(normal().0, saved(&[(1, 1), (9, 2)], 200), RADIUS + 2);
    r.levels = 4;
    r.settle();
    r.like_single_from(3);
    assert!(!r.far.own() && r.tiles.keys().any(|k| k[0] == 1), "细的几级也有");
    coarse_heights(&mut r);
}

// remote-far / 没有地形时照粗的画 / 没给种子也有远景
#[test]
fn 没给种子也有远景() {
    let mut r = Rig::new(flat(), saved(&[(1, 1), (9, 2), (-20, 5)], 90), RADIUS + 2);
    r.levels = 4;
    r.settle();
    r.like_single_from(3);
    assert!(!r.far.own() && r.st.edits().is_empty(), "改过哪里不说");
    coarse_heights(&mut r);
}

// remote-far / 没有地形时照粗的画 / 颜色对得上
#[test]
fn jar_颜色对得上() {
    let mut r = Rig::new(normal().0, Default::default(), RADIUS + 2);
    r.wait("有粗的了", |r| r.far.ready());
    let (mine, real) = (r.st.store.terrain().clone(), r.s.store.terrain().clone());
    let (x, z) = (-700.0, 300.0);
    let origin = world::tint::corner(mine.tint_texel(), x, z);
    r.wait("颜色到了", |_| mine.tint_ready(origin, mine.tint_texel(), world::tint::SIZE));
    // 地图取得和单人一样细，不然群系的边界是糊的
    let mut grid = None;
    r.wait("地图的颜色到了", |_| {
        grid = crate::map::tint_grid(&mine);
        grid.is_some()
    });
    assert_eq!(grid, crate::map::tint_grid(&real));
    let (at, got) = world::tint::build(&mine, x, z).unwrap();
    assert_eq!((at, mine.tint_texel()), (origin, world::tint::BIOME_TEXEL));
    // 服务端是 16×16 个点一块地算的。两种群系一样近时照原版取上一个点的那种，整张一起算在这种点上会不同，所以也按块比
    let n = world::sketch::SIDE as i32;
    let cell = |i: usize| [at[0].div_euclid(32) + (i % world::tint::SIZE) as i32, at[1].div_euclid(32) + (i / world::tint::SIZE) as i32];
    let mut blocks: HashMap<Col, Vec<[u32; 3]>> = HashMap::new();
    let want: Vec<[u32; 3]> = (0..got.len())
        .map(|i| {
            let [x, z] = cell(i);
            let b = (x.div_euclid(n), z.div_euclid(n));
            let block = blocks.entry(b).or_insert_with(|| world::tint::biome_area(&real, [b.0 * n * 32, b.1 * n * 32], 32, n as usize, n as usize).unwrap());
            block[(z.rem_euclid(n) * n + x.rem_euclid(n)) as usize]
        })
        .collect();
    assert!(want.iter().collect::<BTreeSet<_>>().len() > 3, "前提：不止一种群系");
    let wrong: Vec<_> = (0..want.len()).filter(|&i| got[i] != want[i]).map(|i| (cell(i), got[i], want[i])).collect();
    assert!(wrong.is_empty(), "{} 个点不一样，头几个 {:x?}", wrong.len(), &wrong[..wrong.len().min(12)]);
}

// remote-far / 没有地形时照粗的画 / 小地图
#[test]
fn 小地图() {
    let mut r = Rig::new(flat(), saved(&[(1, 1), (9, 2)], 90), RADIUS + 2);
    r.settle();
    r.step();
    let terrain = r.st.store.terrain().clone();
    // 手里有的：就是那一列，连地下也是真的
    let held = r.s.clients[0].replica.chunk.column(1, 1).unwrap().clone();
    let shown = terrain.column(1, 1, 0).unwrap();
    assert!((0..256).all(|k| held.height.ys().all(|y| shown.get(k & 15, y, k >> 4) == held.get(k & 15, y, k >> 4))));
    // 眼前又改了
    let glass = id("glass");
    assert!(r.s.store.set_block(18, 100, 18, glass));
    r.wait("改动到了", |_| terrain.column(1, 1, 0).unwrap().top(2, 2) == (100, glass));
    assert!(r.st.store.touched.contains(&(1, 1)), "地图要重画这一列");
    // 没有的：照粗的堆
    let mut far = None;
    r.wait("粗的到了", |_| {
        far = terrain.column(9, 2, 0);
        far.is_some()
    });
    assert!((0..256).all(|k| far.as_ref().unwrap().top(k & 15, k >> 4) == (90, id("gold_block"))));
}

// remote-far / 没有地形时照粗的画 / 远处又改了
#[test]
fn 远处又改了() {
    let tower = (9, 2);
    let mut r = Rig::new(flat(), Default::default(), 16);
    r.levels = 4;
    r.like_single_from(3);
    r.wait("细的几级也做完", |r| r.lod.settled() && r.lod.idle());
    let bare = r.tiles.clone();
    r.wait("服务端加载好", |r| r.s.store.column(tower.0, tower.1).is_some());
    assert!(r.s.store.set_blocks(&house(tower, 100, id("gold_block"))));
    r.like_single_from(3);
    assert_ne!(r.tiles, bare, "前提：塔在远景里看得到");
    assert!(r.s.store.set_blocks(&house(tower, 100, AIR)));
    r.wait("变回原来的地面", |r| r.tiles == bare);
}

// remote-far / 没有地形时照粗的画 / 乱要
#[test]
fn 乱要() {
    use protocol::game::chunk::ServerboundLevelSketchWanted;
    use world::sketch::Piece;
    use world::wire::{SKETCH_ASK, decode_sketch, encode_ask};
    let mut r = Rig::new(flat(), Default::default(), RADIUS + 2);
    // 不开远景，自己什么也不要
    r.levels = 0;
    r.settle();
    let ask = |r: &Rig, list: &[Piece]| r.s.clients[0].connection.send(ServerboundLevelSketchWanted { pieces: encode_ask(list).into() }).unwrap();
    let good = Piece { tint: false, log: 4, x: 3, z: -2 };
    // 4 格一点的一块是 4 个区块宽
    let (away, edge) = (Piece { log: 2, x: 600, z: 0, ..good }, Piece { log: 2, x: -512, z: 0, ..good });
    for wrong in [Piece { log: 1, ..good }, Piece { log: 15, ..good }, Piece { tint: true, log: 3, ..good }, Piece { x: i32::MIN, ..good }] {
        ask(&r, &[good, wrong]);
    }
    ask(&r, &vec![good; SKETCH_ASK + 1]);
    ask(&r, &[away, edge]);
    // 一次要很多：两千块
    for z in 0..32 {
        ask(&r, &(0..SKETCH_ASK as i32).map(|x| Piece { log: 2, x, z, ..good }).collect::<Vec<_>>());
    }
    let names = r.s.clients[0].replica.chunk.names().unwrap().1.clone();
    let (mut got, mut last) = (Vec::new(), Instant::now());
    let start = last;
    // 排得下的都要来；别的测试占着后台时两包之间会隔很久，不能一停就算完
    while last.elapsed() < QUIET || got.len() < 512 {
        assert!(start.elapsed() < WAIT, "只来了 {} 块", got.len());
        r.s.tick();
        for body in std::mem::take(&mut r.s.clients[0].replica.chunk.sketches) {
            got.extend(decode_sketch(body.bytes(), &names).unwrap().into_iter().map(|p| p.0));
            last = Instant::now();
        }
        nap();
    }
    let has = [edge, away, good].map(|p| got.contains(&p));
    assert_eq!(has, [true, false, false], "太远的不给，带着不对的整包不理；来了 {} 块", got.len());
    assert!(got.len() <= 1200,"排队有上限，来了 {} 块", got.len());
    // 别的照常
    assert!(r.s.store.set_block(3, 80, 3, id("glass")));
    r.wait("改动照样到", |r| r.s.clients[0].replica.chunk.column(0, 0).unwrap().top(3, 3).0 == 80);
}

// ---------------- 看过的地方记得改动 ----------------

// remote-far / 看过的地方记得改动 / 整列和改动都记得
#[test]
fn 整列和改动都记得() {
    let mut r = Rig::new(flat(), saved(&[(0, 1)], 90), RADIUS + 2);
    r.share(Here::default());
    r.wait("地形换上了", |r| r.far.own());
    // 改得太多的发整列，别的发改动。走到新的地方再收一遍
    let (many, few, live) = ((9, 0), (9, 1), (8, -1));
    r.go((6, 0));
    r.settle();
    let glass = id("glass");
    let cells: Vec<([i32; 3], BlockId)> = (100..100 + (MAX_DELTA as i32 >> 8) + 2).flat_map(|y| house(many, y, glass)).collect();
    r.go((0, 0));
    r.settle();
    // 他走开以后改
    assert!(!view((0, 0), RADIUS).contains(many) && !view((0, 0), RADIUS).contains(few), "前提：他看不见");
    r.s.center = (6, 0);
    r.wait("服务端加载好", |r| [many, few].iter().all(|c| r.s.store.column(c.0, c.1).is_some()));
    assert!(r.s.store.set_blocks(&cells) && r.s.store.set_blocks(&house(few, 95, glass)));
    r.s.clients[0].replica.chunk.received.clear();
    r.go((6, 0));
    r.settle();
    let form = |r: &Rig, c: Col| r.s.clients[0].replica.chunk.received.iter().rev().find(|x| x.0 == c).map(|x| x.1);
    assert_eq!((form(&r, many), form(&r, few)), (Some(false), Some(true)), "前提：一列是整列，一列是改动");
    // 在他眼前又改几格：挖掉一些，也改改刚才那两列
    let holes: Vec<([i32; 3], BlockId)> = (0..40).map(|i| ([live.0 * 16 + i % 16, 60 - i / 16, live.1 * 16 + 3], AIR)).collect();
    assert!(r.s.store.set_blocks(&holes));
    assert!(r.s.store.set_block(many.0 * 16 + 2, 100, 2, AIR) && r.s.store.set_block(few.0 * 16 + 2, 95, 18, id("gold_block")));
    r.step();
    r.settle();
    // 上面改的时候他没看着，补发过；从这里起只靠他自己记的
    r.s.clients[0].replica.chunk.received_far.clear();
    r.go((-6, 0));
    r.settle();
    r.steps(100);
    for c in [(0, 1), many, few, live] {
        assert!(r.knows(c), "{c:?} 的改动记得不对");
        assert!(!r.sent_far(c), "{c:?} 不该再补发");
    }
}

// remote-far / 看过的地方记得改动 / 没生成完就走远了
#[test]
fn 没生成完就走远了() {
    let gate: Arc<RwLock<()>> = Arc::default();
    let plain = || varied(Default::default(), Default::default());
    let mut r = Rig::new(plain(), saved(&[(1, 1)], 60), RADIUS + 2);
    // 他的地形直接给，问气候时会停住；服务器给没给种子只看发没发过
    r.levels = 0;
    r.s.clients[0].replica.generator.set(Arc::new(varied(Default::default(), gate.clone())));
    r.s.server.chunks.offer = Some(Offer::new(Recipe::new(SEED, &flat(), Here::default()).unwrap()));
    r.s.server.players[0].seen.chunk.generates = true;
    let closed = gate.write().unwrap();
    let all = view((0, 0), RADIUS).columns().count();
    r.wait("都收到了", |r| r.s.clients[0].replica.chunk.making() == all);
    // 正在生成的时候又改了两格
    assert!(r.s.store.set_blocks(&[([18, 60, 18], AIR), ([-5, 50, 3], id("glass"))]));
    r.step();
    r.s.fence();
    r.step();
    assert_eq!(r.s.clients[0].replica.chunk.making(), all, "前提：一列也没生成完");
    r.go((14, 0));
    // 撤掉的包到了，又过了几遍补发
    r.steps(100);
    r.s.fence();
    assert_eq!(r.s.clients[0].replica.chunk.columns().count(), 0, "前提：一列也没生成完");
    drop(closed);
    r.settle();
    assert!(r.knows((1, 1)) && r.knows((-1, 0)));
    assert!(!r.sent_far((1, 1)) && !r.sent_far((-1, 0)), "他已经知道，不该再补发");
}

// ---------------- 没看过的由服务器补发 ----------------

// remote-far / 没看过的由服务器补发 / 远处早就有的房子
#[test]
fn 远处早就有的房子() {
    // 一处在远景里，一处只在地图上，一处太远
    let (near, map, out) = ((9, 2), (-25, 3), (0, 40));
    let mut r = Rig::new(flat(), saved(&[near, map, out], 90), RADIUS + 2);
    r.share(Here::default());
    r.like_single();
    r.wait("地图上的也知道了", |r| r.st.edits().contains_key(&map));
    assert!(r.knows(near) && r.knows(map));
    // 再挑几遍也没有
    r.steps(100);
    assert!(!r.st.edits().contains_key(&out), "太远的不该发");
    let mut got = r.s.clients[0].replica.chunk.received_far.clone();
    got.sort_unstable();
    assert_eq!(got, [map, near], "每列只发一次");
}

// remote-far / 没看过的由服务器补发 / 走远以后别人又改了
#[test]
fn 走远以后别人又改了() {
    let mut r = Rig::new(flat(), saved(&[(0, 0)], 90), 16);
    r.share(Here::default());
    r.wait("地形换上了", |r| r.far.own());
    r.settle();
    r.go((10, 0));
    r.settle();
    r.like_single();
    assert!(r.knows((0, 0)) && !r.sent_far((0, 0)), "前提：走开的时候他是知道的");
    assert!(r.s.store.set_blocks(&house((0, 0), 110, id("glass"))), "前提：改得了");
    r.like_single();
    assert!(r.knows((0, 0)));
}

// remote-far / 没看过的由服务器补发 / 改回原样
#[test]
fn 改回原样() {
    let tower = (9, 2);
    let mut r = Rig::new(flat(), Default::default(), 16);
    r.share(Here::default());
    let bare = r.single();
    r.wait("服务端加载好", |r| r.s.store.column(tower.0, tower.1).is_some());
    assert!(r.s.store.set_blocks(&house(tower, 100, id("gold_block"))));
    r.like_single();
    assert_ne!(r.single(), bare, "前提：塔在远景里看得到");
    assert!(r.s.store.set_blocks(&house(tower, 100, AIR)));
    assert!(r.s.store.edits()[&tower].is_empty(), "前提：服务端当作没改过");
    r.wait("变回原来的地面", |r| bare.iter().all(|(k, faces)| r.tiles.get(k) == Some(faces)));
    assert!(r.knows(tower));
}
