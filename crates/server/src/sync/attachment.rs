//! 玩家身上的附件（openspec 变更 net-player-attachments）。照 NeoForge 26.3 `AttachmentSync`：刚看得见、进来、重生时给全部，
//! 之后只给变了的那种，发给自己和看得见他的人。生物身上的跟着 `Mob::mod_data`，在 `sync::entity`。

use super::entity::{Class, wire};
use crate::level_server::ServerPlayer;
use game::Game;
use protocol::game::entity::{ClientboundSyncAttachments, SyncedAttachment};
use protocol::game::types::MAX_DATA;
use protocol::AnyPacket;
use sim::attach::{AnyKey, SyncHolder, SyncPlayer};
use std::sync::Arc;
use world::id::Identifier;

/// 太大的不发：编不出来会断开连接。
fn item(id: Identifier, data: Option<Vec<u8>>) -> Option<SyncedAttachment> {
    if let Some(n) = data.as_ref().map(Vec::len).filter(|&n| n > MAX_DATA) {
        world::log::warn(&format!("附件 {id} 写出来有 {n} 字节，太大，不发给客户端"));
        return None;
    }
    Some(SyncedAttachment { id, data: data.map(Into::into) })
}

/// `who` 身上全部要发给 `to` 的；`fresh` = 他手里旧的先丢掉。一样也没有、也不用丢时是 None。
fn full(who: SyncPlayer, to: &SyncPlayer, fresh: bool) -> Option<ClientboundSyncAttachments> {
    let mut attachments = Vec::new();
    who.player.attachments.sync_all(&SyncHolder::Player(who), to, |id, data| attachments.extend(item(id, Some(data))));
    (fresh || !attachments.is_empty()).then(|| ClientboundSyncAttachments { entity_id: wire(Class::Player, who.id), fresh, attachments })
}

/// 在别的都发完以后：看得见谁已经定了，重生的包也先走了。`shared` = 房主的客户端和服务端共用一个 `Game`，他自己的不用发。
pub fn send(game: &mut Game, players: &mut [ServerPlayer], shared: bool, ticked: bool) {
    let changes = game.take_attachment_changes();
    let game = &*game;
    for p in players.iter_mut() {
        if changes.iter().any(|(id, c)| c.reborn && p.id == Some(*id)) {
            p.seen.age = 0;
        }
    }
    let ages: Vec<_> = players.iter().filter_map(|p| Some((p.id?, p.seen.age))).collect();
    let body = |id: u32| {
        // 没有连接的人（测试里的）算走过了
        let tick_count = ages.iter().find(|a| a.0 == id).map_or(1, |a| a.1);
        Some(SyncPlayer { id, player: game.body_of(id)?, tick_count })
    };
    // 变了的每种只写一次，照 `AttachmentSync.syncUpdate`
    let news: Vec<_> = changes
        .iter()
        .filter_map(|(id, c)| {
            let who = body(*id)?;
            let one = |k: &AnyKey| {
                let attachments = vec![item(k.id(), who.player.attachments.sync_one(*k))?];
                let packet: AnyPacket = Arc::new(ClientboundSyncAttachments { entity_id: wire(Class::Player, *id), fresh: false, attachments });
                Some((*k, packet))
            };
            Some((who, c.reborn, if c.reborn { Vec::new() } else { c.keys.iter().filter_map(one).collect() }))
        })
        .collect();
    for p in players {
        let Some(me) = p.id else { continue };
        let arrived = p.seen.player.take_arrived();
        let own = !(shared && p.connection.is_memory_connection());
        let first = !std::mem::replace(&mut p.seen.greeted, true);
        if (first || !arrived.is_empty() || !news.is_empty())
            && let Some(to) = body(me)
        {
            // 发不出去的已经断了
            let send = |packet: Option<ClientboundSyncAttachments>| _ = packet.map(|packet| p.connection.send(packet));
            let to_this = |k: &AnyKey, who: SyncPlayer| k.send_to_player(&SyncHolder::Player(who), &to);
            for id in arrived.iter().copied().chain((own && first).then_some(me)) {
                send(body(id).and_then(|who| full(who, &to, false)));
            }
            for (who, reborn, list) in &news {
                let told = if who.id == me { own && !first } else { p.seen.player.tracks(who.id) && !arrived.contains(&who.id) };
                if told && *reborn {
                    send(full(*who, &to, true));
                } else if told {
                    list.iter().filter(|(k, _)| to_this(k, *who)).for_each(|(_, packet)| _ = p.connection.send_any(packet.clone()));
                }
            }
        }
        p.seen.age += ticked as u32;
    }
}
