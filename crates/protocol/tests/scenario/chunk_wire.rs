//! 场景测试：整列的包只编码一次，改动和确认不排在整列后面（能力 chunk-wire）。
//!
//! 编码、解码、视野、改动的场景在 `crates/world/tests/scenario/chunk_wire.rs`。

use crate::common;

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::*;
use protocol::game::GamePacket;
use protocol::game::block::{ClientboundBlockChangedAck, ClientboundBlockUpdate, ClientboundSectionBlocksUpdate};
use protocol::game::chunk::{ChunkBody, ClientboundLevelChunk};
use protocol::*;
use world::section::Section;
use world::terrain_gen::Terrain;
use world::wire::{Incoming, Names, Outgoing, decode, encode};
use world::{Column, LevelHeight, reg};

const AT: (i32, i32) = (-3, 8);

/// 方块种数多、各段不一样的一列。
fn column() -> Arc<Column> {
    let kinds: Vec<u32> = reg().blocks.iter().map(|b| b.base).take(300).collect();
    let mut c = Column::with_height(LevelHeight::new(-64, 384).unwrap());
    for (i, n) in [(0, 300), (3, 40), (23, 2)] {
        c.sections[i] = Some(Arc::new(Section::from_fn(|k| kinds[(k * 7 + i) % n])));
    }
    Arc::new(c)
}

/// 真的编码；`value` 是包里放的 `Column`。
fn encode_column(value: &(dyn Any + Send + Sync)) -> Vec<u8> {
    let col: &Column = value.downcast_ref().expect("包里放的是一列");
    encode(&Terrain::flat(), AT, &Arc::new(col.clone()), &Outgoing::new(&Names::local(None)))
}

fn packet(col: &Arc<Column>, encode: fn(&(dyn Any + Send + Sync)) -> Vec<u8>) -> ClientboundLevelChunk {
    ClientboundLevelChunk { x: AT.0, z: AT.1, body: ChunkBody::local(col.clone(), encode) }
}

fn protocols() -> Protocols {
    Protocols::game(Arc::default()).expect("游戏阶段的包表应当建得起来")
}

/// 按 `kinds` 各连一个客户端，都进到游戏阶段。返回服务端手里的连接和客户端。
fn connect(server: &mut Server, kinds: &[Kind]) -> Vec<(ConnectionHandle, Client)> {
    let mut out = Vec::new();
    for (i, &kind) in kinds.iter().enumerate() {
        let mut client = Client::connect(server, kind, protocols(), ClientOptions::new(&format!("rmc_test_{i}")));
        join(server, &mut client);
        let joined = |e: &ServerEvent| match e {
            ServerEvent::PlayerJoined { connection, .. } => Some(connection.clone()),
            _ => None,
        };
        let connection = server.events.iter().rev().find_map(joined).expect("刚进了一个玩家");
        out.push((connection, client));
    }
    out
}

/// 收到的整列的包。
fn received(client: &Client) -> Vec<ClientboundLevelChunk> {
    let chunk = |e: &ClientEvent| match e {
        ClientEvent::Packet(p) => p.get::<ClientboundLevelChunk>().cloned(),
        _ => None,
    };
    client.events.iter().filter_map(chunk).collect()
}

/// 等每个客户端都收到一列。
fn deliver(server: &mut Server, players: &mut [(ConnectionHandle, Client)]) {
    wait_until("每个玩家都收到整列", || {
        server.step();
        for (_, c) in players.iter_mut() {
            c.step();
            assert_eq!(c.disconnected(), None, "收整列时断开了");
        }
        players.iter().all(|(_, c)| !received(c).is_empty())
    });
}

/// 能力 chunk-wire / 需求「一列只编码一次」/ 场景「发给三个玩家」
#[test]
fn three_players_one_encoding() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn counted(value: &(dyn Any + Send + Sync)) -> Vec<u8> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        encode_column(value)
    }

    let mut server = Server::new(protocols(), ServerOptions::default(), ServerData::default());
    let mut players = connect(&mut server, &[Kind::Quic, Kind::Ws, Kind::Quic]);
    let col = column();
    let p = packet(&col, counted);
    for (connection, _) in &players {
        assert!(!connection.is_memory_connection(), "前提：是网络连接");
        connection.send(p.clone()).unwrap();
    }
    deliver(&mut server, &mut players);

    assert_eq!(CALLS.load(Ordering::SeqCst), 1, "编码了几次");
    let names = Incoming::new(&Names::local(None)).unwrap();
    for (i, (_, client)) in players.iter().enumerate() {
        let got = received(client);
        assert_eq!(got.len(), 1, "玩家 {i} 收到几个");
        assert_eq!((got[0].x, got[0].z), AT, "玩家 {i}：哪一列");
        assert!(got[0].body.value::<Column>().is_none(), "前提：玩家 {i} 收到的是字节，不是同一个对象");
        let (c, _) = decode(got[0].body.bytes(), AT, col.height, &names).unwrap_or_else(|e| panic!("玩家 {i}：{e}"));
        for y in col.height.ys() {
            for k in 0..256 {
                let (x, z) = (k & 15, k >> 4);
                assert_eq!(c.get(x, y, z), col.get(x, y, z), "玩家 {i}：({x}, {y}, {z})");
            }
        }
    }
}

/// 能力 chunk-wire / 需求「一列只编码一次」/ 场景「内存连接」
#[test]
fn memory_connection_does_not_encode() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn counted(value: &(dyn Any + Send + Sync)) -> Vec<u8> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        encode_column(value)
    }

    let mut server = Server::new(protocols(), ServerOptions::default(), ServerData::default());
    let mut players = connect(&mut server, &[Kind::Memory]);
    assert!(players[0].0.is_memory_connection(), "前提：是内存连接");
    let col = column();
    players[0].0.send(packet(&col, counted)).unwrap();
    deliver(&mut server, &mut players);

    let got = received(&players[0].1);
    assert_eq!((got.len(), got[0].x, got[0].z), (1, AT.0, AT.1), "收到的包");
    let same = got[0].body.value::<Column>().expect("内存连接上拿得到对象");
    assert!(Arc::ptr_eq(&same, &col), "收到的不是同一个 Arc");
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "内存连接不该编码");
}

/// 能力 chunk-wire / 需求「方块改动不等整列」/ 场景「确认不排在区块后面」
#[test]
fn changes_do_not_queue_behind_chunks() {
    let table = protocols().get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let channel = |id: &str| {
        let found: Vec<PacketChannel> = table.list_packets().filter(|(_, ty, _)| ty.id == id).map(|(_, _, spec)| spec.channel).collect();
        assert_eq!(found.len(), 1, "包表里 {id} 有几个");
        found[0]
    };
    let chunk = channel(ClientboundLevelChunk::ID);
    let ack = channel(ClientboundBlockChangedAck::ID);
    assert_eq!(channel(ClientboundBlockUpdate::ID), ack, "block_update 和确认要在同一条通道");
    assert_eq!(channel(ClientboundSectionBlocksUpdate::ID), ack, "section_blocks_update 和确认要在同一条通道");
    assert_ne!(chunk, ack, "整列要在另一条通道");
}
