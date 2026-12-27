//! 饰品栏（`curios`）：背饰、腰带、护符三格，手臂、腿部、吉利服三格（openspec 变更 curios-mod，`specs/curios`）。
//!
//! 外观、按钮、格子怎么排照 Curios 18.0.0-beta.2（LGPL-3.0-or-later，见 `LICENSE-*.txt`）的 `top/theillusivec4/curios/client/gui/CuriosScreen`、
//! `common/inventory/container/CuriosMenu`，代码按本项目的接口写。
//! 和原件不同：格子写死这十格，不读数据包；没有属性加成、装饰格；护符里的指南针、时钟、地图直接显示在左上角（[`hud`]）。
//!
//! 别的模组的东西放得进哪一格由它们用 `Registrar::slot_items` 声明；枪、背包、WarBorn 还写在引擎里，按格子的 id 认
//! （`game::extra::fits`），搬成模组时改成声明。

mod hud;
mod panel;

use modapi::client::event::{ClientEvents, ClientTickPost};
use modapi::client::{ClientRegistrar, FOOD_LEVEL, KeyMapping};
use modapi::{ModDef, Prio, Registrar, SlotType, Stack};

/// 饰品栏。
pub static MOD: ModDef = ModDef { id: "curios", deps: &[], init };

macro_rules! resources {
    ($($n:literal)*) => {
        /// 自带的贴图和文字。
        pub static RESOURCES: &[(&str, &[u8])] = &[$((concat!("assets/curios/", $n), include_bytes!(concat!("../assets/curios/", $n)).as_slice())),*];
    };
}
resources! {
    "lang/zh_cn.json" "lang/en_us.json"
    "textures/gui/curios/inventory.png" "textures/gui/sprites/button.png" "textures/gui/sprites/button_highlighted.png"
    "textures/slot/empty_back_slot.png" "textures/slot/empty_belt_slot.png" "textures/slot/empty_charm_slot.png" "textures/slot/empty_curio_slot.png"
}

/// 一共几格。
pub const COUNT: usize = 10;
/// 护符格的 id。
pub const CHARM: &str = "curios:charm";

/// USB HID 用法码：G。
const G: i32 = 10;

fn item(id: modapi::BlockId) -> &'static str {
    Stack::new(id, 1).name()
}

fn init(r: &mut Registrar) {
    r.player_slots(SlotType::new("back").fits(|i| item(i) == "elytra").wings());
    r.player_slots(SlotType::new("belt"));
    r.player_slots(SlotType::new("charm").count(3).fits(|i| matches!(item(i), "compass" | "clock" | "filled_map")));
    for path in ["arms", "legs", "ghillie_hood", "ghillie_top", "ghillie_pants"] {
        r.player_slots(SlotType::new(path));
    }

    let key = r.register_key_mapping(KeyMapping::new("key.curios.open", G, "curios:curios"));
    r.register_side_panel(panel::Curios { key: key.clone() });
    r.register_layer_above(FOOD_LEVEL, "curios:charms", |g, ctx| hud::draw(g, ctx.player));
    let screens = r.screens();
    r.on_client::<ClientTickPost>(Prio::Normal, move |t| {
        while key.consume_click() {
            if t.in_world {
                screens.open_side_panel();
            }
        }
    });
}
