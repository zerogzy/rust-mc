//! 场景测试：区块围着几个中心加载（openspec 变更 multi-player，`specs/multi-player/spec.md` 最后一条需求）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。用超平坦地形，不读本机的 jar。

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::chunks::{Center, Change, ChunkStore};
use world::terrain_gen::Terrain;

const VIEW: i32 = 4;
/// 两个中心：相距 63 列，1008 格。
const A: (i32, i32) = (0, 0);
const B: (i32, i32) = (63, 0);

fn center(col: (i32, i32)) -> Center {
    Center { col, speed: (0.0, 0.0) }
}

/// 后台只有一个线程：生成任务按交进去的先后一个个做。
fn one_worker() -> Arc<jobs::Pools> {
    let p = jobs::build_pools(&jobs::Topology { performance: vec![0, 1, 2, 3], efficiency: vec![0], detected: false });
    assert_eq!(p.background_threads, 1, "前提：后台只有一个线程");
    Arc::new(p)
}

fn store() -> ChunkStore {
    ChunkStore::new(Arc::new(Terrain::flat()), VIEW, Arc::new(jobs::build_pools(&jobs::topology())))
}

fn dist2(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)
}

/// `c` 周围视距以内的列。
fn disc(c: (i32, i32)) -> Vec<(i32, i32)> {
    let all = (-VIEW..=VIEW).flat_map(|z| (-VIEW..=VIEW).map(move |x| (c.0 + x, c.1 + z)));
    all.filter(|&k| dist2(k, c) <= VIEW * VIEW).collect()
}

fn loaded(s: &ChunkStore, c: (i32, i32)) -> bool {
    disc(c).iter().all(|&(x, z)| s.column(x, z).is_some())
}

/// 围着 `at` 更新到视距以内都加载完。
fn load(s: &mut ChunkStore, at: &[(i32, i32)]) {
    let centers: Vec<Center> = at.iter().map(|&c| center(c)).collect();
    let start = Instant::now();
    loop {
        s.update_all(&centers);
        if at.iter().all(|&c| loaded(s, c)) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "等 {at:?} 周围都加载完，超时");
        std::thread::sleep(Duration::from_millis(2));
    }
}

// multi-player / 区块在每个玩家周围加载 / 相距很远的两个人
#[test]
fn 相距很远的两个人() {
    let mut s = store();
    load(&mut s, &[A, B]);
    assert!(loaded(&s, A) && loaded(&s, B), "两处视距以内的列都在");
    // 视距外多留两圈给边缘的列当邻居，再远就不该有
    let near = |k| [A, B].iter().any(|&c| dist2(k, c) <= (VIEW + 2).pow(2));
    let stray: Vec<(i32, i32)> = s.columns().map(|(k, _)| k).filter(|&k| !near(k)).collect();
    assert!(stray.is_empty(), "离两个人都远的列也加载了：{stray:?}");
    assert!(s.column((A.0 + B.0) / 2, 0).is_none(), "正中间的列不在");
}

// multi-player / 区块在每个玩家周围加载 / 轮着来
#[test]
fn 轮着来() {
    let pools = one_worker();
    let mut s = ChunkStore::new(Arc::new(Terrain::flat()), VIEW, pools.clone());
    let centers = [center(A), center(B)];
    // 第一次更新派出第一批，等它们做完（排在它们后面的空任务做完了），再更新一次收进来
    s.update_all(&centers);
    pools.background.install(|| ());
    s.update_all(&centers);
    let first: HashSet<(i32, i32)> = s.out.iter().filter_map(|c| if let Change::Load(k, _) = c { Some(*k) } else { None }).collect();
    let around = |c| first.iter().filter(|&&k| dist2(k, c) <= (VIEW + 2).pow(2)).count();
    let (a, b) = (around(A), around(B));
    assert!(!loaded(&s, A) && !loaded(&s, B), "前提：第一批还铺不完任何一处，收到 {} 列", first.len());
    assert!(first.contains(&A) && first.contains(&B), "第一批里应有两个中心各自最近的列：{first:?}");
    assert!(a.abs_diff(b) <= 1, "轮着补，两处应一样多：{a}、{b}");
}

// multi-player / 区块在每个玩家周围加载（一个人走动，另一个人周围的不卸）
#[test]
fn 一个人走动不影响另一个() {
    for swap in [false, true] {
        let mut s = store();
        let both = |a, b| if swap { [center(b), center(a)] } else { [center(a), center(b)] };
        load(&mut s, &[A, B]);
        s.update_all(&both(A, B));
        s.out.clear();
        s.update_all(&both((A.0, A.1 + 30), B));
        assert!(loaded(&s, B), "B 周围的列都还在");
        assert!(disc(A).iter().all(|&(x, z)| s.column(x, z).is_none()), "A 原来周围的卸了");
        assert!(!s.out.iter().any(|c| matches!(c, Change::Unload(k) if dist2(*k, B) <= VIEW * VIEW)), "B 周围的没有卸了又补");
    }
}

// multi-player / 区块在每个玩家周围加载（走开又回来，前面的人走了、后面的往前挪，改视距：该有的都补上，远的都卸了）
#[test]
fn 走来走去不漏也不多留() {
    let mut s = store();
    let stages: [(i32, &[(i32, i32)]); 8] = [
        (VIEW, &[A, B]),
        (VIEW, &[(A.0 + 3, A.1), B]),
        (VIEW, &[(A.0 + 40, A.1 + 40), B]),
        (VIEW, &[A, B]),
        (VIEW, &[B]),
        (VIEW, &[B, A]),
        (VIEW - 2, &[B, A]),
        (VIEW, &[B, A]),
    ];
    for (n, (view, at)) in stages.into_iter().enumerate() {
        s.set_view(view);
        load(&mut s, at);
        // 铺好以后站着的，和刚铺好时一样
        load(&mut s, at);
        let near = |k| at.iter().any(|&c| dist2(k, c) <= (view + 4).pow(2));
        let stray: Vec<(i32, i32)> = s.columns().map(|(k, _)| k).filter(|&k| !near(k)).collect();
        assert!(stray.is_empty(), "第 {n} 步：离谁都远的还在：{stray:?}");
    }
}

// multi-player / 区块在每个玩家周围加载 / 走了一个
#[test]
fn 走了一个() {
    // 走的是后一个、前一个
    for (stay, gone) in [(A, B), (B, A)] {
        let mut s = store();
        load(&mut s, &[A, B]);
        s.update_all(&[center(stay)]);
        let left: Vec<(i32, i32)> = s.columns().map(|(k, _)| k).filter(|&k| dist2(k, gone) <= (VIEW + 8).pow(2)).collect();
        assert!(left.is_empty(), "{gone:?} 的人走了，他周围还有 {left:?}");
        assert!(loaded(&s, stay), "{stay:?} 周围的列都还在");
    }
}
