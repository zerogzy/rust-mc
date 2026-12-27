//! 方块的改动和方块实体。

use net::Bytes;

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::{AddGamePacket, GamePacket};
use crate::buf::CodecError;
use crate::codec::{StreamCodec, of};
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

/// 不和整列区块走一条通道：改动和挖放的确认不能排在几十 KB 的区块后面。哪个新哪个旧看 `chunk_batch_start` 的 `seq`。
const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);
const ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);
/// 打开编辑界面的和方块实体走一条通道：上面原来的字要先到。
const CHUNK: PacketSpec = PacketSpec::on(PacketChannel::Chunk);

game_packet! {
    /// 一格方块变了。
    "minecraft:block_update" ClientboundBlockUpdate {
        pos: BlockPos = BLOCK_POS,
        block_state: u32 = BLOCK_STATE,
    }
}

/// 一个分段里几格方块一起变。照 `ClientboundSectionBlocksUpdatePacket`。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundSectionBlocksUpdate {
    /// 分段坐标（方块坐标除以 16）。
    pub section_pos: [i32; 3],
    /// 分段里的位置，照 `SectionPos.sectionRelativePos`：`x << 8 | z << 4 | y`。和 `states` 一样长。
    pub positions: Vec<u16>,
    pub states: Vec<u32>,
}

impl ClientboundSectionBlocksUpdate {
    /// 一个分段 4096 格。
    pub const MAX_CHANGES: usize = 4096;

    /// 每一处改动的方块坐标和新状态，照 `runUpdates`。
    pub fn updates(&self) -> impl Iterator<Item = (BlockPos, u32)> + '_ {
        let [sx, sy, sz] = self.section_pos;
        self.positions.iter().zip(&self.states).map(move |(&p, &s)| {
            let p = p as i32;
            ([sx * 16 + (p >> 8 & 15), sy * 16 + (p & 15), sz * 16 + (p >> 4 & 15)], s)
        })
    }
}

impl GamePacket for ClientboundSectionBlocksUpdate {
    const ID: &'static str = "minecraft:section_blocks_update";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                if v.positions.len() != v.states.len() || v.positions.len() > Self::MAX_CHANGES {
                    return Err(CodecError(format!("{} 个位置、{} 个状态", v.positions.len(), v.states.len())));
                }
                v.section_pos.iter().for_each(|c| o.write_var_int(*c));
                o.write_count(v.positions.len())?;
                for (p, s) in v.positions.iter().zip(&v.states) {
                    if *p > 4095 {
                        return Err(CodecError(format!("分段里没有位置 {p}")));
                    }
                    o.write_var_long((*s as i64) << 12 | *p as i64);
                }
                Ok(())
            },
            |i| {
                let section_pos = [i.read_var_int()?, i.read_var_int()?, i.read_var_int()?];
                let n = i.read_count_max(Self::MAX_CHANGES)?;
                let (mut positions, mut states) = (Vec::with_capacity(n), Vec::with_capacity(n));
                for _ in 0..n {
                    let packed = i.read_var_long()?;
                    let state = u32::try_from(packed >> 12).map_err(|_| CodecError::new("方块状态超出范围"))?;
                    positions.push((packed & 4095) as u16);
                    states.push(state);
                }
                Ok(ClientboundSectionBlocksUpdate { section_pos, positions, states })
            },
        )
    }

    fn size_hint(&self) -> usize {
        16 + self.positions.len() * 4
    }
}

game_packet! {
    /// 方块实体给客户端的数据变了。
    "minecraft:block_entity_data" ClientboundBlockEntityData {
        pos: BlockPos = BLOCK_POS,
        /// `block_entity_type` 注册表里的编号。
        ty: u32 = VAR_U32,
        tag: Bytes = DATA,
    }
    size(p) { 16 + p.tag.len() }
}

game_packet! {
    /// 方块事件（箱子开合、活塞、音符盒）。
    "minecraft:block_event" ClientboundBlockEvent {
        pos: BlockPos = BLOCK_POS,
        b0: u8 = BYTE,
        b1: u8 = BYTE,
        /// `block` 注册表里的编号。
        block: u32 = VAR_U32,
    }
}

