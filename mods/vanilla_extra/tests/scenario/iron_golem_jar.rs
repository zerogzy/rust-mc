//! 场景测试：vanilla-extra-iron-golem（铁傀儡）里要读官方 26.3 jar 的：掉落。找不到 jar 就失败。
//! 模型和贴图要用客户端读模型的那一套，在 client 的 `scenario_vanilla_extra`（`jar_iron_golems_have_a_look`）。

use crate::vanilla_extra::{game, kind};
use modapi::DVec3;
use std::collections::BTreeSet;

// vanilla-extra-iron-golem / 铁傀儡 / 死了掉东西
#[test]
fn 死了掉东西() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    let k = kind("iron_golem");
    let (mut iron, mut poppy) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..200 {
        let id = g.mobs.spawn(k, DVec3::new(3.5, 64.0, 3.5), false, false);
        let drops = g.kill(id, true);
        let count = |name: &str| drops.iter().filter(|s| s.name() == name).map(|s| s.count as u32).sum::<u32>();
        assert!(drops.iter().all(|s| ["iron_ingot", "poppy"].contains(&s.name())), "只掉铁锭和虞美人：{drops:?}");
        iron.insert(count("iron_ingot"));
        poppy.insert(count("poppy"));
    }
    // 200 只里某一个数一次都没有的机会是 (2/3)^200
    assert_eq!(iron.into_iter().collect::<Vec<_>>(), [3, 4, 5], "铁锭");
    assert_eq!(poppy.into_iter().collect::<Vec<_>>(), [0, 1, 2], "虞美人");
}
