//! 场景测试：灵魂土（openspec 变更 vanilla-extra-soul-soil，specs/vanilla-extra-soul-soil/spec.md「灵魂土」）。
//!
//! 期望值照 26.3 `Blocks.SOUL_SOIL`、`CreativeModeTabs` 和战利品表 `blocks/soul_soil`。
//! 名字以 `jar_` 开头的要官方 jar，找不到就失败。「灵魂疾行在灵魂沙和灵魂土上」在 `enchantment_ground_jar`。

use crate::enchantment_effects_jar::{NONE, Play};
use crate::enchantment_ground_jar::dig;
use crate::potions::state;
use crate::vanilla_extra::setup;
use modtest::sim;
use world::blocks::{Support, flag, reg};

// vanilla-extra-soul-soil / 灵魂土 / 方块的数值
#[test]
fn block_numbers() {
    setup();
    let id = state("soul_soil");
    let (s, b) = (reg().state(id), reg().block(id));
    let full = [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]];
    assert_eq!(reg().shapes[s.collision as usize].as_slice(), full, "碰撞是整格");
    assert_eq!(reg().shapes[s.outline as usize].as_slice(), full, "轮廓是整格");
    for d in 0..6 {
        for k in [Support::Full, Support::Center, Support::Rigid] {
            assert!(s.sturdy(d, k), "第 {d} 面撑得住");
        }
    }
    assert!(s.flag(flag::CONDUCTOR), "传红石信号");
    assert!(s.flag(flag::SUFFOCATING) && s.flag(flag::BLOCKS_MOTION), "闷人、挡水");
    assert_eq!((b.hardness, b.resistance, b.speed), (0.5, 0.5, 1.0));
    // 地图颜色 26 是 `MapColor.COLOR_BROWN`，0x664C33
    assert_eq!(sim::map::base_rgb(id), [0x66, 0x4C, 0x33], "地图颜色");
    assert_eq!(b.sounds, ["block.soul_soil.break", "block.soul_soil.step", "block.soul_soil.place", "block.soul_soil.hit"]);
}

// vanilla-extra-soul-soil / 灵魂土 / 挖下来
// 每刻挖 速度 / 硬度 0.5 / 30：空手 1 是 15 刻；石锹 4 是 3.75，4 刻
#[test]
fn jar_dig_drops_itself() {
    let mut p = Play::new();
    for (tool, ticks) in [(None, 15), (Some("stone_shovel"), 4)] {
        match tool {
            Some(t) => p.hold(t, NONE),
            None => p.ready(),
        }
        assert_eq!(p.g.inv.items[0].as_ref().map(|s| s.name()), tool, "前提：手上的东西");
        p.g.drops.list.clear();
        assert_eq!(dig(&mut p, "soul_soil"), ticks, "{tool:?}");
        let drops: Vec<_> = p.g.drops.list.iter().map(|d| (d.stack.name(), d.stack.count)).collect();
        assert_eq!(drops, [("soul_soil", 1)], "{tool:?}");
    }
}

// vanilla-extra-soul-soil / 灵魂土 / 创造模式物品栏
#[test]
fn natural_blocks_page() {
    setup();
    // 自然方块是第 2 页
    let page: Vec<&str> = reg().tabs[2].iter().map(|&k| reg().items[k as usize].name).collect();
    let sand = page.iter().position(|&n| n == "soul_sand").expect("前提：自然方块页有灵魂沙");
    assert_eq!(page.get(sand + 1..sand + 3), Some(&["soul_soil", "bone_block"][..]), "灵魂沙、灵魂土、骨块依次紧挨着");
}
