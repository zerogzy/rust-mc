//! 场景测试：实体分给几条线程发，每个人收到的和先后与一条线程时一样（openspec 变更 parallel-tick，specs/parallel-tick/spec.md）。

use game::{Game, Someone};
use glam::DVec3;
use protocol::game::entity::*;
use protocol::{ClientConnection, ClientEvent, GameProfile, Received, Uuid};
use server::{EmbeddedHooks, Server};
use sim::attach::{AttachmentSyncHandler, AttachmentType, SyncHolder, SyncPlayer};
use sim::commands::Me;
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::{GameMode, Player};
use sim::sweep::Threads;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;

const PEOPLE: usize = 12;

/// 哪些线程调过模组的处理器。
static ASKED: Mutex<Option<HashSet<ThreadId>>> = Mutex::new(None);

/// 只给站在西边的人看。
struct West;

fn west(x: f64) -> bool {
    x < 10.0
}

impl AttachmentSyncHandler<u16> for West {
    fn send_to_player(&self, _: &SyncHolder, to: &SyncPlayer) -> bool {
        ASKED.lock().unwrap().get_or_insert_default().insert(std::thread::current().id());
        west(to.player.pos.x)
    }
    fn write(&self, value: &u16, _: bool, out: &mut Vec<u8>) {
        out.extend(value.to_le_bytes());
    }
    fn read(&self, data: &[u8], _: Option<&u16>) -> Option<u16> {
        Some(u16::from_le_bytes(data.try_into().ok()?))
    }
}

fn init_mood(r: &mut Registrar) {
    r.attachment("mood", AttachmentType::builder(|| 0u16).sync_with(West).build());
}

static MOOD: ModDef = ModDef { id: "rmc_test_herd", deps: &[], init: init_mood };
const MOOD_ID: &[u8] = b"rmc_test_herd:mood";

/// 包里带着的附件：哪一只、值。
fn mood(p: &Received) -> Option<(u32, u16)> {
    let p = p.get::<ClientboundSetEntityData>()?;
    p.packed_items.iter().find_map(|d| {
        let at = d.value.windows(MOOD_ID.len()).position(|w| w == MOOD_ID)?;
        let v = d.value[at + MOOD_ID.len()..].get(2..4)?;
        Some((p.id as u32 >> 3, u16::from_le_bytes([v[0], v[1]])))
    })
}

/// 每个人每一刻收到的包，和收到的附件。
type Got = (Vec<Vec<Vec<String>>>, Vec<Vec<(u32, u16)>>);

/// 一个包写成字，只管实体那几种；别的只写名字。
fn text(p: &Received) -> String {
    macro_rules! one {
        ($($t:ty),*) => { $(if let Some(p) = p.get::<$t>() { return format!("{p:?}"); })* };
    }
    one!(
        ClientboundAddEntity, ClientboundEntityPositionSync, ClientboundSetEntityData, ClientboundRemoveEntities, ClientboundSetPassengers, ClientboundSetEntityLink,
        ClientboundTakeItemEntity
    );
    format!("{p:?}")
}

