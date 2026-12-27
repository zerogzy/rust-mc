//! 要玩家装的资源包，服务端这边（openspec 变更 server-resource-pack）。客户端那边在 `client` 的 `scenario_server_packs`。

use protocol::{ClientHooks, ConnectionHandle, ResourcePackAction, ResourcePackPush, ResourcePackResponse};

use super::*;

const URL: &str = "http://packs.example.test/a.zip";
const SHA1: &str = "0123456789abcdef0123456789ABCDEF01234567";

/// 记下要装的包，先不回。
#[derive(Default)]
struct Pushed(Vec<(ConnectionHandle, ResourcePackPush)>);

impl ClientHooks for Pushed {
    fn resource_pack(&mut self, connection: &ConnectionHandle, push: &ResourcePackPush) {
        self.0.push((connection.clone(), push.clone()));
    }
}

/// 连上去，等到服务器要装包。
fn pushed(server: &mut DedicatedServer, client: &mut Client) -> (ConnectionHandle, ResourcePackPush) {
    let mut hooks = Pushed::default();
    let end = Instant::now() + LONG;
    while hooks.0.is_empty() {
        assert!(Instant::now() < end, "没有要装资源包：{:?}", client.reason);
        server.tick();
        // `step` 会替它回"不要"
        client.inner.tick(&mut hooks);
        std::thread::sleep(millis(1));
    }
    hooks.0.remove(0)
}

/// 推进到 `done`；一直不成就失败。
fn run(server: &mut DedicatedServer, client: &mut Client, what: &str, mut done: impl FnMut(&Client) -> bool) {
    let end = Instant::now() + LONG;
    while !done(client) {
        assert!(Instant::now() < end, "等不到：{what}");
        server.tick();
        client.step();
        std::thread::sleep(millis(1));
    }
}

/// 能力 dedicated-server / 需求「要玩家装资源包」 / 场景「等玩家装好」
#[test]
fn waits_for_the_final_answer() {
    let dir = TempDir::with(&format!(
        "resource-pack={URL}\nresource-pack-sha1={SHA1}\nresource-pack-prompt={{\"text\":\"好看\",\"color\":\"red\"}}"
    ));
    let mut server = dir.start();
    let mut c = Client::connect(&server, Line::Quic, "Alice");
    let (connection, push) = pushed(&mut server, &mut c);
    let expected = ResourcePackPush {
        id: Uuid::name_from_bytes(URL.as_bytes()),
        url: URL.into(),
        hash: SHA1.to_lowercase(),
        required: false,
        prompt: Some(Component::literal("好看").with_color(0xFF_5555)),
    };
    assert_eq!(push, expected);

    let answer = |action| connection.send(ResourcePackResponse { id: push.id, action }).unwrap();
    answer(ResourcePackAction::Accepted);
    answer(ResourcePackAction::Downloaded);
    let end = Instant::now() + millis(300);
    while Instant::now() < end {
        server.tick();
        c.step();
        std::thread::sleep(millis(1));
    }
    assert!(!c.playing && server.online().is_empty(), "还没装好，不该进游戏");
    answer(ResourcePackAction::SuccessfullyLoaded);
    run(&mut server, &mut c, "装好了进游戏", Client::joined);
}

/// 能力 dedicated-server / 需求「要玩家装资源包」 / 场景「不要这个包」
#[test]
fn declining_matters_only_when_required() {
    for (required, action, kicked) in [
        (false, ResourcePackAction::Declined, false),
        (true, ResourcePackAction::Declined, true),
        // 没下下来的照样让进，照原版
        (true, ResourcePackAction::FailedDownload, false),
    ] {
        let dir = TempDir::with(&format!("resource-pack={URL}\nrequire-resource-pack={required}"));
        let mut server = dir.start();
        let mut c = Client::connect(&server, Line::Quic, "Alice");
        let (connection, push) = pushed(&mut server, &mut c);
        assert_eq!(push.required, required);
        connection.send(ResourcePackResponse { id: push.id, action }).unwrap();
        run(&mut server, &mut c, "有结果", |c| c.joined() || c.reason.is_some());
        let key = c.reason.as_ref().and_then(Component::key);
        assert_eq!(key, kicked.then_some("multiplayer.requiredTexturePrompt.disconnect"), "{required} {action:?}");
    }
}

/// 能力 dedicated-server / 需求「要玩家装资源包」 / 场景「配置写错」
#[test]
fn bad_settings_are_reported() {
    let id = "00000000-0000-0000-0000-00000000002a";
    let start = |extra: &str| {
        let dir = TempDir::with(&format!("resource-pack={URL}\n{extra}"));
        let mut server = dir.start();
        (server.log_lines().join("\n"), server, dir)
    };
    let (log, mut server, _dir) = start(&format!("resource-pack-id={id}\nresource-pack-hash={SHA1}\nresource-pack-prompt=好看"));
    assert!(log.contains("resource-pack-hash") && log.contains("resource-pack-prompt"), "{log}");
    let mut c = Client::connect(&server, Line::Quic, "Alice");
    let (_, push) = pushed(&mut server, &mut c);
    assert_eq!((push.id.to_string().as_str(), push.hash, push.prompt), (id, SHA1.to_lowercase(), None));

    let (log, mut server, _dir) = start("resource-pack-sha1=xyz");
    assert!(log.contains("resource-pack-sha1"), "{log}");
    let mut c = Client::connect(&server, Line::Quic, "Alice");
    assert_eq!(pushed(&mut server, &mut c).1.hash, "");

    let (log, mut server, _dir) = start("resource-pack-id=abc");
    assert!(log.contains("resource-pack-id"), "{log}");
    let mut c = Client::connect(&server, Line::Quic, "Alice");
    run(&mut server, &mut c, "不推包，直接进", Client::joined);
}
