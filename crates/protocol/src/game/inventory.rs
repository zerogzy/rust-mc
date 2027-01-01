//! 容器和背包：打开关闭界面、格子内容、点击。
//!
//! 和原版不一样的地方：
//! - `ServerboundContainerClick` 的 `changed_slots`、`carried_item` 在 26.3 里是 `HashedStack`
//!   （物品加组件的散列，省流量也防客户端塞任意组件）。这里不做散列，直接发 [`ItemStack`]：
//!   线上格式是自己的，服务端拿到物品堆直接和自己算的比，不一样就整份重发。
//! - `changed_slots` 原版是 `Int2ObjectMap`，这里是按发送次序的表，同一个格子出现两次是错误。
//! - 菜单类型是 `menu` 注册表里的编号，`RecipeDisplayId` 是一个 `i32`。
//! - 原版写成 `short` 的字段（格子号、数据项编号和值）类型就是 `i16`；`button_num` 原版是 `byte`，这里 `u8`。

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::AddGamePacket;
use crate::buf::CodecError;
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use net::Bytes;

const PLAYER_ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);

/// 一个界面最多多少个格子。原版 `OPTIONAL_LIST_STREAM_CODEC` 没有上限。
pub const MAX_CONTAINER_SLOTS: usize = 4096;
/// 打开界面时带的数据最多多少字节：每格几个字节，照格子的上限留够。
pub const MAX_OPEN_DATA: usize = 32 << 10;

game_packet! {
    /// 打开一个容器界面。`type` 是 `menu` 注册表里的编号。
    "minecraft:open_screen" ClientboundOpenScreen {
        container_id: i32 = VAR_INT,
        ty: u32 = VAR_U32,
        title: Component = COMPONENT,
    }
}

game_packet! {
    /// 打开一个容器界面，带上客户端画它要用的东西（NeoForge 的 `AdvancedOpenScreenPayload`）。
    /// `data` 的内容见 `server::sync::inventory::write_menu`。
    "neoforge:advanced_open_screen" ClientboundAdvancedOpenScreen {
        container_id: i32 = VAR_INT,
        title: Component = COMPONENT,
        data: Bytes = bytes(MAX_OPEN_DATA),
    }
    size(p) { 32 + p.data.len() }
}

