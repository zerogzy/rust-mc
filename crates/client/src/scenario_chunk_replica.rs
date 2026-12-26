//! 场景测试：单人的画面只读副本递来的区块（openspec 变更 chunk-replica，`specs/chunk-replica/spec.md`，一个场景一个测试，
//! 另有几条没有单独写成场景的要求）。
//!
//! `App` 要窗口，这里照它一帧里的次序自己走（[`Solo::frame`]）：玩法改完方块递一次，数据那一半收完列再递一次，然后光照和
//! 网格。地形、网络上的那一端用 `scenario_chunk_sync` 的，不读本机文件。

use crate::WorldView;
use crate::replica::{Local, Replica};
use crate::scenario_chunk_sync::{Col, DRAW, Meshes, POOLS, QUIET, STILL, Stage, WAIT, collect, id, nap, refused, surface, varied, view};
use glam::{DVec3, IVec3};
use net::Scheme;
use protocol::game::chunk::{ChunkBody, ClientboundLevelChanges};
use sim::Blocks;
use sim::collide::{BlockHit, pick_block};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Instant;
use world::chunks::{Change, Columns};
use world::lights::{Lights, in_light_window};
use world::mesh::{Neighborhood, mesh_section_of};
use world::mesher::{Event, Mesher};
use world::stream::Streamer;
use world::{AIR, BlockId, Column, LevelHeight};

/// 单人的一套，接法和 `App` 一样。
struct Solo {
    local: Local,
    replica: Replica,
    st: Streamer,
    center: Col,
    /// 渲染端手里的网格。
    drawn: Meshes,
    /// 哪些线程来问过气候、放过矿：编一列两样都要做。
    threads: Arc<Mutex<Vec<ThreadId>>>,
}

impl Solo {
    fn new(draw: i32) -> Self {
        let threads: Arc<Mutex<Vec<ThreadId>>> = Arc::default();
        let mut st = Streamer::new(Arc::new(varied(threads.clone(), Arc::default())), draw, POOLS.clone());
        st.wired = true;
        let local = Local::new(protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME)).unwrap();
        assert!(local.server.players[0].connection.is_memory_connection(), "前提：单人走的是内存连接");
        Self { local, replica: Replica::default(), st, center: (0, 0), drawn: Default::default(), threads }
    }

    /// `App::deliver_chunks`。
    fn deliver(&mut self) {
        let changes = self.local.chunks(&mut self.st.store, &mut self.replica);
        self.st.receive(changes);
        assert!(self.replica.chunk.fault.is_none(), "{:?}", self.replica.chunk.fault);
    }

    /// 一帧里数据那一半收完列为止。
    fn data(&mut self) {
        self.deliver();
        self.st.update_data(self.center, STILL);
    }

    /// 一帧里剩下的。返回渲染端有没有收到网格。
    fn rest(&mut self) -> bool {
        self.deliver();
        self.st.update_view(self.center, STILL);
        collect(&mut self.st.mesh, &mut self.drawn)
    }

    /// 走一帧。这一帧里玩法改的方块在调它之前改。
    fn frame(&mut self) -> bool {
        self.data();
        self.rest()
    }

    /// 走帧到网格和光照都做完、交完。
    fn settle(&mut self) {
        let (start, mut last) = (Instant::now(), Instant::now());
        loop {
            if self.frame() {
                last = Instant::now();
            }
            let done = self.st.settled() && self.st.lights.settled(&self.st.store);
            if done && last.elapsed() > QUIET {
                return;
            }
            assert!(start.elapsed() < WAIT, "单人的网格和光照一直做不完");
            nap();
        }
    }

    fn set(&mut self, [x, y, z]: [i32; 3], to: BlockId) {
        assert!(self.st.set_block(x, y, z, to), "前提：真的改了");
    }

    /// 服务端有数据的列。
    fn columns(&self) -> BTreeMap<Col, Arc<Column>> {
        self.st.store.columns().map(|(c, col)| (c, col.clone())).collect()
    }

    fn replica_block(&self, p: [i32; 3]) -> Option<BlockId> {
        block(&self.replica.chunk, p)
    }

    /// 副本里恰好是服务端有数据的列，网格手里也有，三边都是同一个 `Arc`。
    fn identical(&self, when: &str) {
        let real = self.columns();
        let got: BTreeSet<Col> = self.replica.chunk.columns().collect();
        assert_eq!(got, real.keys().copied().collect::<BTreeSet<_>>(), "{when}：副本里的列");
        for (c, col) in &real {
            assert!(Arc::ptr_eq(col, &self.replica.chunk.column(c.0, c.1).unwrap()), "{when}：副本的 {c:?} 是另一份");
            let mesh = self.st.mesh.column(c.0, c.1).unwrap_or_else(|| panic!("{when}：网格没有 {c:?}"));
            assert!(Arc::ptr_eq(col, &mesh), "{when}：网格的 {c:?} 是另一份");
        }
    }

    /// 照服务端现在的方块，这个区段的网格该是什么样（离中心 9 列以内，带近处细节）。
    fn expected(&self, [cx, sy, cz]: [i32; 3]) -> Option<Mesh> {
        let row = |dz: i32| [-1, 0, 1].map(|dx| self.st.store.column(cx + dx, cz + dz).expect("前提：周围的列都在"));
        let m = mesh_section_of(&Neighborhood([row(-1), row(0), row(1)]), cx, sy, cz, true)?;
        Some((m.faces, m.counts, m.translucent))
    }

    /// 渲染端手里这一格所在区段的网格正是服务端现在的方块做出来的。
    fn assert_drawn(&self, p: [i32; 3], when: &str) {
        let s = section(p);
        assert!(self.drawn.get(&s) == self.expected(s).as_ref(), "{when}：{p:?} 所在的区段 {s:?} 的网格不是最新的");
    }
}

