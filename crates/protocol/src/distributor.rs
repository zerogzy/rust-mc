//! 发给哪些玩家，照 NeoForge `PacketDistributor`。规则照 `PlayerList.broadcast` 和 `ChunkMap.TrackedEntity`。

use world::id::Identifier;

use crate::connection::{ConnectionHandle, SendError};
use crate::payload::Payloads;

/// 一个在世界里的玩家。
#[derive(Clone, Debug)]
pub struct PlayerRef {
    pub connection: ConnectionHandle,
    pub dimension: Identifier,
    pub position: [f64; 3],
}

/// 世界那边告诉框架谁在哪、谁在看什么。
pub trait PlayerSource {
    fn players(&self) -> Vec<PlayerRef>;
    /// 正在看这个区块（`[x, z]`）的玩家。
    fn tracking_chunk(&self, dimension: Identifier, chunk: [i32; 2]) -> Vec<ConnectionHandle>;
    /// 正在看这个实体的玩家，不含它自己。
    fn tracking_entity(&self, entity: i32) -> Vec<ConnectionHandle>;
    /// 这个实体是玩家的话，它的连接。
    fn player_of(&self, entity: i32) -> Option<ConnectionHandle>;
}

/// 群发时没发成的一个人。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub connection: ConnectionHandle,
    pub error: SendError,
}

/// 一次给几条消息时，每个玩家一次收到全部。
///
/// 群发时对端没有通道的那几条不发；一条都没有的人跳过，在返回值里列出来，别人照发。
pub struct PacketDistributor<'a> {
    source: &'a dyn PlayerSource,
}

impl<'a> PacketDistributor<'a> {
    pub fn new(source: &'a dyn PlayerSource) -> PacketDistributor<'a> {
        PacketDistributor { source }
    }

    pub fn send_to_player(&self, player: &ConnectionHandle, payloads: impl Into<Payloads>) -> Result<(), SendError> {
        player.send_payloads_filtered(payloads)
    }

    pub fn send_to_players_in_dimension(&self, dimension: Identifier, payloads: impl Into<Payloads>) -> Vec<Skipped> {
        let players = self.source.players().into_iter().filter(|p| p.dimension == dimension);
        broadcast(players.map(|p| p.connection), payloads)
    }

    /// 同一维度、离 `center` 不到 `radius` 的玩家，`excluded` 除外。
    pub fn send_to_players_near(
        &self,
        dimension: Identifier,
        excluded: Option<&ConnectionHandle>,
        center: [f64; 3],
        radius: f64,
        payloads: impl Into<Payloads>,
    ) -> Vec<Skipped> {
        let near = |p: &PlayerRef| {
            let square: f64 = p.position.iter().zip(center).map(|(a, b)| (a - b) * (a - b)).sum();
            p.dimension == dimension && Some(&p.connection) != excluded && square < radius * radius
        };
        broadcast(self.source.players().into_iter().filter(near).map(|p| p.connection), payloads)
    }

    pub fn send_to_all_players(&self, payloads: impl Into<Payloads>) -> Vec<Skipped> {
        broadcast(self.source.players().into_iter().map(|p| p.connection), payloads)
    }

    pub fn send_to_players_tracking_entity(&self, entity: i32, payloads: impl Into<Payloads>) -> Vec<Skipped> {
        broadcast(self.source.tracking_entity(entity), payloads)
    }

    pub fn send_to_players_tracking_entity_and_self(&self, entity: i32, payloads: impl Into<Payloads>) -> Vec<Skipped> {
        broadcast(self.source.tracking_entity(entity).into_iter().chain(self.source.player_of(entity)), payloads)
    }

    pub fn send_to_players_tracking_chunk(
        &self,
        dimension: Identifier,
        chunk: [i32; 2],
        payloads: impl Into<Payloads>,
    ) -> Vec<Skipped> {
        broadcast(self.source.tracking_chunk(dimension, chunk), payloads)
    }
}

fn broadcast(players: impl IntoIterator<Item = ConnectionHandle>, payloads: impl Into<Payloads>) -> Vec<Skipped> {
    let payloads = payloads.into();
    players
        .into_iter()
        .filter_map(|connection| {
            let error = connection.send_payloads_filtered(payloads.clone()).err()?;
            Some(Skipped { connection, error })
        })
        .collect()
}
