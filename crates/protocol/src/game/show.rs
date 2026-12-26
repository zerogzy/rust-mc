//! 原版没有对应包的一次性表现（openspec 变更 net-effects D4）。内容怎么编在 `server::effects`。

use net::Bytes;

use super::AddGamePacket;
use super::testing::{Sample, s2c};
use super::types::*;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);

game_packet! {
    /// 蹦床、马桶、枪的弹道这类：哪一种，和它自己的内容。
    "rust_mc:show" ClientboundShow {
        kind: u32 = VAR_U32,
        data: Bytes = DATA,
    }
    size(p) { 8 + p.data.len() }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundShow>(WORLD)
}

pub(super) fn samples() -> Vec<Sample> {
    vec![
        s2c(ClientboundShow { kind: 0, data: Bytes::new() }),
        s2c(ClientboundShow { kind: u32::MAX, data: Bytes::from_static(b"\x00\xff\x80") }),
    ]
}
