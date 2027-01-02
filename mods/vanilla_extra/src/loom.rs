//! 织布机的菜单（openspec 变更 vanilla-extra-loom）。
//!
//! 照抄原版 26.3 net/minecraft/world/inventory/LoomMenu.java、world/level/block/LoomBlock.java
//! 改动：写成本项目的 `BlockMenu`；图案清单是一张表，不读数据包的 `banner_pattern` 标签；满 6 层时按钮不管用（原版服务端照样出 7 层的）。

use crate::banner::{COLORS, Layer, MAX_PATTERNS, base_color, layers, set_layers};
use modapi::components::{self, Tag as Nbt};
use modapi::{BlockCtx, BlockMenu, IVec3, Identifier, MenuItems, MenuKey, MenuSlot, MenuType, MoveTo, Registrar, Slot, Stack, Text};

/// 不用旗帜图案就能选的（图案标签 `no_item_required`），照标签文件的次序。
pub const NO_ITEM_REQUIRED: [&str; 32] = [
    "square_bottom_left", "square_bottom_right", "square_top_left", "square_top_right", "stripe_bottom", "stripe_top", "stripe_left", "stripe_right", "stripe_center", "stripe_middle",
    "stripe_downright", "stripe_downleft", "small_stripes", "cross", "straight_cross", "triangle_bottom", "triangle_top", "triangles_bottom", "triangles_top", "diagonal_left", "diagonal_up_right",
    "diagonal_up_left", "diagonal_right", "circle", "rhombus", "half_vertical", "half_horizontal", "half_vertical_right", "half_horizontal_bottom", "border", "gradient", "gradient_up",
];

/// 图案标签 `pattern_item/<名字>` 里的那一种。
pub const PATTERN_ITEM: [(&str, &str); 10] = [
    ("creeper", "creeper"),
    ("skull", "skull"),
    ("flower", "flower"),
    ("mojang", "mojang"),
    ("globe", "globe"),
    ("piglin", "piglin"),
    ("flow", "flow"),
    ("guster", "guster"),
    ("field_masoned", "bricks"),
    ("bordure_indented", "curly_border"),
];

/// 染料的颜色（组件 `dye`），是 [`COLORS`] 里第几个。
pub fn dye_color(s: &Stack) -> Option<u8> {
    let color = components::get(s, "minecraft:dye")?;
    COLORS.iter().position(|c| Some(*c) == color.as_str()).map(|i| i as u8)
}

/// `isDyeItem`；物品标签 `loom_dyes` 是 16 种染料。
fn is_dye(s: &Stack) -> bool {
    s.name().ends_with("_dye") && dye_color(s).is_some()
}

/// `isPatternItem`；物品标签 `loom_patterns` 是 10 种旗帜图案。
fn is_pattern(s: &Stack) -> bool {
    s.name().ends_with("_banner_pattern") && components::get(s, "minecraft:provides_banner_patterns").is_some()
}

/// 现在能选的图案（`slotsChanged` 里的 `selectablePatterns`）：服务端的规则和客户端的界面都用它算。
pub fn selectable(inputs: &[Slot]) -> &'static [&'static str] {
    let [Some(_), Some(_), pattern] = inputs else { return &[] };
    let Some(item) = pattern else { return &NO_ITEM_REQUIRED };
    let tag = components::get(item, "minecraft:provides_banner_patterns");
    let name = tag.as_ref().and_then(Nbt::as_str).and_then(|t| t.strip_prefix("#minecraft:pattern_item/"));
    PATTERN_ITEM.iter().find(|p| Some(p.0) == name).map_or(&[], |p| std::slice::from_ref(&p.1))
}

/// 旗上的图案满了。
pub fn is_full(banner: &Slot) -> bool {
    banner.as_ref().is_some_and(|b| layers(b).len() >= MAX_PATTERNS)
}

#[derive(Default)]
struct Loom {
    /// 上次算的时候原料格里的东西。
    seen: Vec<Slot>,
    list: &'static [&'static str],
    selected: Option<usize>,
    /// 照上面这些算好的结果：每刻都有人来问，写一次组件要抢全进程的锁。
    out: Option<Slot>,
    taken: bool,
    /// 上次放声音是哪一刻（`lastSoundTime`）。
    last_sound: Option<u64>,
}

