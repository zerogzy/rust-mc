//! corn-delight：玉米乐事（`specs/corn-delight`）。

use crate::rig::*;
use corn_delight::TABLE;
use farmersdelight::hand::set_num;
use farmersdelight::recipes::cooking;
use glam::IVec3;
use world::{AIR, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"corn_delight"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"corn_delight"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.ident.namespace() == "corn_delight"), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.ident.namespace() == "corn_delight"), "引擎自己的注册表里不应有它的物品");
}

/// 场景「装上」
#[test]
fn 装上() {
    install();
    for b in &TABLE.blocks {
        assert!(reg().default_of(&format!("{NS}{}", b.name)).is_some(), "没有方块 {}", b.name);
    }
    for i in &TABLE.items {
        assert_eq!(st(&i.name, 1).unwrap().name(), format!("{NS}{}", i.name));
    }
    let own = |list: &[&str]| cooking(&list.iter().map(|n| st(n, 1)).collect::<Vec<_>>()).map(|r| short(&Some(r.out.clone())).unwrap().0);
    assert_eq!(own(&["corn"]), Some("boiled_corn"), "它给厨锅的配方应在");
}

/// 场景「催出上半截」和「下半截没了」（原来是引擎里的 `corn_grows_upper`）。
#[test]
fn 两截高的玉米() {
    let mut r = Rig::new();
    r.put(set_num(block("farmland"), "moisture", 7), [3, 64, 3]);
    let corn = set_num(block("corn_crop"), "age", 7);
    let p = r.put(corn, [3, 65, 3]);
    let up = p + IVec3::Y;
    assert!(r.edit(|e| e.survives(corn, p)));
    assert!(r.click(p, st("bone_meal", 1), false).is_none(), "骨粉应用掉了");
    let top = r.at(up);
    assert_eq!(reg().block(top).name, "corn_delight:corn_crop", "{}", reg().full_name(top));
    assert!(reg().is(top, "upper", "true"));
    assert!(r.edit(|e| e.survives(top, up)));
    r.w.0.insert(p.to_array(), AIR);
    assert!(!r.edit(|e| e.survives(top, up)), "下半截没了，上半截应站不住");
}
