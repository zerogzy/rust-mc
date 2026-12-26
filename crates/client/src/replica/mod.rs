//! 客户端手里的世界：只由收到的包和它自己每刻的推进更新，画面和声音读它，不读 `Game`
//! （openspec 变更 embedded-server D3）。一类一个文件，文件名和 `protocol::game` 的一样；服务端的那一半在 `server/src/sync/`。

pub mod chat;
pub mod commands;
pub mod effects;
pub mod level;

use crate::game::{Game, Ticked};
use crate::interact::EditWorld;
use protocol::{ClientConnection, ClientEvent, GameProfile, Received};
use server::{EmbeddedHooks, Server};

#[derive(Default)]
pub struct Replica {
    pub level: level::Level,
    pub chat: chat::Chat,
    pub commands: commands::Commands,
    pub effects: effects::Effects,
    /// 收到过、没有哪一类认的包（名字，几个）。
    pub unknown: std::collections::BTreeMap<String, u32>,
}

impl Replica {
    /// 自己往前走一刻，在收这一刻的包之前。
    pub fn tick(&mut self) {
        self.level.tick();
    }

    fn event(&mut self, e: ClientEvent) {
        match e {
            ClientEvent::Packet(p) => self.packet(&p),
            ClientEvent::Bundle(list) => list.iter().for_each(|p| self.packet(p)),
            // 重新进配置阶段以后服务端会从头发一遍
            ClientEvent::Joined { .. } | ClientEvent::Reconfiguring => {}
            ClientEvent::Disconnected { reason, .. } => eprintln!("和服务端断开了：{reason}"),
        }
    }

    /// 一个包：哪一类认就归哪一类。
    fn packet(&mut self, p: &Received) {
        if self.level.packet(p) || self.chat.packet(p) || self.commands.packet(p) || self.effects.packet(p) {
            return;
        }
        let n = self.unknown.entry(format!("{p:?}")).or_default();
        *n += 1;
        if *n == 1 {
            eprintln!("没有处理的包：{p:?}");
        }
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

    /// 一刻走完：发出去，当场写进副本。`t` 里的表现也走包，拿走以后是空的。
    pub fn ticked(&mut self, game: &mut Game, t: &mut Ticked, w: &impl EditWorld, to: &mut Replica) {
        self.server.chat(game);
        self.server.effects(game, Some(t), &|p| w.block(p.x, p.y, p.z));
        self.server.send(game);
        to.tick();
        self.deliver(to);
    }

    /// 两刻之间开了枪：声音和弹道当场发过来，不等下一刻。
    pub fn effects(&mut self, game: &mut Game, w: &impl EditWorld, to: &mut Replica) {
        self.server.effects(game, None, &|p| w.block(p.x, p.y, p.z));
        self.deliver(to);
    }

    /// 两刻之间：有改动才发。
    pub fn sync(&mut self, game: &mut Game, to: &mut Replica) {
        self.server.chat(game);
        self.server.send_changes(game);
        self.deliver(to);
    }

    fn deliver(&mut self, to: &mut Replica) {
        self.connection.tick(&mut ());
        self.connection.process(to, Replica::event);
    }
}
