//! 对照用：同一串操作（加载、改方块、藏方块、挪中心、改视距）走完以后，把留下来的东西各算一个哈希打出来。
//! 改区块流式加载的结构（streamer-split 这类）之前之后各跑一遍，逐行比；不断言具体的值。
//!
//! `cargo test -p world --test integration -- streamer_trace:: --nocapture`。超平坦哪里都能跑；本机有官方 jar 时再跑一遍原版地形
//! （带地物，挖下去会放矿）。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::generator::{GeneratorContext, Registry};
use world::stream::{Event, Streamer};
use world::terrain_gen::Terrain;
use world::{BlockId, id_of};

const SEED: i64 = 20261226;
const VIEW: i32 = 6;

/// FNV-1a。
#[derive(Clone, Copy)]
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    fn bytes(&mut self, b: &[u8]) {
        for &b in b {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100000001b3);
        }
    }
    fn i(&mut self, v: i64) {
        self.bytes(&v.to_le_bytes());
    }
}

#[derive(Default)]
struct Seen {
    /// 渲染端手里的网格：区段 → (面, 各桶的数, 半透明面)。
    meshes: BTreeMap<[i32; 3], u64>,
    lights: BTreeMap<[i32; 2], u64>,
    ready: BTreeSet<[i32; 2]>,
    tops: BTreeSet<(i32, i32, i32, BlockId)>,
    touched: BTreeSet<(i32, i32)>,
    changed: BTreeSet<[i32; 3]>,
    /// 最近一次收到东西是什么时候。
    last: Option<Instant>,
}

impl Seen {
    fn take(&mut self, s: &mut Streamer) {
        let events: Vec<Event> = s.mesh.events.drain(..).chain(s.mesh.urgent.drain(..)).collect();
        if !events.is_empty() {
            self.last = Some(Instant::now());
        }
        for e in events {
            match e {
                Event::Mesh(m) => {
                    let mut h = Hash::new();
                    m.faces.iter().for_each(|&f| h.i(f as i64));
                    m.counts.iter().for_each(|&c| h.i(c as i64));
                    let mut t: Vec<(u64, [u32; 3])> = m.translucent.iter().map(|(f, c)| (*f, c.map(f32::to_bits))).collect();
                    t.sort();
                    t.iter().for_each(|(f, c)| {
                        h.i(*f as i64);
                        c.iter().for_each(|&c| h.i(c as i64));
                    });
                    self.meshes.insert(m.pos, h.0);
                }
                Event::Remove(p) => {
                    self.meshes.remove(&p);
                }
                Event::Ready(c) => {
                    self.ready.insert(c);
                }
                Event::Unload(c, ys) => {
                    for y in ys {
                        self.meshes.remove(&[c[0], y, c[1]]);
                    }
                    self.ready.remove(&c);
                }
                Event::Light(c, l) => {
                    let mut h = Hash::new();
                    h.i(l.base as i64);
                    h.i(l.h as i64);
                    l.data.iter().for_each(|&v| h.i(v as i64));
                    self.lights.insert(c, h.0);
                }
            }
        }
        self.tops.extend(s.store.top_changes.drain(..));
        self.touched.extend(s.store.touched.drain());
        self.changed.extend(s.store.changed.drain());
    }
}