/// [`Meshes`] 里的一项。
type Mesh = (Vec<u64>, [u32; world::mesh::BUCKETS], Vec<(u64, [f32; 3])>);

/// 视距 [`DRAW`]、站在 (0, 0) 时数据那一半加载的列：多两圈给网格和光照当邻居。
fn loaded() -> BTreeSet<Col> {
    let r = DRAW + 2;
    (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).filter(|c| c.0 * c.0 + c.1 * c.1 <= r * r).collect()
}

fn section(p: [i32; 3]) -> [i32; 3] {
    p.map(|v| v >> 4)
}

fn block(from: &impl Columns, [x, y, z]: [i32; 3]) -> Option<BlockId> {
    Some(from.column(x >> 4, z >> 4)?.get((x & 15) as usize, y, (z & 15) as usize))
}

/// 从 (x, 60, z) 往下看，准星选中什么。
fn aim(w: &impl Blocks, x: i32, z: i32, dir: DVec3) -> Option<BlockHit> {
    pick_block(w, DVec3::new(x as f64 + 0.5, 60.0, z as f64 + 0.5), dir, 80.0)
}

// ---------------- 单人的区块经内存连接当场送到 ----------------

// chunk-replica / 单人的区块经内存连接当场送到 / 同一份数据
#[test]
fn 同一份数据() {
    let mut s = Solo::new(DRAW);
    s.settle();
    assert!(s.columns().len() > 81, "前提：加载了一片");
    s.identical("加载完");
    // 编一列要在后台问气候、放矿，都会记下来
    assert_eq!(s.threads.lock().unwrap().len(), 0, "有列编码过");
    assert_eq!(s.local.server.chunks.encoded, 0, "有列编码过");

    // 改了以后（含挖到埋着矿的地底，邻居也跟着变）还是同一份
    let shaft: Vec<_> = (-20..=30).map(|y| ([-1, y, -1], AIR)).collect();
    assert!(s.st.set_blocks(&shaft), "前提：真的改了");
    s.frame();
    s.identical("改了以后");
    s.settle();
    s.identical("改完又走了一阵");
    assert_eq!(s.local.server.chunks.encoded, 0, "改方块以后有列编码过");
}

