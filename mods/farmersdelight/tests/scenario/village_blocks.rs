//! 场景测试：拉绳子敲钟（openspec 变更 village-blocks，`specs/village-blocks/spec.md`）。
//! 这份规格别的场景在 `crates/sim`、`crates/game`、`crates/server` 的 `tests/scenario/village_blocks.rs`。

use crate::rig::*;
use glam::IVec3;
use modapi::{BellRing, ModDef, Prio};
use sim::level::Event;
use std::cell::RefCell;
use world::{STONE, reg};

thread_local! {
    /// 这条线程上收到的 `BellRing`。
    static RINGS: RefCell<Vec<BellRing>> = const { RefCell::new(Vec::new()) };
}

/// 只记下钟响的模组。
static LISTENER: ModDef = ModDef { id: "rmc_test_bell", deps: &[], init: |r| r.on::<BellRing>(Prio::Normal, |e, _| RINGS.with(|s| s.borrow_mut().push(*e))) };

/// 这一局里 `block.bell.use` 响了几次。
fn heard(r: &Rig) -> usize {
    r.g.lv.events.iter().filter(|e| matches!(e, Event::Sound { name, .. } if name == "block.bell.use")).count()
}

/// 天花板上挂一口钟（`bell` 为假时不挂），下面接三截绳子。返回钟和最底下那截绳子在哪。
fn hang(r: &mut Rig, x: i32, bell: bool) -> (IVec3, IVec3) {
    r.put(STONE, [x, 70, 0]);
    let at = IVec3::new(x, 69, 0);
    if bell {
        let id = reg().with(reg().with(block("bell"), "attachment", "ceiling"), "facing", "north");
        r.put(id, at.to_array());
    }
    for y in [68, 67, 66] {
        r.put(block("rope"), [x, y, 0]);
    }
    let name = |y: i32| reg().block(r.at(IVec3::new(x, y, 0))).name;
    assert_eq!([68, 67, 66].map(name), ["farmersdelight:rope"; 3], "前提：绳子接好了");
    assert_eq!(name(69), if bell { "bell" } else { "air" }, "前提：钟挂没挂着");
    (at, IVec3::new(x, 66, 0))
}

// village-blocks / 给模组的方法 / 拉绳子敲钟
#[test]
fn 拉绳子敲钟() {
    let mut r = Rig::beside(&[&LISTENER]);
    let (bell, rope) = hang(&mut r, 4, true);
    let (_, loose) = hang(&mut r, 12, false);
    RINGS.with(|s| s.borrow_mut().clear());
    r.g.lv.events.clear();

    // 对照：没系着钟的绳子拉了不响
    r.click(loose, None, false);
    assert_eq!((heard(&r), RINGS.with(|s| s.borrow().len())), (0, 0), "上面没有钟");

    r.click(rope, None, false);
    assert_eq!(heard(&r), 1, "响一声");
    assert_eq!(RINGS.with(|s| s.borrow().iter().map(|e| e.pos).collect::<Vec<_>>()), [bell], "发一次 BellRing，位置是钟的位置");
}
