//! 测试模组 `rmc_test_a` 里规格 mod-poi 用的方块和兴趣点类型（openspec 变更 vanilla-extra-villagers）。方块和类型同名。
//!
//! | 名字 | 方块 | 占位 | 到了的距离 | 在 `#minecraft:village` 里 |
//! |---|---|---|---|---|
//! | `desk` | 有属性 `facing`（东南西北），全部状态都算 | 1 | 1 | 在 |
//! | `plaza` | 没有属性 | 32 | 6 | 在 |
//! | `cot` | 有属性 `head`（真假），只有 `head=true` 算 | 1 | 1 | 在 |
//! | `burrow` | 没有属性 | 1 | 1 | 不在 |

use sim::behavior::Plain;
use sim::hooks::Registrar;
use sim::mob::poi::{PoiType, VILLAGE};
use world::blocks::{BlockProps, ItemProps, Property};

pub const DESK: &str = "rmc_test_a:desk";
pub const PLAZA: &str = "rmc_test_a:plaza";
pub const COT: &str = "rmc_test_a:cot";
pub const BURROW: &str = "rmc_test_a:burrow";

pub(crate) fn register(r: &mut Registrar) {
    let blocks = [
        ("desk", BlockProps::of().prop(Property::of("facing", &["north", "south", "west", "east"]))),
        ("plaza", BlockProps::of()),
        ("cot", BlockProps::of().prop(Property::bool("head"))),
        ("burrow", BlockProps::of()),
    ];
    for (path, props) in blocks {
        let b = r.block(path, props, Plain);
        r.block_item(b, ItemProps::of());
    }
    r.poi_type("desk", PoiType::new(1, 1).block(DESK).tag(VILLAGE));
    r.poi_type("plaza", PoiType::new(32, 6).block(PLAZA).tag(VILLAGE));
    r.poi_type("cot", PoiType::new(1, 1).block_state(COT, &[("head", "true")]).tag(VILLAGE));
    r.poi_type("burrow", PoiType::new(1, 1).block(BURROW));
}
