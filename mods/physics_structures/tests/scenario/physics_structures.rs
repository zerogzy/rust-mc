//! 场景测试：能力 physics-structures（openspec 变更 physics-structures-mod）的场景。物理内核自己的测试在 `phys/`。

use glam::{DQuat, DVec3, IVec3};
use modapi::client::sub_level::{Column, SubLevelFrame, SubLevelSource};
use physics_structures::Ships;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use world::LevelHeight;

const STONE_TOP: i32 = 64;

/// 平地：y < 64 是石头，下标 (x, z) 的列一直加载着。
fn flat() -> Arc<Column> {
    let mut c = Column::with_height(LevelHeight::new(-64, 384).unwrap());
    for (x, z) in (0..256).map(|i| (i & 15, i >> 4)) {
        for y in 48..STONE_TOP {
            c.set(x, y, z, world::STONE);
        }
    }
    Arc::new(c)
}

/// 每 5 毫秒走一帧，直到 `done`；10 秒还没等到就失败。
fn until(s: &mut Ships, what: &str, land: Option<&Arc<Column>>, done: &dyn Fn(&Ships) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < Duration::from_secs(10), "没等到：{what}；{:?}", s.sub_levels(Instant::now()));
        s.update(&SubLevelFrame {
            changed: &[],
            column: &|_, _| land.cloned(),
            block: &|_| None,
            view: 2,
            ys: (-64, 319),
            void: -128.0,
            camera: (0, 0),
            player: DVec3::ZERO,
            loaded: true,
        });
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// 3×3×3 的木板块，局部 0..3。
fn cube() -> Vec<(IVec3, world::BlockId)> {
    let planks = world::id_of("oak_planks").unwrap();
    (0..27).map(|i| (IVec3::new(i % 3, i / 3 % 3, i / 9), planks)).collect()
}

/// 场景「默认不装」。
#[test]
fn 默认不装() {
    assert!(modlist::selected(None).unwrap().iter().all(|m| m.id != "physics_structures"));
    assert!(modlist::ALL.iter().any(|m| m.id == "physics_structures"));
}

/// 场景「落到地上」：从空中落到平地上停住，方块取得出来，舱里舱外都有光照页。
#[test]
fn 落到地上() {
    let (mut s, land) = (Ships::default(), flat());
    s.spawn(cube(), DVec3::new(4.0, 70.0, 4.0), DQuat::IDENTITY);
    until(&mut s, "落到地上", Some(&land), &|s| s.sub_levels(Instant::now()).first().is_some_and(|b| (b.origin.y - STONE_TOP as f64).abs() < 0.1));
    let b = s.sub_levels(Instant::now()).remove(0);
    assert_eq!((b.lo, b.hi), (IVec3::ZERO, IVec3::splat(2)));
    let (tx, rx) = channel();
    s.fetch(vec![(b.id, b.versions)], tx);
    let got = rx.recv_timeout(Duration::from_secs(5)).expect("应取到方块");
    assert_eq!((got.id, got.versions), (b.id, b.versions));
    let n: usize = got.sections.iter().map(|(_, sec)| (0..4096).filter(|&i| sec[i] != world::AIR).count()).sum();
    assert_eq!(n, 27);
    let pages = s.light()(&got.sections);
    assert_eq!(pages.iter().map(|p| p.0).collect::<Vec<_>>(), got.sections.iter().map(|p| p.0).collect::<Vec<_>>());
}

/// 场景「掉出世界」：底下没有地，一直掉到虚空，拆掉。
#[test]
fn 掉出世界() {
    let mut s = Ships::default();
    let empty = Arc::new(Column::with_height(LevelHeight::new(-64, 384).unwrap()));
    s.spawn(cube(), DVec3::new(4.0, -100.0, 4.0), DQuat::IDENTITY);
    until(&mut s, "船放进来", Some(&empty), &|s| s.sub_levels(Instant::now()).len() == 1);
    until(&mut s, "掉出世界的拆掉", Some(&empty), &|s| s.sub_levels(Instant::now()).is_empty());
}
