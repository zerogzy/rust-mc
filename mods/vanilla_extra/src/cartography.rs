//! 制图台的菜单（openspec 变更 vanilla-extra-cartography）。
//!
//! 照抄原版 26.3 net/minecraft/world/inventory/CartographyTableMenu.java、world/level/block/CartographyTableBlock.java
//! 改动：写成本项目的 `BlockMenu`；放大、锁住的结果用编号上的标记位表示（原版是 `MAP_POST_PROCESSING` 组件），新地图由引擎在拿走时建。

use modapi::{BlockBehaviour, BlockCtx, BlockId, BlockMenu, Hit, IVec3, Identifier, InteractionResult, Level, MAP_LOCK, MAP_ZOOM, MAX_MAP_SCALE, MenuKey, MenuSlot, MenuType, MoveTo, Player, Registrar, Slot, Stack, Text, map_id};

/// 带编号的地图（`has(DataComponents.MAP_ID)`）。
fn numbered(s: &Stack) -> bool {
    s.name() == "filled_map" && map_id(s.tag) != 0
}

/// 物品标签 `extendable_maps`：只有 `filled_map`。
fn extendable(s: &Stack) -> bool {
    s.name() == "filled_map"
}

fn material(s: &Stack) -> bool {
    matches!(s.name(), "paper" | "map" | "glass_pane")
}

#[derive(Default)]
struct Table {
    /// 地图格里那张图放大到几级、锁没锁；没有这张图是 None。
    data: Option<(u8, bool)>,
    taken: bool,
    /// 上次放声音是哪一刻（`lastSoundTime`）。
    last_sound: Option<u64>,
}

impl BlockMenu for Table {
    fn refresh(&mut self, inputs: &[Slot], lv: &Level) {
        self.data = inputs[0].clone().filter(numbered).and_then(|s| lv.map(s.tag)).map(|m| (m.scale, m.locked));
    }

    fn may_place(&self, input: usize, stack: &Stack) -> bool {
        if input == 0 { numbered(stack) } else { material(stack) }
    }

    /// `setupResultSlot`。
    fn result(&mut self, inputs: &[Slot]) -> Slot {
        let (map, extra) = (inputs[0].clone()?, inputs[1].clone()?);
        let (scale, locked) = self.data?;
        match extra.name() {
            "paper" if extendable(&map) && !locked && scale < MAX_MAP_SCALE => Some(Stack { count: 1, tag: map.tag | MAP_ZOOM, ..map }),
            "glass_pane" if !locked => Some(Stack { count: 1, tag: map.tag | MAP_LOCK, ..map }),
            "map" => map.with(2),
            _ => None,
        }
    }

    fn take(&mut self, inputs: &mut [Slot]) {
        for s in inputs {
            *s = s.clone().and_then(|s| s.with(s.count - 1));
        }
        self.taken = true;
    }

    fn commit(&mut self, c: &mut BlockCtx, pos: IVec3) {
        let now = Some(c.game_time());
        if std::mem::take(&mut self.taken) && self.last_sound != now {
            self.last_sound = now;
            c.sound(pos, Identifier::parse("minecraft:ui.cartography_table.take_result").expect("原版的名字都合法"), 1.0, 1.0);
        }
    }

    fn title(&self) -> Option<Text> {
        Some(Text::translatable("container.cartography_table", &[]))
    }
}

/// `quickMoveStack`：0 地图、1 材料、2 结果，3 到 29 背包，30 到 38 快捷栏。
fn quick_move(index: usize, stack: &Stack) -> Vec<MoveTo> {
    vec![match index {
        2 => MoveTo::new(3, 39, true),
        0 | 1 => MoveTo::new(3, 39, false),
        _ if numbered(stack) => MoveTo::new(0, 1, false),
        _ if material(stack) => MoveTo::new(1, 2, false),
        3..30 => MoveTo::new(30, 39, false),
        _ => MoveTo::new(3, 30, false),
    }]
}

pub fn menu(r: &mut Registrar) -> MenuKey {
    let slots = vec![MenuSlot::input(0, 15, 15), MenuSlot::input(1, 15, 52), MenuSlot::result(145, 39)];
    r.menu_type("cartography_table", MenuType::new(slots, quick_move).standard_inventory_slots(8, 84).block_rule(|| Box::new(Table::default())))
}

/// `CartographyTableBlock`。
pub struct CartographyTable(pub MenuKey);

impl BlockBehaviour for CartographyTable {
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, _: &Player, _: Hit) -> InteractionResult {
        c.open_menu(pos, self.0);
        InteractionResult::Success
    }
}