game_packet! {
    /// 服务端关掉界面。
    "minecraft:container_close" ClientboundContainerClose {
        container_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 整个界面的内容，加鼠标上拿着的。
    "minecraft:container_set_content" ClientboundContainerSetContent {
        container_id: i32 = VAR_INT,
        state_id: i32 = VAR_INT,
        items: Vec<ItemStack> = list_max(ITEM_STACK, MAX_CONTAINER_SLOTS),
        carried_item: ItemStack = ITEM_STACK,
    }
    size(p) { 16 + p.items.len() * 8 }
}

game_packet! {
    /// 界面里的一个数（熔炉进度、附魔台的等级等）。
    "minecraft:container_set_data" ClientboundContainerSetData {
        container_id: i32 = VAR_INT,
        id: i16 = SHORT,
        value: i16 = SHORT,
    }
}

game_packet! {
    /// 一个格子的内容。
    "minecraft:container_set_slot" ClientboundContainerSetSlot {
        container_id: i32 = VAR_INT,
        state_id: i32 = VAR_INT,
        slot: i16 = SHORT,
        item_stack: ItemStack = ITEM_STACK,
    }
}

game_packet! {
    /// 鼠标上拿着的物品。
    "minecraft:set_cursor_item" ClientboundSetCursorItem {
        contents: ItemStack = ITEM_STACK,
    }
}

game_packet! {
    /// 玩家背包的一个格子（不经过打开的界面）。
    "minecraft:set_player_inventory" ClientboundSetPlayerInventory {
        slot: i32 = VAR_INT,
        contents: ItemStack = ITEM_STACK,
    }
}

game_packet! {
    /// 点了界面里的按钮（附魔台的选项、织布机的图案等）。
    "minecraft:container_button_click" ServerboundContainerButtonClick {
        container_id: i32 = VAR_INT,
        button_id: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `ContainerInput`（旧版本叫 `ClickType`）。
    ContainerInput / ContainerInputCodec { Pickup, QuickMove, Swap, Clone, Throw, QuickCraft, PickupAll }
}
pub const CONTAINER_INPUT: ContainerInputCodec = ContainerInputCodec;

/// 照 `ServerboundContainerClickPacket.SLOTS_STREAM_CODEC`：（格子号，客户端预测的内容）。
fn changed_slots() -> impl StreamCodec<Value = Vec<(i16, ItemStack)>> {
    let unique = |v: &[(i16, ItemStack)]| match v.iter().enumerate().find(|(n, e)| v[..*n].iter().any(|p| p.0 == e.0)) {
        Some((_, e)) => Err(CodecError(format!("格子 {} 出现了两次", e.0))),
        None => Ok(()),
    };
    let entry = || {
        of(
            |o, v: &(i16, ItemStack)| {
                o.write_short(v.0);
                ITEM_STACK.encode(o, &v.1)
            },
            |i| Ok((i.read_short()?, ITEM_STACK.decode(i)?)),
        )
    };
    let (enc, dec) = (list_max(entry(), ServerboundContainerClick::MAX_SLOT_COUNT), list_max(entry(), ServerboundContainerClick::MAX_SLOT_COUNT));
    of(
        move |o, v: &Vec<(i16, ItemStack)>| {
            unique(v)?;
            enc.encode(o, v)
        },
        move |i| {
            let v = dec.decode(i)?;
            unique(&v)?;
            Ok(v)
        },
    )
}

game_packet! {
    /// 在界面里点了一下。`changed_slots`、`carried_item` 是客户端预测的结果，服务端算出来不一样就重发。
    "minecraft:container_click" ServerboundContainerClick {
        container_id: i32 = VAR_INT,
        state_id: i32 = VAR_INT,
        /// 点在界面外面是 [`ServerboundContainerClick::SLOT_CLICKED_OUTSIDE`]。
        slot_num: i16 = SHORT,
        button_num: u8 = BYTE,
        container_input: ContainerInput = CONTAINER_INPUT,
        changed_slots: Vec<(i16, ItemStack)> = changed_slots(),
        carried_item: ItemStack = ITEM_STACK,
    }
}

impl ServerboundContainerClick {
    /// `changed_slots` 最多多少项。
    pub const MAX_SLOT_COUNT: usize = 128;
    /// 照 `AbstractContainerMenu.SLOT_CLICKED_OUTSIDE`。
    pub const SLOT_CLICKED_OUTSIDE: i16 = -999;
}

game_packet! {
    /// 玩家关掉界面。
    "minecraft:container_close" ServerboundContainerClose {
        container_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 在配方书里点了一个配方。`recipe` 是 `RecipeDisplayId` 的编号。
    "minecraft:place_recipe" ServerboundPlaceRecipe {
        container_id: i32 = VAR_INT,
        recipe: i32 = VAR_INT,
        use_max_items: bool = BOOL,
    }
}

game_packet! {
    /// 铁砧里改名字。原版 `readUtf()` 的上限，超过 50 个字符由铁砧那边拒绝。
    "minecraft:rename_item" ServerboundRenameItem {
        name: String = STRING_UTF8,
    }
}

game_packet! {
    /// 创造模式往格子里放物品。能不能放由服务端查。
    "minecraft:set_creative_mode_slot" ServerboundSetCreativeModeSlot {
        slot_num: i16 = SHORT,
        item_stack: ItemStack = ITEM_STACK,
    }
}

/// 和菜单动作排在同一条可靠队伍里，分片收全才允许使用这版下标。
pub const RECIPE_PART: usize = 32 << 10;

game_packet! {
    /// 服务端已经展开材料标签的配方表。
    "rmc:recipes" ClientboundRecipes {
        revision: u32 = VAR_U32,
        offset: u32 = VAR_U32,
        total: u32 = VAR_U32,
        data: Bytes = bytes(RECIPE_PART),
    }
    size(p) { 16 + p.data.len() }
}

game_packet! {
    /// 此包之后的动作使用这一版配方下标。
    "rmc:recipe_revision" ServerboundRecipeRevision {
        revision: u32 = VAR_U32,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundOpenScreen>(PLAYER_ACTION)
        .add::<ClientboundAdvancedOpenScreen>(PLAYER_ACTION)
        .add::<ClientboundContainerClose>(PLAYER_ACTION)
        .add::<ClientboundContainerSetContent>(PLAYER_ACTION)
        .add::<ClientboundContainerSetData>(PLAYER_ACTION)
        .add::<ClientboundContainerSetSlot>(PLAYER_ACTION)
        .add::<ClientboundSetCursorItem>(PLAYER_ACTION)
        .add::<ClientboundSetPlayerInventory>(PLAYER_ACTION)
        .add::<ClientboundRecipes>(PLAYER_ACTION.compress())
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundContainerButtonClick>(PLAYER_ACTION)
        .add::<ServerboundContainerClick>(PLAYER_ACTION)
        .add::<ServerboundContainerClose>(PLAYER_ACTION)
        .add::<ServerboundPlaceRecipe>(PLAYER_ACTION)
        .add::<ServerboundRenameItem>(PLAYER_ACTION)
        .add::<ServerboundSetCreativeModeSlot>(PLAYER_ACTION)
        .add::<ServerboundRecipeRevision>(PLAYER_ACTION)
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| world::id::Identifier::parse(s).expect("写死的名字");
    let sword = ItemStack {
        item: 900,
        count: 1,
        components: vec![
            (id("minecraft:damage"), net::Bytes::from_static(&[0x7f, 0x01])),
            (id("minecraft:custom_name"), net::Bytes::from_static("斩龙剑".as_bytes())),
        ],
    };
    let stone = ItemStack::new(1, 64);
    vec![
        s2c(ClientboundRecipes { revision: 1, offset: 0, total: 3, data: Bytes::from_static(b"abc") }),
        c2s(ServerboundRecipeRevision { revision: 1 }),
        s2c(ClientboundOpenScreen { container_id: 3, ty: 2, title: Component::translatable("container.chest") }),
        s2c(ClientboundOpenScreen { container_id: i32::MAX, ty: u32::MAX, title: Component::literal("我的箱子") }),
        s2c(ClientboundAdvancedOpenScreen { container_id: 7, title: Component::literal(""), data: net::Bytes::from_static(&[2, 9, 0, 1]) }),
        s2c(ClientboundContainerClose { container_id: 3 }),
        s2c(ClientboundContainerSetContent {
            container_id: 3,
            state_id: 17,
            items: vec![stone.clone(), ItemStack::EMPTY, sword.clone(), ItemStack::new(u32::MAX, i32::MAX)],
            carried_item: ItemStack::EMPTY,
        }),
        s2c(ClientboundContainerSetContent { container_id: 0, state_id: -1, items: Vec::new(), carried_item: sword.clone() }),
        s2c(ClientboundContainerSetData { container_id: 3, id: i16::MAX, value: i16::MIN }),
        s2c(ClientboundContainerSetSlot { container_id: -1, state_id: 18, slot: -1, item_stack: sword.clone() }),
        s2c(ClientboundContainerSetSlot { container_id: 3, state_id: 0, slot: 40, item_stack: ItemStack::EMPTY }),
        s2c(ClientboundSetCursorItem { contents: stone.clone() }),
        s2c(ClientboundSetCursorItem { contents: ItemStack::EMPTY }),
        s2c(ClientboundSetPlayerInventory { slot: 35, contents: sword.clone() }),
        s2c(ClientboundSetPlayerInventory { slot: 0, contents: ItemStack::EMPTY }),
        c2s(ServerboundContainerButtonClick { container_id: 3, button_id: -2 }),
        c2s(ServerboundContainerClick {
            container_id: 3,
            state_id: 18,
            slot_num: 12,
            button_num: 1,
            container_input: ContainerInput::PickupAll,
            changed_slots: vec![(12, ItemStack::EMPTY), (i16::MAX, sword.clone()), (-1, stone.clone())],
            carried_item: stone.clone(),
        }),
        c2s(ServerboundContainerClick {
            container_id: 0,
            state_id: 0,
            slot_num: ServerboundContainerClick::SLOT_CLICKED_OUTSIDE,
            button_num: u8::MAX,
            container_input: ContainerInput::Pickup,
            changed_slots: Vec::new(),
            carried_item: ItemStack::EMPTY,
        }),
        c2s(ServerboundContainerClose { container_id: 3 }),
        c2s(ServerboundPlaceRecipe { container_id: 3, recipe: i32::MAX, use_max_items: true }),
        c2s(ServerboundPlaceRecipe { container_id: 0, recipe: 0, use_max_items: false }),
        c2s(ServerboundRenameItem { name: "斩龙剑 ⚔".into() }),
        c2s(ServerboundRenameItem { name: String::new() }),
        c2s(ServerboundSetCreativeModeSlot { slot_num: 36, item_stack: sword }),
        c2s(ServerboundSetCreativeModeSlot { slot_num: -1, item_stack: ItemStack::EMPTY }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::{ByteReader, FriendlyByteBuf};

    #[test]
    fn 改动的格子不能重复也不能超过上限() {
        let c = changed_slots();
        let mut o = FriendlyByteBuf::new();
        assert!(c.encode(&mut o, &vec![(1, ItemStack::EMPTY), (2, ItemStack::EMPTY), (1, ItemStack::new(1, 1))]).is_err());
        let many: Vec<_> = (0..=ServerboundContainerClick::MAX_SLOT_COUNT as i16).map(|n| (n, ItemStack::EMPTY)).collect();
        assert!(c.encode(&mut FriendlyByteBuf::new(), &many).is_err());
        assert!(c.encode(&mut FriendlyByteBuf::new(), &many[1..].to_vec()).is_ok());

        // 两项都是格子 5：个数 2，（short 5，空物品）两遍。
        let twice = [2, 0, 5, 0, 0, 5, 0];
        assert!(c.decode(&mut ByteReader::new(&twice)).is_err());
        let ok = [2, 0, 5, 0, 0, 6, 0];
        assert_eq!(c.decode(&mut ByteReader::new(&ok)).unwrap(), vec![(5, ItemStack::EMPTY), (6, ItemStack::EMPTY)]);
    }
}
