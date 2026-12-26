//! 场景测试：单人的内存连接、时间和天气发什么（openspec 变更 embedded-server，`specs/embedded-server/spec.md`）。
//! 副本和服务端对不对得上在 `crates/client/src/scenario_embedded_server.rs`。

use game::Game;
use glam::DVec3;
use protocol::game::level::{ClientboundGameEvent, ClientboundSetTime, GameEventType};
use protocol::{ClientConnection, ClientEvent, Component, ConnectionProtocol, GameProfile, Received};
use server::{EmbeddedHooks, Server};
use sim::player::GameMode;

fn start() -> (Game, Server, ClientConnection) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused) = (1.0, false);
    let (server, client) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
    (g, server, client)
}

/// 走一刻时间，发，收。
fn tick(g: &mut Game, s: &mut Server, c: &mut ClientConnection) -> Vec<Received> {
    s.receive(g, &mut EmbeddedHooks);
    g.lv.time += 1;
    g.pass_time();
    s.send(g);
    received(c)
}

fn received(c: &mut ClientConnection) -> Vec<Received> {
    c.tick(&mut ());
    let mut out = Vec::new();
    c.process(&mut out, |out: &mut Vec<Received>, e| {
        if let ClientEvent::Packet(p) = e {
            out.push(p);
        }
    });
    out
}

fn times(list: &[Received]) -> Vec<&ClientboundSetTime> {
    list.iter().filter_map(|p| p.get()).collect()
}

fn events(list: &[Received]) -> Vec<(GameEventType, f32)> {
    list.iter().filter_map(|p| p.get::<ClientboundGameEvent>()).map(|e| (e.event, e.param)).collect()
}

// embedded-server / 单人经内存通道连到服务端对象 / 连上
#[test]
fn 连上() {
    let (_, s, c) = start();
    assert_eq!(s.players.len(), 1);
    assert_eq!(s.players[0].profile, GameProfile::offline("Player"));
    assert!(s.players[0].connection.is_memory_connection(), "单人走内存通道，不编码");
    assert_eq!(c.protocol(), Some(ConnectionProtocol::Play));
}

// embedded-server / 单人经内存通道连到服务端对象 / 客户端断开
#[test]
fn 客户端断开() {
    let (mut g, mut s, mut c) = start();
    tick(&mut g, &mut s, &mut c);
    c.disconnect(Component::translatable("multiplayer.disconnect.generic"));
    s.receive(&mut g, &mut EmbeddedHooks);
    assert!(s.players.is_empty(), "断开以后不该还有玩家");
    for _ in 0..3 {
        tick(&mut g, &mut s, &mut c);
    }
}

// embedded-server / 时间按走速同步 / 平常不重发
#[test]
fn 平常不重发时钟() {
    let (mut g, mut s, mut c) = start();
    let first = tick(&mut g, &mut s, &mut c);
    let t = times(&first);
    assert_eq!(t.len(), 1);
    let clock = t[0].clock_updates.values().next().expect("头一次带时钟");
    assert_eq!((clock.total_ticks as f64 + clock.partial_tick as f64, clock.rate), (g.time.now(), 1.0));
    let mut alone = 0;
    for _ in 0..100 {
        for t in times(&tick(&mut g, &mut s, &mut c)) {
            assert!(t.clock_updates.is_empty(), "时间照常走，不该重发时钟：{t:?}");
            assert_eq!(t.game_time, g.lv.time as i64);
            alone += 1;
        }
    }
    assert_eq!(alone, 5, "每 20 刻发一次世界的刻数");
}

// embedded-server / 时间按走速同步 / 跳到某一刻（两刻之间改的当场发）
#[test]
fn 两刻之间改时间() {
    let (mut g, mut s, mut c) = start();
    tick(&mut g, &mut s, &mut c);
    s.send_changes(&mut g);
    assert!(received(&mut c).is_empty(), "没有改动，两刻之间不发");
    g.time.set(1000.0);
    s.send_changes(&mut g);
    let list = received(&mut c);
    let t = times(&list);
    assert_eq!((t.len(), t[0].clock_updates[&0].total_ticks, t[0].clock_updates[&0].rate), (1, 1000, 1.0));
    assert!(times(&tick(&mut g, &mut s, &mut c)).iter().all(|t| t.clock_updates.is_empty()), "走速没变，下一刻不用再发");
}

// embedded-server / 天气按强度同步 / 天气没变
// embedded-server / 天气按强度同步 / 开始下雨（发的是哪些包）
#[test]
fn 天气变了才发() {
    let (mut g, mut s, mut c) = start();
    for _ in 0..100 {
        assert!(events(&tick(&mut g, &mut s, &mut c)).is_empty(), "晴天不发天气的包");
    }
    g.lv.weather.rain = 0.2;
    assert_eq!(events(&tick(&mut g, &mut s, &mut c)), [(GameEventType::RainLevelChange, 0.2)]);
    g.lv.weather.rain = 0.21;
    assert_eq!(events(&tick(&mut g, &mut s, &mut c)), [(GameEventType::StartRaining, 0.0), (GameEventType::RainLevelChange, 0.21)]);
    (g.lv.weather.rain, g.lv.weather.thunder) = (0.1, 0.5);
    assert_eq!(events(&tick(&mut g, &mut s, &mut c)), [(GameEventType::StopRaining, 0.0), (GameEventType::RainLevelChange, 0.1), (GameEventType::ThunderLevelChange, 0.5)]);
}
