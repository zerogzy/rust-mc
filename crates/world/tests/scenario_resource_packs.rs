//! 场景测试：开着世界换掉方块外观（openspec 变更 texture-packs-out，specs/resource-packs/spec.md「当场换上」，design.md D3、D4）。
//!
//! 单独成一个程序：换的是全局的外观表，换的时候别的网格测试的结果会变。所以这里也只有一个测试。
//! 外观不读 jar：在纯色后备上把材质编号整体挪一位，编号没跟上的网格一比就露出来。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::lod::{LodEvent, LodStreamer};
use world::mesh::BUCKETS;
use world::mesher::Event;
use world::stream::Streamer;
use world::swap::PerLook;
use world::terrain_gen::Terrain;
use world::visual::{self, Look, Material, Visuals};

const WAIT: Duration = Duration::from_secs(60);
const STILL: (f64, f64) = (0.0, 0.0);

/// 渲染端手里的网格：(级, 位置) → (面, 各桶的数)。
type Meshes = BTreeMap<[i32; 4], (Vec<u64>, [u32; BUCKETS])>;

struct Side {
    near: Streamer,
    far: LodStreamer,
    gpu: Meshes,
}

impl Side {
    fn new(pools: &Arc<jobs::Pools>, view: i32) -> Self {
        let t = Arc::new(Terrain::flat());
        Self { near: Streamer::new(t.clone(), view, pools.clone()), far: LodStreamer::new(t, 48.0, 2, pools.clone()), gpu: Meshes::new() }
    }

    fn step(&mut self) {
        self.near.update((0, 0), STILL);
        for e in self.near.mesh.events.drain(..).chain(self.near.mesh.urgent.drain(..)) {
            match e {
                Event::Mesh(m) => drop(self.gpu.insert([0, m.pos[0], m.pos[1], m.pos[2]], (m.faces, m.counts))),
                Event::Remove(p) => drop(self.gpu.remove(&[0, p[0], p[1], p[2]])),
                Event::Unload(c, _) => panic!("中心没动，却收到 {c:?} 的 Unload"),
                Event::Ready(c) => self.far.near_ready(c[0], c[1]),
                Event::Light(..) => {}
            }
        }
        self.far.update((8.0, 8.0), STILL);
        for e in self.far.events.drain(..) {
            match e {
                LodEvent::Mesh(m) => drop(self.gpu.insert([m.level as i32, m.mesh.pos[0], m.mesh.pos[1], m.mesh.pos[2]], (m.mesh.faces, m.mesh.counts))),
                LodEvent::Remove(k) => drop(self.gpu.remove(&k)),
            }
        }
        self.far.landed(|_| true);
        std::thread::sleep(Duration::from_millis(2));
    }

    fn settle(&mut self) {
        let start = Instant::now();
        let mut quiet = 0;
        while quiet < 100 {
            let before = self.gpu.len();
            self.step();
            quiet = if self.near.settled() && self.far.settled() && self.gpu.len() == before { quiet + 1 } else { 0 };
            assert!(start.elapsed() < WAIT, "等网格做完，超时");
        }
    }

    /// 停下派活，等在途的收完。
    fn stop(&mut self) {
        (self.near.mesh.hold, self.far.hold) = (true, true);
        let start = Instant::now();
        while !(self.near.mesh.idle() && self.far.idle()) {
            self.step();
            assert!(start.elapsed() < WAIT, "停下以后在途的一直收不完");
        }
    }

    /// 换上 `v`，网格从头做。
    fn put_on(&mut self, v: Visuals) {
        visual::replace(v);
        self.near.mesh.restart();
        self.far.restart();
        self.gpu.clear();
    }
}

/// 后备外观，方块的材质编号都往后挪一位。
fn shifted() -> Visuals {
    let mut v = visual::fallback();
    let first = v.fluids.len() * 2;
    v.materials.insert(first, Material { base: 0, overlay: 0, flags: 0, tint: [1.0, 0.0, 0.0] });
    for l in &mut v.looks {
        if let Look::Cube(c) = l {
            c.list.iter_mut().for_each(|(_, m)| m.iter_mut().for_each(|i| *i += 1));
        }
    }
    v.far_water += 1;
    v
}

fn same(a: &Meshes, b: &Meshes, what: &str) {
    let (ka, kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
    assert_eq!(ka, kb, "{what}：区段不一样");
    let odd: Vec<_> = a.iter().filter(|(k, m)| b[*k] != **m).map(|(k, _)| k).collect();
    assert!(odd.is_empty(), "{what}：{} 个区段里有 {} 个的面不一样，比如 {:?}", a.len(), odd.len(), odd[0]);
}

// 场景：开着世界换包再换回来（网格这一半；贴图和图标看视图 packs:swap）
#[test]
fn swap_looks_and_back_remeshes_everything() {
    static FIRST: PerLook<usize> = PerLook::new(|| visual::visuals().materials.len());
    let pools = Arc::new(jobs::build_pools(&jobs::topology()));
    visual::set(visual::fallback());
    let count = visual::visuals().materials.len();
    let mut s = Side::new(&pools, 4);
    s.settle();
    let old = s.gpu.clone();
    let mut wide = Side::new(&pools, 12);
    wide.settle();
    assert!(old.keys().any(|k| k[0] == 0) && old.keys().any(|k| k[0] > 0), "前提：近景、远景都有网格");
    assert_eq!(*FIRST.get(), count);

    s.stop();
    s.put_on(shifted());
    assert_eq!(*FIRST.get(), count + 1, "照外观算的缓存没有跟着重算");
    s.settle();
    let mut fresh = Side::new(&pools, 4);
    fresh.settle();
    assert_ne!(s.gpu, old, "前提：两份外观做出来的网格不一样");
    same(&s.gpu, &fresh.gpu, "换上以后和一开始就用新外观的比");

    // 加载到一半时换：在途的先收完，停着的时候不派新的。视距大，一次派不完
    let mut half = Side::new(&pools, 12);
    let start = Instant::now();
    let made = |s: &Side| (-12..=12).flat_map(|z| (-12..=12).map(move |x| (x, z))).find(|&(x, z)| s.near.mesh.meshed(x, z));
    let (x, z) = loop {
        half.step();
        if let Some(at) = made(&half) {
            break at;
        }
        assert!(start.elapsed() < WAIT, "等第一列的网格，超时");
    };
    assert!(!half.near.settled(), "前提：做好一列时还没加载完");
    // 造出一定能派的网格：做好的这一列说要重做，它周围 8 列也都在。不能只等列加载到：
    // 列来得慢时，能做的可能刚好都做完、收回来了，这时确实没有在途的
    half.near.mesh.remesh();
    assert!((-1..=1).all(|dx| (-1..=1).all(|dz| half.near.mesh.column(x + dx, z + dz).is_some())), "前提：({x}, {z}) 能重做");
    // 结果只在 update 里收，收完才派，所以刚派完活时一定有在途的：这时说"收完了"，换包就会把旧编号的网格留下来
    half.near.update((0, 0), STILL);
    assert!(!half.near.mesh.idle(), "刚派了活，却说没有在途的");
    half.stop();
    s.stop();
    assert!(!half.near.settled(), "前提：换的时候还没加载完");
    s.put_on(visual::fallback());
    half.near.mesh.restart();
    half.far.restart();
    half.gpu.clear();
    assert_eq!(*FIRST.get(), count);
    s.settle();
    half.settle();
    same(&s.gpu, &old, "换回来以后和没换过时比");
    same(&half.gpu, &wide.gpu, "加载到一半时换的");
}