// chunk-replica / 单人的区块经内存连接当场送到 / 改方块同一帧送到
#[test]
fn 改方块同一帧送到() {
    // 视距 9：东边第 9 列画得到，又在光照窗口外面，网格不用扣着等光照，这一帧就该到渲染端手里
    let mut s = Solo::new(9);
    s.settle();
    let gold = id("gold_block");

    let far = [9 * 16 + 5, 50, 6];
    assert!((8..=10).all(|x| !in_light_window(s.center, (x, 0))), "前提：周围的列都在光照窗口外面");
    let before = s.drawn.get(&section(far)).cloned();
    s.set(far, gold);
    assert!(s.expected(section(far)) != before, "前提：改了以后网格不一样");
    s.frame();
    assert_eq!(s.replica_block(far), Some(gold), "副本里这一格");
    s.assert_drawn(far, "远处，同一帧");

    // 近处：网格在这一帧里做好，扣着等光照。之后只让网格那一半往前走，不再递任何东西，也不许整列重做
    let near = [5, 50, 6];
    s.set(near, gold);
    s.frame();
    assert_eq!(s.replica_block(near), Some(gold), "副本里这一格");
    let start = Instant::now();
    while s.drawn.get(&section(near)) != s.expected(section(near)).as_ref() {
        assert!(start.elapsed() < WAIT, "近处的网格没有在那一帧里重建");
        s.st.mesh.update(s.center, STILL);
        assert!(!s.st.mesh.events.iter().any(|e| matches!(e, Event::Ready([0, 0]))), "近处的网格是事后整列重做的，不是那一帧里重建的");
        collect(&mut s.st.mesh, &mut s.drawn);
        nap();
    }
}

// chunk-replica / 单人的区块经内存连接当场送到（没有单独的场景：第一次递的时候，之前的变化已经被别人取走）
#[test]
fn 之前的变化被取走了() {
    let mut s = Solo::new(DRAW);
    let all = loaded();
    let start = Instant::now();
    while s.columns().len() < all.len() {
        assert!(start.elapsed() < WAIT, "等不到世界加载好");
        s.st.update_data(s.center, STILL);
        s.st.store.out.clear();
        nap();
    }
    let (p, q, glass) = ([5, 50, 5], [6, 50, 5], id("glass"));
    s.set(p, glass);
    s.st.store.out.clear();
    assert_eq!(s.replica.chunk.columns().count(), 0, "前提：还没递过");

    s.deliver();
    assert_eq!(s.replica.chunk.columns().collect::<BTreeSet<_>>(), all, "副本要拿到全部列");
    assert_eq!(s.replica_block(p), Some(glass), "取走的改动也要在里面");
    s.identical("第一次递完");

    // 之后照常
    s.set(q, glass);
    s.settle();
    s.identical("接着改");
    s.assert_drawn(q, "接着改");
}

// chunk-replica / 单人的区块经内存连接当场送到（没有单独的场景：这个包只走内存连接，网络上收到要断开）
#[test]
fn 网络上收到就断开() {
    let why = refused(|to, s| {
        let list = vec![Change::Load((0, 0), s.store.column(0, 0).unwrap())];
        to.send(ClientboundLevelChanges { changes: ChunkBody::local(Arc::new(list), |_| Vec::new()) }).unwrap();
    });
    assert!(why.contains("level_changes"), "原因里要写明是这个包：{why}");
    // 对面自己编了些字节
    let why = refused(|to, _| {
        to.send(ClientboundLevelChanges { changes: ChunkBody::received(vec![1, 2, 3].into()) }).unwrap();
    });
    assert!(why.contains("level_changes"), "原因里要写明是这个包：{why}");
}

// chunk-replica / 单人的区块经内存连接当场送到（没有单独的场景：一帧里连改同一格两次，留下的是最后一次的）
#[test]
fn 一帧里连改同一格两次() {
    let mut s = Solo::new(DRAW);
    s.settle();
    let (torch, glass) = (id("torch"), id("glass"));
    let p = [5, 55, 6];
    // 第一次、第二次改成什么，改完这一格的方块光
    for (a, b, light) in [(torch, glass, 0), (AIR, torch, 14), (glass, AIR, 0)] {
        // 两次之间递过一次，和没递过的
        for between in [true, false] {
            let when = format!("{a:?} 再 {b:?}，中间递过 {between}");
            s.set(p, a);
            if between {
                s.deliver();
                assert_eq!(s.replica_block(p), Some(a), "{when}：第一次的也递到了");
            }
            s.set(p, b);
            s.frame();
            assert_eq!(s.replica_block(p), Some(b), "{when}：副本");
            assert_eq!(WorldView(&s.st).block(p[0], p[1], p[2]), b, "{when}：画面用的方块");
            s.settle();
            s.identical(&when);
            s.assert_drawn(p, &when);
            assert_eq!(s.st.mesh.light_at(p[0], p[1], p[2]).1, light, "{when}：方块光");
        }
    }
}

