//! 游戏阶段的包，照 `net/minecraft/network/protocol/game`、`common`。名字和字段照原版 26.3，线上的编码是自己的。
//!
//! 一类包一个文件，两个方向放在一起。加一个包：
//! 1. 在那一类的文件里用 [`game_packet!`] 写结构体（名字＝原版类名去掉 `Packet`，字段照原版改成蛇形）；
//!    字段不是一个挨一个写的，自己实现 [`GamePacket`]。
//! 2. 在那个文件的 `clientbound` 或 `serverbound` 里加一行 `.add::<包>(通道)`。
//! 3. 在那个文件的 `samples` 里给一个例子，测试拿它做往返和坏数据检查；没有例子的包测试不放过。
//!
//! 两端都用 [`crate::Protocols::game`]，包表就一定一样。

use crate::codec::StreamCodec;
use crate::info::{PacketSpec, ProtocolInfoBuilder};

/// 写一个字段挨着字段编码的包。`字段: 类型 = codec`；没有字段的写 `{}`。
/// 大包在后面加 `size(p) { 大约多少字节 }`。
macro_rules! game_packet {
    ($(#[$m:meta])* $id:literal $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty = $c:expr),* $(,)? } $(size($sv:ident) $size:block)?) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }

        impl $crate::game::GamePacket for $name {
            const ID: &'static str = $id;

            #[allow(unused_variables)]
            fn codec() -> impl $crate::codec::StreamCodec<Value = Self> {
                #[allow(unused_imports)]
                use $crate::codec::StreamCodec as _;
                $crate::codec::of(
                    |o, v: &$name| {
                        $($c.encode(o, &v.$f)?;)*
                        Ok(())
                    },
                    |i| Ok($name { $($f: $c.decode(i)?),* }),
                )
            }

            $(fn size_hint(&self) -> usize {
                let $sv = self;
                $size
            })?
        }
    };
}

pub mod block;
pub mod chat;
pub mod chunk;
pub mod commands;
pub mod entity;
pub mod hud;
pub mod inventory;
pub mod level;
pub mod login;
pub mod misc;
pub mod motion;
pub mod player;
pub mod recipes;
pub mod scoreboard;
pub mod show;
pub mod testing;
pub mod types;

/// 游戏阶段的一种包。
pub trait GamePacket: Send + Sync + Sized + 'static {
    /// 原版 `GamePacketTypes` 等里的名字，带 `minecraft:`。
    const ID: &'static str;

    fn codec() -> impl StreamCodec<Value = Self>;

    /// 编码后大约多少字节。大包（区块、命令树、配方）要给，背压靠它算。
    fn size_hint(&self) -> usize {
        64
    }
}

pub(crate) trait AddGamePacket {
    fn add<P: GamePacket>(self, spec: PacketSpec) -> Self;
}

impl AddGamePacket for ProtocolInfoBuilder {
    fn add<P: GamePacket>(self, spec: PacketSpec) -> Self {
        self.add_packet_sized(P::ID, P::codec(), spec, P::size_hint)
    }
}

/// 发给客户端的全部包。次序就是包号，两端跑的是同一份代码。
pub fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    let b = login::clientbound(b);
    let b = chunk::clientbound(b);
    let b = block::clientbound(b);
    let b = entity::clientbound(b);
    let b = player::clientbound(b);
    let b = inventory::clientbound(b);
    let b = chat::clientbound(b);
    let b = level::clientbound(b);
    let b = show::clientbound(b);
    let b = hud::clientbound(b);
    let b = scoreboard::clientbound(b);
    let b = commands::clientbound(b);
    let b = recipes::clientbound(b);
    misc::clientbound(b)
}

/// 发给服务端的全部包。
pub fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    let b = login::serverbound(b);
    let b = chunk::serverbound(b);
    let b = block::serverbound(b);
    let b = entity::serverbound(b);
    let b = player::serverbound(b);
    let b = inventory::serverbound(b);
    let b = chat::serverbound(b);
    let b = level::serverbound(b);
    let b = hud::serverbound(b);
    let b = scoreboard::serverbound(b);
    let b = commands::serverbound(b);
    let b = recipes::serverbound(b);
    misc::serverbound(b)
}

/// 每种包至少一个例子，测试用。
pub fn samples() -> Vec<testing::Sample> {
    [
        login::samples(),
        chunk::samples(),
        block::samples(),
        entity::samples(),
        motion::samples(),
        player::samples(),
        inventory::samples(),
        chat::samples(),
        level::samples(),
        show::samples(),
        hud::samples(),
        scoreboard::samples(),
        commands::samples(),
        recipes::samples(),
        misc::samples(),
    ]
    .concat()
}
