//! 开发中修过的问题的复现。没有单独的规格场景，各自写明是什么问题。

use crate::common;

use std::time::{Duration, Instant};

use common::*;
use protocol::{ClientOptions, Component, ServerData, ServerOptions, Timeouts};

const KEEP_ALIVE: Duration = Duration::from_millis(400);

fn server() -> Server {
    let options = ServerOptions {
        timeouts: Timeouts { keep_alive: KEEP_ALIVE, ..Default::default() },
        ..Default::default()
    };
    Server::new(plain_protocols(), options, ServerData::default())
}

/// 两端一起推进，到服务端又发了一个保活、客户端也回了为止。之后约 [`KEEP_ALIVE`] 才有下一个。
fn just_after_keep_alive(server: &mut Server, client: &mut Client) {
    let received = |c: &Client| c.inner.handle().transport().stats().messages_received;
    // 先把正在路上的收完，再等下一个
    let quiet = Instant::now() + Duration::from_millis(50);
    wait_until("路上的包收完", || {
        server.step();
        client.step();
        Instant::now() >= quiet
    });
    let before = received(client);
    wait_until("下一个保活", || {
        server.step();
        client.step();
        received(client) > before
    });
    client.step();
}

/// 只推进服务端：对端的回应还在路上。
fn only_server(server: &mut Server, time: Duration) {
    let end = Instant::now() + time;
    wait_until("时间到", || {
        server.step();
        Instant::now() >= end
    });
}

fn both_for(server: &mut Server, client: &mut Client, time: Duration) {
    let end = Instant::now() + time;
    wait_until("时间到", || {
        server.step();
        client.step();
        assert_eq!(client.disconnected(), None::<&Component>);
        Instant::now() >= end
    });
}

/// 「配置结束」刚发出去、客户端还没回，保活正好到点：不能当成超时，照 `checkIfClosed` 要切换超过一个周期才算。
#[test]
fn keep_alive_due_while_finishing_configuration() {
    for kind in NETWORK {
        let mut server = server();
        server.hooks.spawn_ready = false;
        let mut client = Client::connect(&server, kind, plain_protocols(), ClientOptions::new("Alice"));
        just_after_keep_alive(&mut server, &mut client);
        only_server(&mut server, KEEP_ALIVE / 2);
        server.hooks.spawn_ready = true;
        only_server(&mut server, KEEP_ALIVE * 3 / 4);
        join(&mut server, &mut client);
    }
}

/// 要求回到配置阶段之后、客户端确认之前发出的保活：回应在确认后面到，不能当成乱回应。
#[test]
fn keep_alive_sent_while_waiting_for_configuration() {
    for kind in NETWORK {
        let mut server = server();
        let mut client = Client::connect(&server, kind, plain_protocols(), ClientOptions::new("Alice"));
        join(&mut server, &mut client);
        just_after_keep_alive(&mut server, &mut client);
        server.hooks.spawn_ready = false;
        let player = server.inner.players().next().expect("在游戏里").clone();
        server.inner.switch_to_config(&player).unwrap();
        only_server(&mut server, KEEP_ALIVE * 5 / 4);
        both_for(&mut server, &mut client, KEEP_ALIVE);
        server.hooks.spawn_ready = true;
        wait_until("再次进入游戏", || {
            server.step();
            client.step();
            assert_eq!(client.disconnected(), None);
            server.joined() == 2
        });
    }
}

/// 对端带原因断开时，这边正在处理前面的包、要回话：报出来的是对端给的原因，不是"连接已经断开"。
#[test]
fn reason_survives_when_closed_while_handling_a_packet() {
    for kind in ALL {
        let mut server = server();
        server.hooks.spawn_ready = false;
        let mut client = Client::connect(&server, kind, plain_protocols(), ClientOptions::new("Alice"));
        just_after_joining_configuration(&mut server, &mut client);
        // 客户端还没读到「配置结束」，服务端就关了
        server.hooks.spawn_ready = true;
        only_server(&mut server, Duration::from_millis(20));
        server.inner.stop(Component::literal("bye"));
        wait_until("客户端的传输层知道关了", || client.inner.handle().transport().closed().is_some());
        client.step();
        assert_eq!(client.disconnected(), Some(&Component::literal("bye")), "{kind:?}");
    }
}

/// 两端一起推进，直到服务端停在等出生点。
fn just_after_joining_configuration(server: &mut Server, client: &mut Client) {
    let mut quiet = Instant::now();
    let mut received = 0;
    wait_until("停在等出生点", || {
        server.step();
        client.step();
        let n = client.inner.protocol().map_or(0, |p| p as usize + 1) + server.inner.connection_count();
        if n != received {
            (received, quiet) = (n, Instant::now());
        }
        client.inner.protocol() == Some(protocol::ConnectionProtocol::Configuration)
            && quiet.elapsed() > Duration::from_millis(100)
    });
}
