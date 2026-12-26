//! 用原版公认的移动数值核对物理（平地，y=0 以下全是实心）。

use glam::DVec3;
use sim::player::{GameMode, Keys, Options, Player};
use sim::Blocks;

struct Flat {
    /// 额外的实心方块
    extra: Vec<(i32, i32, i32)>,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        if y < 0 || self.extra.contains(&(x, y, z)) { world::STONE } else { world::AIR }
    }
    fn column_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
}

fn settle(p: &mut Player, w: &Flat, opts: &Options) {
    for _ in 0..20 {
        p.tick(w, Keys::default(), opts);
    }
}

/// 按住某些键跑 n 刻，返回最后 20 刻的水平速度（格/秒）。
fn steady_speed(mode: GameMode, keys: Keys, fly: bool) -> f64 {
    let w = Flat { extra: vec![] };
    let opts = Options::default();
    let mut p = Player::new(DVec3::new(0.5, if fly { 50.0 } else { 0.0 }, 0.5), mode);
    p.flying = fly;
    settle(&mut p, &w, &opts);
    p.flying = fly;
    for _ in 0..200 {
        p.tick(&w, keys, &opts);
    }
    let start = p.pos;
    for _ in 0..20 {
        p.tick(&w, keys, &opts);
    }
    (p.pos - start).with_y(0.0).length()
}

#[test]
fn walk_speed() {
    let v = steady_speed(GameMode::Survival, Keys { forward: true, ..Default::default() }, false);
    println!("走路 {v:.3} 格/秒");
    assert!((v - 4.317).abs() < 0.01, "走路 {v}");
}

#[test]
fn sprint_speed() {
    let v = steady_speed(GameMode::Survival, Keys { forward: true, sprint: true, ..Default::default() }, false);
    println!("疾跑 {v:.3} 格/秒");
    assert!((v - 5.612).abs() < 0.01, "疾跑 {v}");
}

#[test]
fn sneak_speed() {
    let v = steady_speed(GameMode::Survival, Keys { forward: true, shift: true, ..Default::default() }, false);
    println!("潜行 {v:.3} 格/秒");
    assert!((v - 1.295).abs() < 0.01, "潜行 {v}");
}

#[test]
fn fly_speed() {
    let v = steady_speed(GameMode::Creative, Keys { forward: true, ..Default::default() }, true);
    println!("飞行 {v:.3} 格/秒");
    assert!((v - 10.92).abs() < 0.05, "飞行 {v}");
    let v = steady_speed(GameMode::Creative, Keys { forward: true, sprint: true, ..Default::default() }, true);
    println!("飞行疾跑 {v:.3} 格/秒");
    assert!((v - 21.78).abs() < 0.1, "飞行疾跑 {v}");
}

#[test]
fn jump_height() {
    let w = Flat { extra: vec![] };
    let opts = Options::default();
    let mut p = Player::new(DVec3::new(0.5, 0.0, 0.5), GameMode::Survival);
    settle(&mut p, &w, &opts);
    assert!(p.on_ground);
    let mut top: f64 = 0.0;
    p.tick(&w, Keys { jump: true, ..Default::default() }, &opts);
    for _ in 0..30 {
        top = top.max(p.pos.y);
        p.tick(&w, Keys::default(), &opts);
    }
    println!("跳跃最高 {top:.4} 格");
    assert!((top - 1.2522).abs() < 0.001, "跳跃 {top}");
    assert!(p.on_ground);
}

#[test]
fn step_up_half_block_not_full() {
    // 前面放一格高的方块：走路不能直接上去（台阶只有 0.6）。
    let w = Flat { extra: (0..10).map(|z| (0, 0, z + 2)).collect() };
    let opts = Options::default();
    let mut p = Player::new(DVec3::new(0.5, 0.0, 0.5), GameMode::Survival);
    settle(&mut p, &w, &opts);
    for _ in 0..40 {
        p.tick(&w, Keys { forward: true, ..Default::default() }, &opts);
    }
    assert!(p.pos.y < 0.01, "一格高不能直接走上去：y = {}", p.pos.y);
    assert!(p.pos.z < 2.0 - 0.29, "应被挡住：z = {}", p.pos.z);
}

#[test]
fn auto_jump_climbs_one_block() {
    let w = Flat { extra: (-2..3).flat_map(|x| (0..20).map(move |z| (x, 0, z + 2))).collect() };
    let opts = Options { auto_jump: true, ..Default::default() };
    let mut p = Player::new(DVec3::new(0.5, 0.0, 0.5), GameMode::Survival);
    settle(&mut p, &w, &opts);
    for _ in 0..40 {
        p.tick(&w, Keys { forward: true, ..Default::default() }, &opts);
    }
    assert!((p.pos.y - 1.0).abs() < 0.01, "自动跳跃应上到 y=1：{}", p.pos.y);
}

#[test]
fn sneak_stops_at_edge() {
    // 只有 z < 3 有地面。
    struct Ledge;
    impl Blocks for Ledge {
        fn block(&self, _x: i32, y: i32, z: i32) -> world::BlockId {
        if y < 0 && z < 3 { world::STONE } else { world::AIR }
    }
        fn column_loaded(&self, _x: i32, _z: i32) -> bool {
            true
        }
    }
    let opts = Options::default();
    let mut p = Player::new(DVec3::new(0.5, 0.0, 0.5), GameMode::Survival);
    for _ in 0..20 {
        p.tick(&Ledge, Keys::default(), &opts);
    }
    for _ in 0..100 {
        p.tick(&Ledge, Keys { forward: true, shift: true, ..Default::default() }, &opts);
    }
    assert!(p.pos.y > -0.01, "潜行不该掉下去：{}", p.pos.y);
    assert!(p.pos.z > 3.0, "应走到边缘外沿：{}", p.pos.z);
}

#[test]
fn double_tap_jump_toggles_flight() {
    let w = Flat { extra: vec![] };
    let opts = Options::default();
    let mut p = Player::new(DVec3::new(0.5, 0.0, 0.5), GameMode::Creative);
    settle(&mut p, &w, &opts);
    let j = Keys { jump: true, ..Default::default() };
    let n = Keys::default();
    for k in [j, n, j] {
        p.tick(&w, k, &opts);
    }
    assert!(p.flying, "双击空格应进入飞行");
    for _ in 0..10 {
        p.tick(&w, n, &opts);
    }
    for _ in 0..40 {
        p.tick(&w, Keys { shift: true, ..Default::default() }, &opts);
    }
    assert!(!p.flying, "落地应停止飞行");
}
