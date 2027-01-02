//! 登记方块、方块实体和物品（`AbstractComputerBlock`、`ComputerBlock`、`PocketComputerItem`）。

use modapi::dir::{DOWN, N, facing_of};
use modapi::{
    BlockBehaviour, BlockCtx, BlockEntity, BlockEntityType, BlockId, BlockProps, Cmd, ComparatorCtx, CreativeTab, Hit, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, PlaceCtx, Player,
    Property, Push, Registrar, Slot, SoundType, Stack, reg,
};

use crate::host::{self, Unit};
use crate::server::Host;

const GRAY: u32 = 0xFFAA_AAAA;

/// 登记出来的物品。
#[derive(Clone, Copy)]
pub struct Items {
    pub pocket: ItemKey,
}

struct Computer(Host);

/// 问的那格在 `d` 的反方向：电脑朝那面给多少红石。
fn signal(c: &ComparatorCtx, state: BlockId, pos: IVec3, d: usize) -> u8 {
    c.data::<Unit>(pos).map_or(0, |u| u.out.0[host::to_local(facing_of(state), d ^ 1)])
}

impl BlockBehaviour for Computer {
    fn use_without_item(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, player: &Player, _: Hit) -> InteractionResult {
        if !host::opens(player) {
            return InteractionResult::Pass;
        }
        let h = self.0.clone();
        c.cmd(Cmd::edit(move |cx| h.open_block(pos, cx)));
        InteractionResult::Success
    }

    /// 正面朝着放的人。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let d = c.horizontal_direction() ^ 1;
        Some(reg().with(c.default, "facing", modapi::dir::DIR_NAMES[if d == DOWN { N } else { d }]))
    }

    /// 战利品表：有名字或者有编号，创造模式敲掉也掉一个。
    fn player_will_destroy(&self, c: &mut BlockCtx, _: BlockId, pos: IVec3, creative: bool) {
        let b = c.edits().lv.entities.get(&pos);
        let keep = b.is_some_and(|b| !b.title.is_empty() || b.extra.get::<Unit>().is_some_and(|u| u.id.is_some()));
        if let Some(s) = host::stack_of(b).filter(|_| creative && keep) {
            c.drop(pos, s);
        }
    }

    fn is_signal_source(&self, _: &modapi::StateView) -> bool {
        true
    }

    fn get_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, d: usize) -> u8 {
        signal(c, state, pos, d)
    }

    fn get_direct_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, d: usize) -> u8 {
        signal(c, state, pos, d)
    }

    fn get_bundled_signal(&self, c: &ComparatorCtx, state: BlockId, pos: IVec3, side: usize) -> u16 {
        c.data::<Unit>(pos).map_or(0, |u| u.out.1[host::to_local(facing_of(state), side)])
    }

    fn get_clone_item_stack(&self, _: BlockId, entity: Option<&BlockEntity>) -> Slot {
        host::stack_of(entity)
    }
}

/// 没起名字的写上几号（`AbstractComputerItem.appendHoverText`）。
fn hover(s: &Stack, t: &mut HoverText) {
    if let (Some(id), true) = (host::item_state(s).0, s.title().is_empty()) {
        t.translatable_args("gui.computercraft.tooltip.computer_id", &[&id.to_string()], GRAY);
    }
}

struct ComputerItem;
impl ItemBehaviour for ComputerItem {
    /// 带编号、名字的放下去还是那一台。
    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, pos: IVec3, s: &Stack) {
        host::placed(c.edits(), pos, s);
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        hover(s, t);
    }
}

struct Pocket(Host);
impl ItemBehaviour for Pocket {
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let (h, off) = (self.0.clone(), u.offhand());
        u.cmd(Cmd::edit(move |cx| h.open_pocket(off, cx)));
        InteractionResult::Success
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        hover(s, t);
    }
}

pub fn register(r: &mut Registrar, h: &Host) -> Items {
    // 和 CC 的高级电脑一样，声音换成动力铁轨的；金色 = MapColor.GOLD
    let props = BlockProps::of()
        .strength(2.0, 2.0)
        .sound(SoundType::METAL)
        .map_color(30)
        .push_reaction(Push::Block)
        .prop(Property::of("facing", &["north", "south", "west", "east"]))
        .prop(Property::of("state", &["off", "on", "blinking"]));
    let block = r.block("system_computer", props, Computer(h.clone()));
    r.block_entity("system_computer", BlockEntityType::new(vec![block], 9, "").not_container().data::<Unit>().copies_components().ticker(host::tick));
    let item = r.block_item_with(block, ItemProps::of().stacks_to(1), ComputerItem);
    let pocket = r.item_with("system_pocket_computer", ItemProps::of().stacks_to(1), Pocket(h.clone()));
    r.creative_tab("main", CreativeTab { title: "itemGroup.cc_system_devices".into(), icon: pocket.item, items: vec![item.item, pocket.item] });
    Items { pocket }
}
