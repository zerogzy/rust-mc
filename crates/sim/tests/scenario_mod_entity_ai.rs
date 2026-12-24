//! 场景测试：mod-entity-ai（openspec 变更 mod-entity-ai，specs/mod-entity-ai/spec.md）里 sim 能断言的场景。
//! 存档、渲染状态的在 client，Waddles 的在 `mods/waddles/tests/scenario_waddles_ai.rs`。

use glam::DVec3;
use sim::mob::{Kind, Mobs};

/// 每个测试先调：装测试用的注册表（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods();
}

// ---------------- Goal 选择器 ----------------

/// 没有模组处理器的世界里牛、狼、鸡各一只走 400 刻：(位置, 身体朝向, 血量) 的二进制位。
fn walk_builtin() -> Vec<([u64; 3], u32, u32)> {
    let world = modtest::Flat::default();
    let mut mobs = Mobs::new(20_261_224);
    let player = DVec3::new(0.5, 64.0, 0.5);
    let env = sim::mob::Env {
        pos: player,
        eye: player + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(player, 0.6, 1.8),
        seen: true,
        prey: true,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        staff: false,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
    };
    for (k, x) in [(Kind::Cow, 5.5), (Kind::Wolf, -6.5), (Kind::Chicken, 9.5)] {
        mobs.spawn(k, DVec3::new(x, 64.0, 8.5), false, false);
    }
    for t in 0..400 {
        // 第 100 刻打牛一下、第 150 刻打狼一下：受惊、还手也走一遍
        if t == 100 || t == 150 {
            let i = (t == 150) as usize;
            mobs.hurt(&world, i, 1.0, sim::mob::PLAYER, Some(player), 0.4);
        }
        mobs.tick(&world, &env);
    }
    mobs.list.iter().map(|m| (m.pos.to_array().map(f64::to_bits), m.yaw.to_bits(), m.health.to_bits())).collect()
}

/// 本变更之前的代码（59bd6d9）跑 [`walk_builtin`] 的结果。
const BUILTIN: [([u64; 3], u32, u32); 3] = [
    ([4630274549927079814, 4634204016564240384, 4628432485724250076], 1138804179, 1091567616),
    ([4608396315947043252, 4634204016564240384, 4597787496013575508], 1136764409, 1088421888),
    ([4627041422244263421, 4634204016564240384, 4619008712086348890], 3266034226, 1082130432),
];

// mod-entity-ai / Goal 选择器 / 原有生物不受影响
#[test]
fn builtin_mobs_unchanged() {
    setup();
    assert_eq!(walk_builtin(), BUILTIN);
}
