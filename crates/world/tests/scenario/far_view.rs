//! 场景测试：世界开着时关掉远景、再打开（openspec 变更 far-switch，specs/far-view/spec.md「当场开关」）。
//! 设置里的开关在 `client` 的 `options.rs`，雾由截图视图看。

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::lod::{LodEvent, LodStreamer};
use world::terrain_gen::Terrain;

const BASE: f32 = 48.0;
const LEVELS: u32 = 3;

/// 渲染端手里的网格：(级, 位置) → 面。
type Meshes = BTreeMap<[i32; 4], Vec<u64>>;

/// 跑到远景稳下来为止。
fn settle(lod: &mut LodStreamer, gpu: &mut Meshes) {
    let start = Instant::now();
    let mut quiet = 0;
    while quiet < 20 {
        assert!(start.elapsed() < Duration::from_secs(60), "远景一直没稳下来");
        lod.update((8.0, 8.0), (0.0, 0.0));
        let still = lod.events.is_empty() && lod.settled();
        for e in lod.events.drain(..) {
            match e {
                LodEvent::Mesh(m) => drop(gpu.insert([m.level as i32, m.mesh.pos[0], m.mesh.pos[1], m.mesh.pos[2]], m.mesh.faces)),
                LodEvent::Remove(k) => drop(gpu.remove(&k)),
            }
        }
        lod.landed(|_| true);
        quiet = if still { quiet + 1 } else { 0 };
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn off_and_on_again() {
    let pools = Arc::new(jobs::build_pools(&jobs::Topology { performance: vec![0; 4], efficiency: vec![], detected: false }));
    let new = |levels| LodStreamer::new(Arc::new(Terrain::flat()), BASE, levels, pools.clone());
    let (mut always, mut expected) = (new(LEVELS), Meshes::new());
    settle(&mut always, &mut expected);
    assert!((1..=LEVELS as i32).all(|l| expected.keys().any(|k| k[0] == l)), "对照的远景缺了哪一级");

    // 默认就是关的：什么也不做
    let (mut lod, mut gpu) = (new(0), Meshes::new());
    settle(&mut lod, &mut gpu);
    assert!(gpu.is_empty() && lod.tile_count() == 0, "没开远景却有网格");

    lod.configure(BASE, LEVELS);
    settle(&mut lod, &mut gpu);
    assert!(gpu == expected, "中途打开的和一开始就开着的不一样");

    // 正做到一半时关掉
    lod.configure(BASE * 2.0, LEVELS);
    lod.update((8.0, 8.0), (0.0, 0.0));
    assert!(!lod.settled(), "前提：关的时候要有在途的");
    lod.configure(BASE, 0);
    settle(&mut lod, &mut gpu);
    assert_eq!((gpu.len(), lod.tile_count()), (0, 0), "关掉以后还有远景");

    lod.configure(BASE, LEVELS);
    settle(&mut lod, &mut gpu);
    assert!(gpu == expected, "关掉再打开和一开始就开着的不一样");
}