game_packet! {
    /// 服务端确认到第几次挖放了，客户端可以丢掉这之前的预测。
    "minecraft:block_changed_ack" ClientboundBlockChangedAck {
        sequence: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `SignTextSlot`，编号照原版。
    SignTextSlot / SignTextSlotCodec { Back, Front }
}

game_packet! {
    /// 打开告示牌的编辑界面。
    "minecraft:open_sign_editor" ClientboundOpenSignEditor {
        pos: BlockPos = BLOCK_POS,
        slot: SignTextSlot = SignTextSlotCodec,
    }
}

wire_enum! {
    /// 不是容器的整页界面。
    PageKind / PageKindCodec { Paint, Name, Text, Config, Print, Computer }
}

game_packet! {
    /// 打开一个整页的界面：门垫画画、起名、黑板写字、螺丝刀设置、武器打印机（openspec 变更 net-screens D1）。
    "rmc:open_page" ClientboundOpenPage {
        pos: BlockPos = BLOCK_POS,
        page: PageKind = PageKindCodec,
    }
}

game_packet! {
    /// 打开 CC 电脑的终端（openspec 变更 net-computers D2）。
    "rmc:open_cc" ClientboundOpenCc {
        /// 口袋电脑没有方块，这里是 0。
        pos: BlockPos = BLOCK_POS,
        /// 第几台电脑。
        id: u32 = VAR_U32,
        pocket: bool = BOOL,
    }
}

/// 告示牌一行最多多少个字符，照 `ServerboundSignUpdatePacket.MAX_STRING_LENGTH`。
pub const MAX_SIGN_LINE: usize = 384;

fn sign_lines() -> impl StreamCodec<Value = [String; 4]> {
    of(
        |o, v: &[String; 4]| v.iter().try_for_each(|l| o.write_utf_max(l, MAX_SIGN_LINE)),
        |i| {
            Ok([
                i.read_utf_max(MAX_SIGN_LINE)?,
                i.read_utf_max(MAX_SIGN_LINE)?,
                i.read_utf_max(MAX_SIGN_LINE)?,
                i.read_utf_max(MAX_SIGN_LINE)?,
            ])
        },
    )
}

game_packet! {
    /// 告示牌写完了。
    "minecraft:sign_update" ServerboundSignUpdate {
        pos: BlockPos = BLOCK_POS,
        lines: [String; 4] = sign_lines(),
        slot: SignTextSlot = SignTextSlotCodec,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundBlockUpdate>(WORLD)
        .add::<ClientboundSectionBlocksUpdate>(WORLD)
        .add::<ClientboundBlockEntityData>(WORLD)
        .add::<ClientboundBlockEvent>(WORLD)
        .add::<ClientboundBlockChangedAck>(WORLD)
        .add::<ClientboundOpenSignEditor>(CHUNK)
        .add::<ClientboundOpenPage>(CHUNK)
        .add::<ClientboundOpenCc>(CHUNK)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundSignUpdate>(ACTION)
}

pub(super) fn samples() -> Vec<Sample> {
    vec![
        s2c(ClientboundBlockUpdate { pos: [-5, 70, 9], block_state: 12345 }),
        s2c(ClientboundSectionBlocksUpdate {
            section_pos: [-1, -4, 117_187],
            positions: vec![0, 4095, 0x1a7],
            states: vec![0, u32::MAX >> 13, 9],
        }),
        s2c(ClientboundSectionBlocksUpdate { section_pos: [0, 0, 0], positions: vec![], states: vec![] }),
        s2c(ClientboundBlockEntityData { pos: [1, 2, 3], ty: 7, tag: Bytes::from_static(b"\x00tag") }),
        s2c(ClientboundBlockEvent { pos: [1, -60, 3], b0: 1, b1: 255, block: 181 }),
        s2c(ClientboundBlockChangedAck { sequence: 41 }),
        s2c(ClientboundOpenSignEditor { pos: [8, 64, 8], slot: SignTextSlot::Front }),
        s2c(ClientboundOpenPage { pos: [-8, 64, 8], page: PageKind::Print }),
        s2c(ClientboundOpenCc { pos: [0; 3], id: 70_000, pocket: true }),
        c2s(ServerboundSignUpdate {
            pos: [8, 64, 8],
            lines: ["第一行".into(), String::new(), "x".repeat(MAX_SIGN_LINE), "end".into()],
            slot: SignTextSlot::Back,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_updates_unpack_positions() {
        let p = ClientboundSectionBlocksUpdate { section_pos: [-1, 4, 2], positions: vec![0x1a7], states: vec![9] };
        assert_eq!(p.updates().collect::<Vec<_>>(), vec![([-16 + 1, 64 + 7, 32 + 10], 9)]);
    }

    #[test]
    fn section_update_rejects_mismatched_lengths() {
        let p = ClientboundSectionBlocksUpdate { section_pos: [0; 3], positions: vec![1], states: vec![] };
        let mut out = crate::buf::FriendlyByteBuf::new();
        assert!(ClientboundSectionBlocksUpdate::codec().encode(&mut out, &p).is_err());
    }
}