// chunk-replica / 单人的区块经内存连接当场送到（没有单独的场景：挪走以后列卸了，副本和网格都没有这一列；强制加载的留着）
#[test]
fn 挪走后列卸了() {
    let mut s = Solo::new(DRAW);
    s.st.set_forced(HashSet::from([(0, 0)]));
    s.settle();
    let old = s.columns();
    assert!(old.contains_key(&(1, 0)) && s.drawn.keys().any(|p| (p[0], p[2]) == (1, 0)), "前提：原来有，也画着");
    let gone = |s: &Solo, c: Col| {
        assert!(s.st.store.column(c.0, c.1).is_none(), "前提：服务端卸了 {c:?}");
        assert!(s.replica.chunk.column(c.0, c.1).is_none(), "副本还留着 {c:?}");
        assert!(!s.st.mesh.has_column(c.0, c.1), "网格还留着 {c:?}");
        assert!(!WorldView(&s.st).column_loaded(c.0 * 16, c.1 * 16), "画面还当 {c:?} 加载着");
        assert!(!s.drawn.keys().any(|p| (p[0], p[2]) == c), "渲染端还留着 {c:?} 的网格");
    };

    s.center = (40, 0);
    s.frame();
    old.keys().filter(|c| **c != (0, 0)).for_each(|c| gone(&s, *c));
    s.identical("刚挪走");
    s.settle();
    s.identical("新地方加载完");
    assert!(s.replica.chunk.column(0, 0).is_some(), "强制加载的列要留在副本里");

    s.st.set_forced(HashSet::new());
    s.frame();
    gone(&s, (0, 0));
}

// ---------------- 画面只读副本 ----------------

/// 只有网络连接的客户端：副本、光照、网格直接接起来，没有 `ChunkStore`，也没有地形（design.md D3）。
struct Remote {
    /// 服务端和连接。画面这一边只碰 `clients[0]`。
    s: Stage,
    /// 光照和网格，收到第一列才知道世界多高。
    view: Option<(Lights, Mesher)>,
    drawn: Meshes,
}

/// 画面用的世界，照 `WorldView` 只读网格手里的那份。
struct Seen<'a>(&'a Mesher, LevelHeight);

impl Blocks for Seen<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if self.1.contains(y) { self.0.block(x, y, z).unwrap_or(AIR) } else { AIR }
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.has_column(x >> 4, z >> 4)
    }

    fn height(&self) -> LevelHeight {
        self.1
    }
}

impl Remote {
    fn settle(&mut self) {
        self.s.finish();
        let (start, mut last) = (Instant::now(), Instant::now());
        loop {
            self.s.tick();
            let log = std::mem::take(&mut self.s.clients[0].log);
            if self.view.is_none()
                && let Some(Change::Load(_, col)) = log.first()
            {
                self.view = Some((Lights::new(col.height, POOLS.clone()), Mesher::new(col.height, DRAW, POOLS.clone())));
            }
            let (lights, mesh) = self.view.as_mut().expect("前提：副本已经收到列");
            for change in log {
                mesh.apply(change.clone());
                lights.apply(&change, mesh);
            }
            lights.update((0, 0), mesh);
            lights.out.drain(..).for_each(|lit| mesh.light(lit));
            mesh.update((0, 0), STILL);
            if collect(mesh, &mut self.drawn) {
                last = Instant::now();
            }
            if mesh.settled() && lights.settled(mesh) && last.elapsed() > QUIET {
                return;
            }
            assert!(start.elapsed() < WAIT, "网络上的客户端的网格和光照一直做不完");
            nap();
        }
    }