/// 12 个人、一群牛（四只里一只带着模组的附件）、一些掉落物，走 40 刻。
fn run(threads: Option<Threads>) -> Got {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    (g.time.speed, g.time.paused) = (1.0, true);
    g.lv.threads = threads;
    let hooks = Arc::new(build(&[&MOOD], &Env::default()).expect("建事件总线应当成功"));
    let key = hooks.attachment::<u16>("rmc_test_herd:mood").expect("应登记了附件");
    g.lv.set_hooks(hooks);
    // 每人一条自己的内存连接，在线的人都归第一个服务端
    let mut servers = Vec::new();
    let mut clients: Vec<ClientConnection> = Vec::new();
    for i in 0..PEOPLE {
        let name = format!("P{i}");
        let (mut s, c) = Server::embedded(GameProfile::offline(&name)).expect("内嵌的服务端应建得起来");
        if i > 0 {
            let mut one = Someone::new(Me::new(&name, Uuid::offline_player(&name).0), GameMode::Survival);
            one.player = Player::new(DVec3::new(i as f64 * 3.0, 64.0, 0.5), GameMode::Survival);
            one.spawned = true;
            s.players[0].id = Some(g.join(one));
        }
        servers.push(s);
        clients.push(c);
    }
    let others: Vec<_> = servers[1..].iter_mut().flat_map(|s| s.players.drain(..)).collect();
    servers[0].players.extend(others);

    let cows: Vec<u32> = (0..60).map(|i| g.mobs.spawn(Kind::Cow, DVec3::new(i as f64, 64.0, 5.0), i % 3 == 0, false)).collect();
    (0..30).for_each(|i| g.drops.spawn_item(DVec3::new(i as f64, 64.0, 9.0), DVec3::ZERO, Stack::new(world::STONE, 1 + i), 10));
    let mut got = vec![Vec::new(); PEOPLE];
    let mut moods = vec![Vec::new(); PEOPLE];
    for t in 0..40u32 {
        for (i, m) in g.mobs.list.iter_mut().enumerate() {
            if (i as u32 + t).is_multiple_of(3) {
                m.pos.x += 0.3;
                m.yaw += 20.0;
            }
            m.hurt = if (i as u32 + t).is_multiple_of(7) { 10 } else { 0 };
            if m.id.is_multiple_of(4) {
                m.set_data(key, (t as u16 / 8) << 8 | m.id as u16);
            }
        }
        // 走掉几只、捡走几个
        g.mobs.list.retain(|m| m.id != cows[t as usize]);
        if t % 2 == 0 {
            g.drops.list.pop();
        }
        g.ride = (t > 20).then_some(cows[59]);
        servers[0].receive(&mut g, &mut EmbeddedHooks);
        servers[0].send(&mut g);
        for ((c, got), moods) in clients.iter_mut().zip(&mut got).zip(&mut moods) {
            c.tick(&mut ());
            let mut now = (Vec::new(), Vec::new());
            c.process(&mut now, |(now, moods): &mut (Vec<String>, Vec<(u32, u16)>), e| match e {
                ClientEvent::Packet(p) => {
                    now.push(text(&p));
                    moods.extend(mood(&p));
                }
                ClientEvent::Bundle(all) => {
                    now.extend(all.iter().map(text));
                    moods.extend(all.iter().filter_map(mood));
                }
                _ => {}
            });
            got.push(now.0);
            moods.extend(now.1);
        }
    }
    (got, moods)
}

// 结果和线程数无关 / 发给各人的
#[test]
fn everyone_gets_the_same_packets_on_any_number_of_threads() {
    let (want, moods) = run(None);
    for (i, his) in want.iter().enumerate() {
        let all: Vec<&String> = his.iter().flatten().collect();
        for kind in ["ClientboundAddEntity", "ClientboundEntityPositionSync", "ClientboundSetEntityData", "ClientboundRemoveEntities", "ClientboundSetPassengers"] {
            assert!(all.iter().any(|p| p.starts_with(kind)), "前提：第 {i} 个人收到过 {kind}");
        }
    }
    // 附件只到该看的人手里，值是那一只自己的，变了再发
    for (i, his) in moods.iter().enumerate() {
        if west(i as f64 * 3.0) {
            assert!(his.iter().any(|m| m.1 >> 8 > 0), "第 {i} 个人收到过变了的附件，只有 {his:?}");
            assert!(his.iter().all(|m| m.0.is_multiple_of(4) && m.1 as u8 == m.0 as u8), "第 {i} 个人收到的附件是别的牛的：{his:?}");
        } else {
            assert!(his.is_empty(), "第 {i} 个人不该收到附件：{his:?}");
        }
    }
    for n in [1, 4, 15] {
        let (got, his) = run(Some(Threads { crowd: 0, ..Threads::new(Arc::new(jobs::pools_of(n))) }));
        assert_eq!(his, moods, "{n} 条线程：附件");
        for (i, (got, want)) in got.iter().zip(&want).enumerate() {
            for (t, (got, want)) in got.iter().zip(want).enumerate() {
                assert_eq!(got, want, "{n} 条线程：第 {i} 个人第 {t} 刻");
            }
        }
    }
    let here = HashSet::from([std::thread::current().id()]);
    assert_eq!(ASKED.lock().unwrap().as_ref(), Some(&here), "模组的处理器只在走刻的线程上调");
}
