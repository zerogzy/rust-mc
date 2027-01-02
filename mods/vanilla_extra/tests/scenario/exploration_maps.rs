//! 场景测试：探险地图的物品（openspec 变更 vanilla-extra-maps，specs/vanilla-extra-maps/spec.md「探险地图的物品」），不读官方 jar 的。
//!
//! 26.3 的 `Items` 里 16 种都和 `filled_map` 一样是 `new MapItem(mapProperties())`，所以按 `filled_map` 认地图的地方都要认它们，
//! 这里拿 `plains_village_map` 逐处查。制图台的在 `cartography.rs`，右键旗帜的在 `banner_maps.rs`，指向结构的在 `exploration_maps_jar.rs`；
//! 客户端收到、画出来的，和没装模组的在 `crates/client/src/scenario_net_maps.rs`。

use crate::banners::{game, stack};
use game::Game;
use modtest::sim;
use sim::components;
use sim::item::{Slot, Stack};
use sim::map::{Map, is_map};
use sim::player::GameMode;
use sim::things::Frame;

/// 26.3 `Items` 里 `filled_map` 以外的 `MapItem`。
const EXPLORER_MAPS: [&str; 16] = [
    "abandoned_camp_map",
    "buried_ancient_city_map",
    "buried_mineshaft_map",
    "buried_treasure_map",
    "buried_trial_chambers_map",
    "desert_pyramid_map",
    "desert_village_map",
    "jungle_pyramid_map",
    "ocean_monument_map",
    "plains_village_map",
    "savanna_village_map",
    "snowy_village_map",
    "swamp_hut_map",
    "taiga_village_map",
    "warm_ocean_ruins_map",
    "woodland_mansion_map",
];