    fn same(&self, solo: &Solo, when: &str) {
        self.s.same(0);
        let (a, b) = (&solo.drawn, &self.drawn);
        assert_eq!(b.keys().collect::<Vec<_>>(), a.keys().collect::<Vec<_>>(), "{when}：有网格的区段");
        for (p, m) in a {
            assert!(b[p] == *m, "{when}：区段 {p:?} 的网格不一样，单人 {} 个面，网络 {} 个面", m.0.len(), b[p].0.len());
        }
        let (_, mesh) = self.view.as_ref().unwrap();
        // 画得到的列。不用 `View::columns`：它比视距多一圈，单人在那一圈的邻居没有全加载
        for (cx, cz) in loaded().into_iter().filter(|c| c.0 * c.0 + c.1 * c.1 <= DRAW * DRAW) {
            let a = solo.st.mesh.column_light(cx, cz).expect("单人的这一列没有光照");
            let b = mesh.column_light(cx, cz).unwrap_or_else(|| panic!("{when}：网络的 ({cx}, {cz}) 没有光照"));
            for (y, k) in solo.st.height().ys().flat_map(|y| (0..256).map(move |k| (y, k))) {
                let (x, z) = (k & 15, k >> 4);
                assert_eq!(b.get(x, y, z), a.get(x, y, z), "{when}：列 ({cx}, {cz}) 的 ({x}, {y}, {z}) 的光照");
            }
        }
        let (a, b) = (WorldView(&solo.st), Seen(mesh, solo.st.height()));
        for (x, z) in (-60..60).step_by(7).flat_map(|x| (-60..60).step_by(7).map(move |z| (x, z))) {
            for dir in [DVec3::NEG_Y, DVec3::new(0.3, -1.0, 0.2), DVec3::new(-0.5, -1.0, 0.4)] {
                let hit = aim(&b, x, z, dir);
                assert!(hit.is_some(), "{when}：({x}, {z}) 往 {dir} 看，准星没选中地面");
                assert_eq!(hit, aim(&a, x, z, dir), "{when}：({x}, {z}) 往 {dir} 看，和单人选中的不同");
            }
        }
    }
}

// chunk-replica / 画面只读副本 / 没有服务端也画得出来
#[test]
fn 没有服务端也画得出来() {
    let mut solo = Solo::new(DRAW);
    let mut s = Stage::new(9);
    let v = view((0, 0), 8);
    s.load(v.columns());
    s.views.insert("A".into(), v);
    s.join("A", Scheme::Quic);
    let mut r = Remote { s, view: None, drawn: Default::default() };
    solo.settle();
    r.settle();
    assert!(r.drawn.len() > 81, "前提：每一列都有网格");
    r.same(&solo, "刚加载好");
    // 准星选中的真的是地面，不只是两边一样
    let (_, mesh) = r.view.as_ref().unwrap();
    let ground = (0..40).map(|x| (x, 3)).find(|&(x, z)| mesh.block(x, 30, z) == Some(AIR)).expect("前提：有一格上面没有火把");
    let hit = aim(&Seen(mesh, solo.st.height()), ground.0, ground.1, DVec3::NEG_Y).unwrap();
    assert_eq!((hit.pos, hit.normal), (IVec3::new(ground.0, surface(ground.0, ground.1), ground.1), IVec3::Y));

    let mut edits: Vec<_> = (-20..=30).map(|y| ([-1, y, -1], AIR)).collect();
    edits.extend([([15, 40, 0], id("torch")), ([16, 40, 0], id("glass"))]);
    assert!(solo.st.set_blocks(&edits) && r.s.store.set_blocks(&edits), "前提：真的改了");
    solo.settle();
    r.settle();
    assert!(solo.st.mesh.light_at(15, 40, 0).1 > 10, "前提：放的火把发光");
    r.same(&solo, "改了几格以后");
}

