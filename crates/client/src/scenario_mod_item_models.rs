//! 模组按一叠物品选模型和颜色的场景测试（openspec 变更 sophisticatedbackpacks-mod，规格 mod-item-models）。
//! 图标（`gui/icons.rs`）、手里、地上、身上画的都从 [`blockitem::look_of`] 取，所以只查它和 [`blockitem::paint_stack`]。

use crate::blockitem::{At, look_of, paint_stack};
use crate::testkit::with_mods;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::{ItemProps, ModDef, Stack};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// 模组记着的数。
static LEVEL: AtomicUsize = AtomicUsize::new(0);

struct Lamp;

impl ItemModel for Lamp {
    fn models(&self) -> Vec<String> {
        vec!["rmc_test_look:item/off".into(), "rmc_test_look:item/on".into()]
    }
    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        ItemLook { parts: vec![ModelPart::new(LEVEL.load(Relaxed), [s.tag, 0xFF_FFFF])], ..ItemLook::default() }
    }
}

static LOOK: ModDef = ModDef {
    id: "rmc_test_look",
    deps: &[],
    init: |r| {
        let lamp = r.item("lamp", ItemProps::of());
        r.register_item_model(lamp, Lamp);
    },
};

// mod-item-models / 按一叠物品选模型和颜色 / 内容变了换模型、两叠两种颜色
#[test]
fn model_and_colors_come_from_the_stack() {
    with_mods(concat!(module_path!(), "::model_and_colors_come_from_the_stack"), &[&LOOK], || {
        world::visual::set_modded(Lamp.models());
        let mut v = world::visual::fallback();
        let start = world::visual::MODDED_START;
        v.alts.resize_with(start + 2, Default::default);
        world::visual::set(v);
        let lamp = |tag| Stack { tag, ..Stack::named("rmc_test_look:lamp", 1).unwrap() };
        let alts = &world::visual::visuals().alts;
        for level in [0, 1] {
            LEVEL.store(level, Relaxed);
            for color in [0xB02E26, 0x3C44AA] {
                assert_eq!(look_of(&lamp(color), false).unwrap().parts, [ModelPart::new(level, [color, 0xFF_FFFF])]);
                for at in [At::Gui, At::Hand, At::Ground] {
                    let p = paint_stack(&lamp(color), false, at).expect("画得出来");
                    assert!(std::ptr::eq(p.look, &alts[start + level]), "第 {level} 个模型");
                    assert_eq!(p.colors, Some([color, 0xFF_FFFF]));
                }
            }
        }
        // 没登记的不受影响
        assert_eq!(look_of(&Stack::named("stone", 1).unwrap(), false), None);
    });
}