impl Loom {
    /// `slotsChanged`
    fn changed(&mut self, inputs: &[Slot]) {
        let old = self.selected.and_then(|i| self.list.get(i));
        self.out = None;
        self.seen = inputs.to_vec();
        self.list = selectable(inputs);
        self.selected = match self.list {
            _ if is_full(&inputs[0]) => None,
            [_] => Some(0),
            l => old.and_then(|o| l.iter().position(|p| p == o)),
        };
    }
}

/// `setupResultSlot`
fn output(inputs: &[Slot], pattern: Option<&&'static str>) -> Slot {
    let (banner, dye) = (inputs[0].as_ref()?, inputs[1].as_ref()?);
    let layer = Layer::new(pattern?, COLORS[dye_color(dye)? as usize])?;
    let mut out = Stack { count: 1, ..banner.clone() };
    let mut all = layers(banner);
    all.push(layer);
    set_layers(&mut out, &all);
    Some(out)
}

impl BlockMenu for Loom {
    fn may_place(&self, input: usize, stack: &Stack) -> bool {
        match input {
            0 => base_color(stack).is_some(),
            1 => is_dye(stack),
            _ => is_pattern(stack),
        }
    }

    fn result(&mut self, inputs: &[Slot]) -> Slot {
        if self.seen != inputs {
            self.changed(inputs);
        }
        let pattern = self.selected.and_then(|i| self.list.get(i));
        self.out.get_or_insert_with(|| output(inputs, pattern)).clone()
    }

    /// 旗帜图案不用掉。
    fn take(&mut self, inputs: &mut [Slot]) {
        for s in &mut inputs[..2] {
            *s = s.as_ref().and_then(|s| s.with(s.count - 1));
        }
        self.taken = true;
    }

    /// `clickMenuButton`
    fn button(&mut self, id: i32, items: &mut MenuItems) {
        let Some(i) = usize::try_from(id).ok().filter(|i| *i < self.list.len()) else { return };
        if !is_full(&items.inputs[0]) {
            (self.selected, self.out) = (Some(i), None);
        }
    }

    fn commit(&mut self, c: &mut BlockCtx, pos: IVec3) {
        let now = Some(c.game_time());
        if std::mem::take(&mut self.taken) && self.last_sound != now {
            self.last_sound = now;
            c.sound(pos, Identifier::parse("minecraft:ui.loom.take_result").expect("原版的名字都合法"), 1.0, 1.0);
        }
    }

    fn title(&self) -> Option<Text> {
        Some(Text::translatable("container.loom", &[]))
    }

    /// `selectedBannerPatternIndex`：一个字节，-1 是没选。
    fn extra(&self) -> Vec<u8> {
        vec![self.selected.map_or(-1, |i| i as i8) as u8]
    }
}

/// `quickMoveStack`：0 旗帜、1 染料、2 图案、3 结果，4 到 30 背包，31 到 39 快捷栏。
fn quick_move(index: usize, stack: &Stack) -> Vec<MoveTo> {
    vec![match index {
        3 => MoveTo::new(4, 40, true),
        0..3 => MoveTo::new(4, 40, false),
        _ if base_color(stack).is_some() => MoveTo::new(0, 1, false),
        _ if is_dye(stack) => MoveTo::new(1, 2, false),
        _ if is_pattern(stack) => MoveTo::new(2, 3, false),
        4..31 => MoveTo::new(31, 40, false),
        _ => MoveTo::new(4, 31, false),
    }]
}

pub fn menu(r: &mut Registrar) -> MenuKey {
    let slots = vec![MenuSlot::input(0, 13, 26), MenuSlot::input(1, 33, 26), MenuSlot::input(2, 23, 45), MenuSlot::result(143, 57)];
    r.menu_type("loom", MenuType::new(slots, quick_move).standard_inventory_slots(8, 84).pickup_all_result().block_rule(|| Box::new(Loom::default())))
}