/// 一直转到网格全做完、之后 400 毫秒没有新东西出来。
fn settle(s: &mut Streamer, seen: &mut Seen, center: (i32, i32)) {
    let start = Instant::now();
    seen.last = Some(Instant::now());
    loop {
        s.update(center, (0.0, 0.0));
        seen.take(s);
        if s.settled() && seen.last.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(300), "5 分钟还没加载完");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn trace(name: &str, terrain: Terrain) {
    let pools = Arc::new(jobs::build_pools(&jobs::topology()));
    let mut s = Streamer::new(Arc::new(terrain), VIEW, pools);
    let mut seen = Seen::default();
    settle(&mut s, &mut seen, (0, 0));

    // 地面上挖、放；压着列的边；一口竖井挖到深处（放矿）；一次改一批。
    let ground = |s: &Streamer, x: i32, z: i32| s.roof(x, z) - 1;
    let (torch, glass, stone) = (id("torch"), id("glass"), id("stone"));
    let y = ground(&s, 3, 5);
    assert!(s.set_block(3, y, 5, world::AIR));
    assert!(s.set_block(3, y, 5, torch));
    s.update((0, 0), (0.0, 0.0));
    seen.take(&mut s);
    for (x, z) in [(15, 0), (16, 0), (15, 15), (16, 16), (-1, -1), (0, -1)] {
        let y = ground(&s, x, z);
        s.set_block(x, y, z, world::AIR);
        s.set_block(x, y + 3, z, glass);
    }
    settle(&mut s, &mut seen, (0, 0));
    let top = ground(&s, 40, 40);
    for d in 0..48 {
        s.set_block(40, top - d, 40, world::AIR);
        if d % 8 == 0 {
            s.update((0, 0), (0.0, 0.0));
            seen.take(&mut s);
        }
    }
    let batch: Vec<([i32; 3], BlockId)> = (0..5)
        .flat_map(|dx| (0..5).flat_map(move |dz| (0..4).map(move |dy| (dx, dy, dz))))
        .map(|(dx, dy, dz)| ([-20 + dx, ground(&s, -20, 30) - 14 + dy, 30 + dz], if (dx + dy + dz) % 3 == 0 { stone } else { world::AIR }))
        .collect();
    s.set_blocks(&batch);
    // 改回原样的不留在改动里
    let y = ground(&s, 7, 7);
    let was = s.block(7, y, 7).unwrap();
    s.set_block(7, y, 7, glass);
    s.set_block(7, y, 7, was);
    settle(&mut s, &mut seen, (0, 0));

    // 正在动的方块
    let y = ground(&s, 3, 5);
    s.hide([3, y, 5], true);
    s.hide([9, ground(&s, 9, 9), 9], true);
    settle(&mut s, &mut seen, (0, 0));
    s.hide([3, y, 5], false);
    settle(&mut s, &mut seen, (0, 0));

    // 挪中心、改视距
    settle(&mut s, &mut seen, (5, -3));
    s.set_block(5 * 16 + 8, ground(&s, 5 * 16 + 8, -3 * 16 + 8), -3 * 16 + 8, world::AIR);
    s.set_view(VIEW - 2);
    settle(&mut s, &mut seen, (5, -3));
    s.set_view(VIEW);
    settle(&mut s, &mut seen, (0, 0));

    let mut out: Vec<(&str, u64, usize)> = Vec::new();
    let mut h = Hash::new();
    let mut edits: Vec<((i32, i32), u32, BlockId)> = s.edits().iter().flat_map(|(c, e)| e.iter().map(|(&k, &id)| (*c, k, id))).collect();
    edits.sort();
    edits.iter().for_each(|&((x, z), k, id)| [x as i64, z as i64, k as i64, id as i64].iter().for_each(|&v| h.i(v)));
    out.push(("改动", h.0, edits.len()));
    let mut h = Hash::new();
    let mut dirty: Vec<(i32, i32)> = s.store.dirty_regions.iter().copied().collect();
    dirty.sort();
    dirty.iter().for_each(|&(x, z)| [x as i64, z as i64].iter().for_each(|&v| h.i(v)));
    out.push(("要存的区域", h.0, dirty.len()));
    let mut h = Hash::new();
    let mut n = 0;
    for cz in -12..=12 {
        for cx in -12..=12 {
            let g = s.store.generated.index_of((cx, cz)).is_some();
            h.i(g as i64);
            n += g as usize;
        }
    }
    out.push(("生成过的列", h.0, n));
    let mut h = Hash::new();
    let mut n = 0;
    for cz in -9..=9 {
        for cx in -9..=9 {
            let Some(c) = s.column(cx, cz) else {
                h.i(-1);
                continue;
            };
            n += 1;
            for sec in c.sections.iter() {
                match sec {
                    None => h.i(-2),
                    Some(b) => b.iter().for_each(|&id| h.i(id as i64)),
                }
            }
            h.i(s.growing(cx, cz) as i64);
            h.i((s.growing(cx, cz) >> 64) as i64);
            h.i(s.roof(cx * 16 + 5, cz * 16 + 9) as i64);
        }
    }
    out.push(("方块", h.0, n));
    let mut h = Hash::new();
    for z in (-140..140).step_by(7) {
        for x in (-140..140).step_by(5) {
            let top = s.roof(x, z);
            for y in [top - 20, top - 3, top - 1, top, top + 1, top + 4] {
                let (a, b) = s.light_at(x, y, z);
                h.i(a as i64);
                h.i(b as i64);
            }
        }
    }
    out.push(("查到的光照", h.0, 0));
    let mut lights = s.lights();
    lights.sort_by_key(|l| l.0);
    let mut h = Hash::new();
    for (c, l) in &lights {
        h.i(c[0] as i64);
        h.i(c[1] as i64);
        l.data.iter().for_each(|&v| h.i(v as i64));
    }
    out.push(("窗口里的光照", h.0, lights.len()));
    let fold = |m: &mut dyn Iterator<Item = (Vec<i64>, u64)>| {
        let mut h = Hash::new();
        for (k, v) in m {
            k.iter().for_each(|&k| h.i(k));
            h.i(v as i64);
        }
        h.0
    };
    out.push(("渲染端的网格", fold(&mut seen.meshes.iter().map(|(k, v)| (k.iter().map(|&k| k as i64).collect(), *v))), seen.meshes.len()));
    // 光照只看窗口里的：出了窗口的列，渲染端手里那份是它离开之前的，和什么时候离开的有关
    let inside = |c: &[i32; 2]| world::stream::in_light_window((0, 0), (c[0], c[1]));
    let lit: Vec<_> = seen.lights.iter().filter(|(c, _)| inside(c)).collect();
    out.push(("渲染端的光照", fold(&mut lit.iter().map(|(k, v)| (k.iter().map(|&k| k as i64).collect(), **v))), lit.len()));
    out.push(("做好的列", fold(&mut seen.ready.iter().map(|k| (vec![k[0] as i64, k[1] as i64], 0))), seen.ready.len()));
    out.push(("地表变化", fold(&mut seen.tops.iter().map(|k| (vec![k.0 as i64, k.1 as i64, k.2 as i64, k.3 as i64], 0))), seen.tops.len()));
    out.push(("地图要重画的列", fold(&mut seen.touched.iter().map(|k| (vec![k.0 as i64, k.1 as i64], 0))), seen.touched.len()));
    out.push(("物理要更新的区段", fold(&mut seen.changed.iter().map(|k| (k.iter().map(|&k| k as i64).collect(), 0))), seen.changed.len()));
    for (what, h, n) in out {
        println!("TRACE {name} {what} {h:016x} {n}");
    }
}

fn vanilla(jar: &std::path::Path) -> Terrain {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal").clone();
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        packs: &[],
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

#[test]
fn trace_flat() {
    trace("超平坦", Terrain::flat());
}

#[test]
fn trace_vanilla() {
    match assets::find_jar(None) {
        Some(jar) => trace("原版", vanilla(&jar)),
        None => println!("TRACE 原版 没有官方 jar，没跑"),
    }
}
