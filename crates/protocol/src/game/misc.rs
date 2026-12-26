//! 不属于别的类的包。

use super::AddGamePacket;
use super::testing::{Sample, s2c};
use super::types::*;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const CONTROL: PacketSpec = PacketSpec::on(PacketChannel::Control);

game_packet! {
    /// 让客户端换到别的服务器（`/transfer`）。
    "minecraft:transfer" ClientboundTransfer {
        host: String = STRING_UTF8,
        port: i32 = VAR_INT,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundTransfer>(CONTROL)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    vec![s2c(ClientboundTransfer { host: "example.com".into(), port: 25565 })]
}