/// 编号 `tag` 的 `name`，带着指向 (20, −10) 的标记。
fn aimed(name: &str, tag: u32) -> Stack {
    let mut s = Stack { tag, ..stack(name, 1) };
    let mark = sim::commands::snbt::parse(r#"{"+":{type:"minecraft:village_plains",x:20d,z:-10d,rotation:180f}}"#).expect("写法是对的");
    components::apply(&mut s, &[("minecraft:map_decorations".to_string(), Some(mark))].into());
    assert!(components::get(&s, "minecraft:map_decorations").is_some_and(|t| t.as_compound().is_some_and(|c| c.len() == 1)), "前提：带着标记");
    s
}

// vanilla-extra-maps / 探险地图的物品：需求里的 16 种、叠 64 个、和已填地图一样
#[test]
fn sixteen_kinds() {
    for name in EXPLORER_MAPS {
        let s = stack(name, 1);
        assert_eq!(s.max(), 64, "{name}");
        assert!(is_map(&s), "{name} 是地图");
    }
    assert!(!is_map(&stack("map", 1)), "空地图不是");
    assert!(!is_map(&stack("paper", 1)), "纸不是");
}

/// 2×2 的合成格里摆上 `grid`，结果格里是什么。
fn craft(g: &mut Game, grid: [Slot; 4]) -> Slot {
    g.open_own();
    g.inv.craft[..4].clone_from_slice(&grid);
    g.menu.calc(&g.inv);
    g.menu.result.clone()
}

// vanilla-extra-maps / 复制、锁住探险地图 / 工作台：加空地图复制
//
// 官方 jar 的 `recipe/map_cloning.json`：输入是标签 `clonable_maps`（已填地图和这 16 种），结果是输入那一种，组件照搬
#[test]
fn crafting_with_empty_maps_copies() {
    let (mut g, _) = game(GameMode::Survival);
    let id = g.lv.add_map(Map::new(0.5, 0.5, 0));
    let blank = Some(stack("map", 1));
    let one = aimed("plains_village_map", id);
    assert_eq!(craft(&mut g, [Some(one.clone()), blank.clone(), None, None]), Some(Stack { count: 2, ..one.clone() }), "两张同编号的，标记也在");
    assert_eq!(craft(&mut g, [Some(one.clone()), blank.clone(), blank.clone(), None]), Some(Stack { count: 3, ..one.clone() }));
    assert_eq!(craft(&mut g, [Some(one.clone()), blank.clone(), blank.clone(), blank]), Some(Stack { count: 4, ..one.clone() }));
    assert_eq!(craft(&mut g, [Some(one), None, None, None]), None, "没有空地图");
}

// vanilla-extra-maps / 复制、锁住探险地图 / 工作台：八张纸围着
//
// 官方 jar 的 `recipe/map_extending.json`：地图要在标签 `extendable_maps` 里，只有已填地图
#[test]
fn crafting_with_paper_does_not_zoom() {
    let (mut g, _) = game(GameMode::Survival);
    let id = g.lv.add_map(Map::new(0.5, 0.5, 0));
    let around = |s: Stack| std::array::from_fn::<Slot, 9, _>(|i| Some(if i == 4 { s.clone() } else { stack("paper", 1) }));
    let craft = |s| sim::rules::rules().craft(&around(s), 3);
    assert_eq!(craft(aimed("plains_village_map", id)), None);
    assert!(craft(Stack { tag: id, ..stack("filled_map", 1) }).is_some(), "对照：已填地图能放大");
}

// vanilla-extra-maps / 复制、锁住探险地图 / 没有编号的也能在工作台复制
//
// 26.3 `TransmuteRecipe` 只看是哪种物品，组件照搬，不看 `map_id`；`MapExtendingRecipe.matches` 要有编号、找得到图
#[test]
fn unnumbered_maps_copy_but_do_not_zoom() {
    let (mut g, _) = game(GameMode::Survival);
    let craft = |grid: [Slot; 9]| sim::rules::rules().craft(&grid, 3);
    let beside = |s: &Stack, blanks: usize| craft(std::array::from_fn(|i| if i == 0 { Some(s.clone()) } else { (i <= blanks).then(|| stack("map", 1)) }));
    let around = |s: &Stack| craft(std::array::from_fn(|i| Some(if i == 4 { s.clone() } else { stack("paper", 1) })));
    for name in ["plains_village_map", "filled_map"] {
        let one = stack(name, 1);
        assert_eq!(one.tag, 0, "前提：{name} 没有编号");
        assert_eq!(beside(&one, 1), Some(Stack { count: 2, ..one.clone() }), "两张没有编号的 {name}");
        assert_eq!(beside(&one, 3), Some(Stack { count: 4, ..one.clone() }), "三张空地图");
        assert_eq!(beside(&one, 0), None, "{name} 旁边没有空地图");
    }
    let one = stack("filled_map", 1);
    assert_eq!(around(&one), None, "没有编号的不能放大");
    let id = g.lv.add_map(Map::new(0.5, 0.5, 0));
    assert!(around(&Stack { tag: id, ..one }).is_some(), "对照：有编号的能放大");
}

// vanilla-extra-maps / 探险地图的物品 / 展示框："占满一整格"（`ItemFrame` 的包围盒，画在 client）
#[test]
fn framed_map_fills_the_block() {
    let size = |item: Stack| {
        let f = Frame { pos: glam::IVec3::new(3, 65, 5), dir: 1, glow: false, item: Some(item), rot: 0 };
        let b = f.bbox();
        let n = sim::place::vec(1).as_dvec3().abs();
        // 只看贴着墙的那两个方向
        let s = (b.max - b.min) * (glam::DVec3::ONE - n);
        (f.map(), s.x.max(s.y).max(s.z), s.x + s.y + s.z)
    };
    // `calculateBoundingBox`：挂着地图是 16/16 宽，别的是 12/16
    assert_eq!(size(aimed("plains_village_map", 7)), (Some(7), 1.0, 2.0));
    assert_eq!(size(stack("stone", 1)), (None, 0.75, 1.5), "对照：别的东西");
}

// vanilla-extra-maps / 探险地图的物品：需求里的"和已填地图一样"：物品的包里，编号是地图的编号，不当成别的内容的编号
#[test]
fn sent_with_a_map_number() {
    let round_trip = |s: &Stack| server::stack::read(&server::stack::write(s)).expect("读得回来");
    let s = aimed("plains_village_map", 1);
    // 编号同为 1 的地图不该带上潜影盒里的东西。
    let shulker = Stack { tag: 1, ..stack("shulker_box", 1) }.with_contents(vec![Some(stack("stone", 5))]);
    let received = round_trip(&s);
    assert_eq!(received.as_ref().expect("有地图").contents(), []);
    assert_ne!(round_trip(&shulker).expect("有潜影盒").contents(), [], "对照：潜影盒带着里面的东西");
    assert_eq!(received, Some(s), "编号和标记都送到了");
}
