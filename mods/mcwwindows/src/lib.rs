//! Macaw 的窗户（`mcwwindows`）：照 26.3 NeoForge 版 2.4.3 的 jar 移植（design.md D10，`specs/mcwwindows`）。
//!
//! 注册的内容照 jar 里 `BlockInit`、`ItemInit`、`TabInit` 的顺序，数据在 [`table`]；方块类在 [`classes`]。
//! 贴图、模型、语言文件、配方这些从 `run/mods/` 里的 jar 读（mod-resources），不在这里。

pub mod classes;
pub mod table;

use modapi::{BlockKey, BlockProps, CreativeTab, GRAY, HoverText, ItemBehaviour, ItemKey, ItemProps, ModDef, Push, Registrar, Stack};
use std::collections::HashMap;

/// `Hammer`、`Key`、`ToolTip`：三个类都只重写了 `appendHoverText`，加一行灰色的翻译文字。换样式、上锁写在窗户方块里。
struct ToolTip(&'static str);

impl ItemBehaviour for ToolTip {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable(self.0, GRAY);
    }
}

/// 窗户模组。
pub static MOD: ModDef = ModDef { id: "mcwwindows", deps: &[], init };

/// 注册 346 个方块、351 个物品和创造模式物品页 `mcwwindows:mcwwindows`（标题 `itemGroup.mcwwindows`）。
pub fn init(r: &mut Registrar) {
    // 资源和数据从 run/mods/ 里的 jar 读，移植时对照的是 2.4.3
    r.resources_from_jar("2.4.3");
    let mut blocks: HashMap<&str, BlockKey> = HashMap::with_capacity(table::BLOCKS.len());
    // 表里的先后和 jar 登记的正好相反（见 table 的说明），倒着走
    for d in table::BLOCKS.iter().rev() {
        let mut p = BlockProps::of().map_color(d.map_color).sound(d.sound).strength(d.hardness, d.resistance);
        if d.tool {
            p = p.requires_correct_tool_for_drops();
        }
        if d.no_occlusion {
            p = p.no_occlusion();
        }
        if d.popped {
            p = p.push_reaction(Push::Pop);
        }
        blocks.insert(d.name, classes::register(r, d.name, p, d.class));
    }
    // 物品都是 `new Item.Properties().setId(...)`，没有别的属性；翻译键是 item.mcwwindows.<路径>
    let mut items: HashMap<&str, ItemKey> = HashMap::with_capacity(table::ITEMS.len());
    for &name in &table::ITEMS {
        let key = match blocks.get(name) {
            Some(&b) => r.block_item(b, ItemProps::of()),
            None => match name {
                "hammer" => r.item_with(name, ItemProps::of(), ToolTip("mcwwindows.hammer.desc")),
                "key" => r.item_with(name, ItemProps::of(), ToolTip("mcwwindows.key.desc")),
                "window_base" | "window_half_bar_base" | "window_centre_bar_base" => r.item_with(name, ItemProps::of(), ToolTip("mcwwindows.crafting.desc")),
                _ => r.item(name, ItemProps::of()),
            },
        };
        items.insert(name, key);
    }
    let inv = |name: &str| items[name].item;
    r.creative_tab("mcwwindows", CreativeTab { title: "itemGroup.mcwwindows".into(), icon: inv(table::TAB_ICON), items: table::TAB.iter().map(|n| inv(n)).collect() });
}