// chunk-replica / 画面只读副本 / 没递过去就看不到
#[test]
fn 没递过去就看不到() {
    let mut s = Solo::new(DRAW);
    // 整列也一样：服务端有了，没递之前画面当它没加载
    let start = Instant::now();
    while s.columns().is_empty() {
        assert!(start.elapsed() < WAIT, "等不到第一列");
        s.st.update_data(s.center, STILL);
        nap();
    }
    let first = s.columns();
    for c in first.keys() {
        assert!(!WorldView(&s.st).column_loaded(c.0 * 16, c.1 * 16), "{c:?} 还没递，画面已经看到了");
        assert_eq!(WorldView(&s.st).block(c.0 * 16, 0, c.1 * 16), AIR, "{c:?} 还没递，画面已经读到方块");
    }
    s.deliver();
    for c in first.keys() {
        assert!(WorldView(&s.st).column_loaded(c.0 * 16, c.1 * 16), "{c:?} 递过去了，画面看不到");
        assert_ne!(WorldView(&s.st).block(c.0 * 16, 0, c.1 * 16), AIR, "{c:?} 递过去了，画面读不到方块");
    }

    s.settle();
    let (p, gold) = ([5, 50, 6], id("gold_block"));
    let look = |s: &Solo| (WorldView(&s.st).block(p[0], p[1], p[2]), aim(&WorldView(&s.st), p[0], p[2], DVec3::NEG_Y).unwrap().pos.y);
    let before = look(&s);
    assert!(before.0 == AIR && before.1 < p[1], "前提：这一格原来是空的");
    s.set(p, gold);
    assert_eq!(s.st.store.block(p[0], p[1], p[2]), Some(gold), "前提：服务端已经是新的");
    assert_eq!(look(&s), before, "还没递，画面读到了新的");
    s.deliver();
    assert_eq!(look(&s), (gold, p[1]), "递过去了，画面读到的还是旧的");
}

// ---------------- 单人的光照只算一遍 ----------------

// chunk-replica / 单人的光照只算一遍 / 同一个 Arc
#[test]
fn 光照是同一个_arc() {
    let mut s = Solo::new(DRAW);
    let same = |s: &Solo, when: &str| {
        let server = s.st.lights.column(0, 0).unwrap_or_else(|| panic!("{when}：服务端没有 (0, 0) 的光照"));
        let client = s.st.mesh.column_light(0, 0).unwrap_or_else(|| panic!("{when}：客户端没有 (0, 0) 的光照"));
        assert!(Arc::ptr_eq(&server, &client), "{when}：客户端的光照是另一份");
        server
    };
    s.settle();
    let before = same(&s, "加载完");
    s.set([5, 50, 6], id("torch"));
    s.settle();
    assert!(!Arc::ptr_eq(&before, &same(&s, "放了火把")), "前提：光照重算过");
    assert_eq!(s.st.mesh.light_at(5, 50, 6).1, 14, "放了火把，客户端的光照要是新的");
}

// ---------------- 单人的加载不变慢 ----------------

// chunk-replica / 单人的加载不变慢 / 一帧都不晚
#[test]
fn 一帧都不晚() {
    let mut s = Solo::new(DRAW);
    let kinds = [id("glass"), id("torch")];
    let all = loaded().len();
    let (start, mut frames, mut edited, mut t) = (Instant::now(), 0, 0, 0);
    loop {
        // 边加载边改：这一格的改动也要这一帧就到
        let edit = ([5, 50, 6], kinds[t % 2]);
        let hit = s.st.set_block(edit.0[0], edit.0[1], edit.0[2], edit.1);
        s.data();
        let fresh: Vec<Col> = s.columns().into_keys().filter(|c| !s.st.mesh.has_column(c.0, c.1)).collect();
        s.rest();
        for c in &fresh {
            assert!(s.st.mesh.has_column(c.0, c.1), "第 {t} 帧得到的 {c:?}，这一帧里网格还没有");
        }
        s.identical(&format!("第 {t} 帧"));
        if hit {
            edited += 1;
            assert_eq!(block(&s.st.mesh, edit.0), Some(edit.1), "第 {t} 帧改的，这一帧里网格还没有");
        }
        frames += !fresh.is_empty() as usize;
        t += 1;
        // 不等网格做完：每帧都改，在途的整列网格会一直作废重来
        if s.columns().len() == all {
            break;
        }
        assert!(start.elapsed() < WAIT, "一直加载不完");
        nap();
    }
    assert!(frames > 0 && edited > 0, "前提：有 {frames} 帧得到了列，{edited} 帧改到了方块");
}
