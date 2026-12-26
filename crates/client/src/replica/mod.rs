//! 客户端手里的世界：只由收到的包和它自己每刻的推进更新，画面和声音读它，不读 `Game`
//! （openspec 变更 embedded-server D3）。一类一个文件，文件名和 `protocol::game` 的一样；服务端的那一半在 `server/src/sync/`。

pub mod block_entity;
pub mod chat;
pub mod chunk;
pub mod commands;
pub mod entity;
pub mod level;

use crate::game::Game;
use crate::interact::EditWorld;
use protocol::{ClientConnection, ClientEvent, Component, GameProfile, Received};
use server::{EmbeddedHooks, Server};
use world::chunks::{Change, ChunkStore};
use world::wire::View;

#[derive(Default)]
pub struct Replica {
    pub level: level::Level,
    pub entities: entity::Entities,
    pub chat: chat::Chat,
    pub commands: commands::Commands,
    /// 网络上的服务器才发；单人的画面现在直接读同进程的区块。
    pub chunk: chunk::Chunks,
    pub block_entities: block_entity::BlockEntities,
    /// 收到过、没有哪一类认的包（名字，几个）。
    pub unknown: std::collections::BTreeMap<String, u32>,
}

impl Replica {
    /// 自己往前走一刻，在收这一刻的包之前。
    pub fn tick(&mut self) {
        self.level.tick();
        self.entities.tick();
    }

    fn event(&mut self, e: ClientEvent) {
        match e {
            ClientEvent::Packet(p) => self.packet(&p),
            ClientEvent::Bundle(list) => list.iter().for_each(|p| self.packet(p)),
            // 重新进配置阶段以后服务端会从头发一遍
            ClientEvent::Joined { .. } => {
                self.chunk.reset();
                self.block_entities.clear();
            }
            ClientEvent::Reconfiguring => {}
            ClientEvent::Disconnected { reason, .. } => eprintln!("和服务端断开了：{reason}"),
        }
    }

    /// 一个包：哪一类认就归哪一类。
    fn packet(&mut self, p: &Received) {
        // 已经要断开了，剩下的不看
        if self.chunk.fault.is_some() {
            return;
        }
        self.block_entities.columns(p);
        match self.block_entities.packet(p, &self.chunk) {
            Ok(true) => return,
            Ok(false) => {}
            Err(why) => return self.chunk.fault = Some(why),
        }
        if self.level.packet(p) || self.entities.packet(p) || self.chunk.packet(p) || self.chat.packet(p) || self.commands.packet(p) {
            return;
        }
        let n = self.unknown.entry(format!("{p:?}")).or_default();
        *n += 1;
        if *n == 1 {
            eprintln!("没有处理的包：{p:?}");
        }
    }
}

/// 收这条连接上的包写进副本，该回的回掉；服务器发的不对就断开。单人和联机都用它。
pub fn deliver(connection: &mut ClientConnection, to: &mut Replica) {
    connection.tick(&mut ());
    connection.process(to, Replica::event);
    to.chunk.flush();
    to.block_entities.changed(&to.chunk.out, &to.chunk);
    for r in to.chunk.replies.drain(..) {
        let _ = connection.send(r);
    }
    if let Some(why) = &to.chunk.fault
        && connection.closed().is_none()
    {
        connection.disconnect(Component::literal(why.clone()));
    }
}

/// 单人：同进程的服务端，和本地玩家连上去的那条内存连接。
pub struct Local {
    pub server: Server,
    pub connection: ClientConnection,
}

impl Local {
    pub fn new(me: GameProfile) -> Result<Local, String> {
        let (server, connection) = Server::embedded(me)?;
        Ok(Local { server, connection })
    }

    /// 一刻开头，或者两刻之间刚发了东西：收上行包，当场办。
    pub fn receive(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        self.server.receive(game, &mut EmbeddedHooks);
        self.server.requests(game, w);
    }

    /// 一刻走完：发出去，当场写进副本。
    pub fn ticked(&mut self, game: &mut Game, to: &mut Replica) {
        self.server.chat(game);
        self.server.send(game);
        to.tick();
        deliver(&mut self.connection, to);
        to.entities.settle(true);
    }

    /// 区块：发出去、当场收进副本，返回副本出的变化（openspec 变更 chunk-replica）。一帧里可以调几次。
    pub fn chunks(&mut self, store: &mut ChunkStore, to: &mut Replica) -> Vec<Change> {
        // 单人把加载着的全发给他，视野多大不要紧
        let all = View { center: (0, 0), radius: 0 };
        self.server.send_chunks(store, |_| Some(all));
        deliver(&mut self.connection, to);
        std::mem::take(&mut to.chunk.out)
    }

    /// 方块实体：紧跟在 [`Self::chunks`] 后面，走过一刻或者区块有变化时才要调。
    pub fn block_entities(&mut self, game: &Game, store: &ChunkStore, to: &mut Replica) {
        self.server.send_block_entities(&game.lv, store);
        deliver(&mut self.connection, to);
    }

    /// 两刻之间：有改动才发。
    pub fn sync(&mut self, game: &mut Game, to: &mut Replica) {
        self.server.chat(game);
        self.server.send_changes(game);
        deliver(&mut self.connection, to);
        to.entities.settle(false);
    }
}
