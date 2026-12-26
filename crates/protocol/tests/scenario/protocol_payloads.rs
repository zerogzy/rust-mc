//! 场景测试：模组消息的注册、协商、收发，和选择发给哪些玩家（能力 net-protocol）。
use crate::common;

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use common::*;
use net::{Channel, Message};
use protocol::*;
use world::id::Identifier;

// ---- 测试用的消息 ----

/// 内容是一段文字的模组消息。
trait Text: CustomPacketPayload {
    fn new(s: &str) -> Self;
    fn text(&self) -> &str;
}

macro_rules! payloads {
    ($($name:ident = $id:literal;)*) => {$(
        struct $name(String);
        impl CustomPacketPayload for $name {
            const ID: &'static str = $id;
        }
        impl Text for $name {
            fn new(s: &str) -> Self {
                $name(s.into())
            }
            fn text(&self) -> &str {
                &self.0
            }
        }
    )*};
}

payloads! {
    A = "rmc_test:a";
    B = "rmc_test:b";
    C = "rmc_test:c";
    // 和 `A` 同名、类型不同。
    SameAsA = "rmc_test:a";
    Vanilla = "minecraft:rmc_test";
}

fn codec<T: Text>() -> impl StreamCodec<Value = T> {
    codec::of(|o, v: &T| o.write_utf(v.text()), |i| Ok(T::new(&i.read_utf()?)))
}

type Log = Arc<Mutex<Vec<String>>>;

fn lines(log: &Log) -> Vec<String> {
    log.lock().unwrap().clone()
}

/// 把收到的内容记下来的处理器。
fn record<T: Text>(log: &Log) -> impl Fn(&T, &mut PayloadContext) + Send + Sync + 'static {
    let log = log.clone();
    move |p, _| log.lock().unwrap().push(p.text().into())
}

fn ignore<T: Text>(_: &T, _: &mut PayloadContext) {}

/// 丢掉链式调用返回的引用，让闭包没有返回值。
fn unit<T>(_: T) {}

// ---- 起服务端和客户端 ----

fn protocols(registry: Arc<NetworkRegistry>) -> Protocols {
    Protocols::new(registry, |b| b, |b| b).unwrap()
}

fn mod_info(id: &str, name: &str, version: &str) -> ModInfo {
    ModInfo { id: id.into(), name: name.into(), version: version.into() }
}

fn start_server(kind: Kind, registry: Arc<NetworkRegistry>, mods: Vec<ModInfo>) -> Server {
    let options = ServerOptions { mods, connection: options(kind), ..Default::default() };
    Server::new(protocols(registry), options, ServerData::default())
}

fn start_client(server: &Server, kind: Kind, name: &str, registry: Arc<NetworkRegistry>, mods: Vec<ModInfo>) -> Client {
    let options = ClientOptions { mods, ..ClientOptions::new(name) };
    Client::connect(server, kind, protocols(registry), options)
}

/// 轮流推进服务端和全部客户端，直到条件成立。
fn pump(what: &str, server: &mut Server, clients: &mut [Client], mut done: impl FnMut(&Server, &[Client]) -> bool) {
    wait_until(what, || {
        server.step();
        clients.iter_mut().for_each(Client::step);
        done(server, clients)
    });
}

/// 断言没有人断开；断开了就连原因一起报出来，不用等到超时。
fn assert_connected(server: &Server, clients: &[Client]) {
    assert!(server.left().is_empty(), "服务端报告有人离开：{:?}", server.left());
    for c in clients {
        assert!(c.disconnected().is_none(), "客户端断开了：{:?}", c.disconnected());
    }
}

/// 在游戏里的某个玩家。
fn player(server: &Server, name: &str) -> ConnectionHandle {
    let found = server.inner.players().find(|h| h.profile().is_some_and(|p| p.name == name));
    found.unwrap_or_else(|| panic!("{name} 不在游戏里")).clone()
}

// ---- 注册模组消息 ----

/// 断言注册失败，而且信息里有消息的名字。
fn assert_rejected(what: &str, name: &str, result: Result<Arc<NetworkRegistry>, RegistrationError>) {
    let Err(e) = result else { panic!("{what}：应该注册失败") };
    assert!(e.0.contains(name), "{what}：信息里没有 {name}：{}", e.0);
}

/// 能力 net-protocol / 需求「注册模组消息」 / 场景「注册时就报错的情况」
#[test]
fn registration_errors_name_the_payload() {
    assert_rejected(
        "命名空间是 minecraft",
        Vanilla::ID,
        NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").play_to_server(codec::<Vanilla>(), ignore);
        }),
    );
    for version in ["", "  "] {
        assert_rejected(
            "版本是空白",
            A::ID,
            NetworkRegistry::setup(|e| {
                e.registrar("rmc_test", version).play_to_server(codec::<A>(), ignore);
            }),
        );
    }
    assert_rejected(
        "用 versioned 换成空白版本",
        A::ID,
        NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").versioned(" ").configuration_to_server(codec::<A>(), ignore);
        }),
    );
    assert_rejected(
        "同一阶段注册两次",
        A::ID,
        NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").play_to_server(codec::<A>(), ignore).play_to_client(codec::<A>());
        }),
    );
    assert_rejected(
        "同一阶段两种类型用同一个名字",
        A::ID,
        NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").play_to_server(codec::<A>(), ignore);
            e.registrar("rmc_other", "1").play_to_server(codec::<SameAsA>(), ignore);
        }),
    );
    assert_rejected(
        "两个阶段通用的和单个阶段的重复",
        A::ID,
        NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").common_to_server(codec::<A>(), ignore).configuration_to_server(codec::<A>(), ignore);
        }),
    );

    // 发往客户端的（单向、双向、各阶段）没有客户端处理器；同时登记的 A 有，信息里要说的是 B。
    let to_client: [(&str, fn(&PayloadRegistrar)); 4] = [
        ("play_to_client", |r| unit(r.play_to_client(codec::<B>()))),
        ("configuration_to_client", |r| unit(r.configuration_to_client(codec::<B>()))),
        ("common_to_client", |r| unit(r.common_to_client(codec::<B>()))),
        ("play_bidirectional", |r| unit(r.play_bidirectional(codec::<B>(), ignore))),
    ];
    for (what, register) in to_client {
        assert_rejected(
            what,
            B::ID,
            NetworkRegistry::setup_client(
                |e| {
                    let r = e.registrar("rmc_test", "1");
                    r.play_to_client(codec::<A>());
                    register(&r);
                },
                |c| unit(c.register::<A>(ignore)),
            ),
        );
    }

    // 对照：不同阶段可以同名；处理器齐了就能注册。
    let ok = NetworkRegistry::setup_client(
        |e| {
            let r = e.registrar("rmc_test", "1");
            r.configuration_to_server(codec::<A>(), ignore).play_to_server(codec::<A>(), ignore);
            r.play_to_client(codec::<B>());
        },
        |c| unit(c.register::<B>(ignore)),
    );
    assert!(ok.is_ok(), "{:?}", ok.err());
}

/// 能力 net-protocol / 需求「注册模组消息」 / 场景「设置只影响之后的注册」
#[test]
fn optional_copy_does_not_change_the_original() {
    let registry = NetworkRegistry::setup(|e| {
        let r = e.registrar("rmc_test", "1");
        r.optional().play_to_server(codec::<A>(), ignore);
        r.play_to_server(codec::<B>(), ignore);
    })
    .unwrap();
    let mut server = start_server(Kind::Memory, registry, vec![]);

    // 只缺可选的 A：能进。
    let only_b = NetworkRegistry::setup(|e| unit(e.registrar("rmc_test", "1").play_to_server(codec::<B>(), ignore)));
    let mut client = start_client(&server, Kind::Memory, "OnlyB", only_b.unwrap(), vec![]);
    join(&mut server, &mut client);

    // 两种都缺：失败的只有 B。
    let mut client = start_client(&server, Kind::Memory, "Nothing", Arc::default(), vec![]);
    let failure = negotiation_failure(&mut server, &mut client);
    assert_eq!(channel_names(&failure), [B::ID]);
}

/// 能力 net-protocol / 需求「注册模组消息」 / 场景「设置只影响之后的注册」（换版本的副本）
#[test]
fn versioned_copy_does_not_change_the_original() {
    let registry = NetworkRegistry::setup(|e| {
        let r = e.registrar("rmc_test", "1");
        r.versioned("2").play_to_server(codec::<A>(), ignore);
        r.play_to_server(codec::<B>(), ignore);
    });
    let mut server = start_server(Kind::Memory, registry.unwrap(), vec![]);
    let all_two = NetworkRegistry::setup(|e| {
        e.registrar("rmc_test", "2").play_to_server(codec::<A>(), ignore).play_to_server(codec::<B>(), ignore);
    });
    let mut client = start_client(&server, Kind::Memory, "Two", all_two.unwrap(), vec![]);
    let failure = negotiation_failure(&mut server, &mut client);
    assert_eq!(channel_names(&failure), [B::ID]);
}

/// 能力 net-protocol / 需求「注册模组消息」（注册阶段结束后不能再改）
#[test]
fn registry_is_frozen_after_setup() {
    let mut kept = None;
    let registry = NetworkRegistry::setup(|e| {
        let r = e.registrar("rmc_test", "1");
        r.play_to_server(codec::<A>(), ignore);
        kept = Some(r);
    })
    .unwrap();
    // 偷偷留下的副本再注册：报错还是没有效果都可以，但登记好的表不能变。
    let kept = kept.unwrap();
    let _ = catch_unwind(AssertUnwindSafe(|| unit(kept.play_to_server(codec::<B>(), ignore))));

    let mut server = start_server(Kind::Memory, registry, vec![]);
    let both = NetworkRegistry::setup(|e| {
        let r = e.registrar("rmc_test", "1").optional();
        r.play_to_server(codec::<A>(), ignore).play_to_server(codec::<B>(), ignore);
    });
    let mut client = start_client(&server, Kind::Memory, "Late", both.unwrap(), vec![]);
    join(&mut server, &mut client);
    assert!(client.inner.handle().has_channel::<A>());
    assert!(!client.inner.handle().has_channel::<B>(), "注册结束后加的 B 进了表");
}

// ---- 协商模组消息通道 ----

const MISSING_ON_SERVER: &str = "neoforge.network.negotiation.failure.missing.client.server";
const MISSING_ON_CLIENT: &str = "neoforge.network.negotiation.failure.missing.server.client";
const VERSION_MISMATCH: &str = "neoforge.network.negotiation.failure.version.mismatch";

/// 推进到协商失败，返回客户端拿到的失败清单。
fn negotiation_failure(server: &mut Server, client: &mut Client) -> NegotiationFailure {
    let joined = server.joined();
    let reason = wait_disconnected(server, client);
    assert_eq!(reason.key(), Some("multiplayer.disconnect.incompatible"), "{reason:?}");
    assert!(!client.joined(), "协商失败不能进游戏");
    assert_eq!(server.joined(), joined, "协商失败不能报告玩家进入");
    let failure = client.events.iter().find_map(|e| match e {
        ClientEvent::Disconnected { failure, .. } => failure.clone(),
        _ => None,
    });
    failure.expect("客户端没有拿到失败清单")
}

fn channel_names(failure: &NegotiationFailure) -> Vec<&str> {
    failure.channels.iter().map(|(id, _)| id.as_str()).collect()
}

/// 包着模组名的原因：`…failure.mod`（模组名, 原因）。
fn of_mod(name: &str, reason: Component) -> Component {
    Component::Translatable {
        key: "neoforge.network.negotiation.failure.mod".into(),
        args: vec![Component::literal(name), reason],
    }
}

/// 两边都有的模组，不该出现在差别里。
fn shared_mod() -> ModInfo {
    mod_info("rmc_shared", "两边都有", "1.0")
}

/// 能力 net-protocol / 需求「协商模组消息通道」 / 场景「缺少模组」
#[test]
fn missing_mod_disconnects_with_details() {
    let extra = mod_info("rmc_test", "测试模组", "3.1");
    let with = vec![shared_mod(), extra.clone()];
    let without = vec![shared_mod()];
    // 游戏阶段和配置阶段的消息各试一次。
    let register: [fn(&PayloadRegistrar); 2] = [
        |r| unit(r.play_to_server(codec::<A>(), ignore)),
        |r| unit(r.configuration_to_server(codec::<A>(), ignore)),
    ];
    for kind in [Kind::Memory, Kind::Quic] {
        for register in register {
            let registry = NetworkRegistry::setup(|e| register(&e.registrar("rmc_test", "1"))).unwrap();

            let mut server = start_server(kind, registry.clone(), with.clone());
            let mut client = start_client(&server, kind, "Lacks", Arc::default(), without.clone());
            let failure = negotiation_failure(&mut server, &mut client);
            let reason = of_mod("测试模组", Component::translatable(MISSING_ON_CLIENT));
            assert_eq!(failure.channels, [(A::ID.to_string(), reason)], "{kind:?} 客户端没装");
            let mods = ModDifference { missing_on_client: vec![extra.clone()], ..Default::default() };
            assert_eq!(failure.mods, mods, "{kind:?} 客户端没装");

            let mut server = start_server(kind, Arc::default(), without.clone());
            let mut client = start_client(&server, kind, "Extra", registry, with.clone());
            let failure = negotiation_failure(&mut server, &mut client);
            let reason = of_mod("测试模组", Component::translatable(MISSING_ON_SERVER));
            assert_eq!(failure.channels, [(A::ID.to_string(), reason)], "{kind:?} 服务端没装");
            let mods = ModDifference { missing_on_server: vec![extra.clone()], ..Default::default() };
            assert_eq!(failure.mods, mods, "{kind:?} 服务端没装");
        }
    }
}

/// 能力 net-protocol / 需求「协商模组消息通道」 / 场景「版本不同」
#[test]
fn version_mismatch_disconnects_with_both_versions() {
    let registry = |version: &str| {
        NetworkRegistry::setup(|e| unit(e.registrar("rmc_test", version).play_to_server(codec::<A>(), ignore))).unwrap()
    };
    let on_server = mod_info("rmc_test", "测试模组", "1.0");
    let on_client = mod_info("rmc_test", "测试模组", "2.0");
    let mut server = start_server(Kind::Memory, registry("1"), vec![shared_mod(), on_server.clone()]);
    let mut client = start_client(&server, Kind::Memory, "Newer", registry("2"), vec![shared_mod(), on_client]);
    let failure = negotiation_failure(&mut server, &mut client);
    // 参数的次序照 NeoForge：先客户端的版本，再服务端的。
    let reason = of_mod("测试模组", Component::translatable_with(VERSION_MISMATCH, ["2", "1"]));
    assert_eq!(failure.channels, [(A::ID.to_string(), reason)]);
    let mods = ModDifference { different_version: vec![(on_server, "2.0".into())], ..Default::default() };
    assert_eq!(failure.mods, mods);
}

/// 能力 net-protocol / 需求「协商模组消息通道」 / 场景「方向不同」
#[test]
fn flow_mismatch_disconnects() {
    let to_server: fn(&PayloadRegistrar) = |r| unit(r.play_to_server(codec::<A>(), ignore));
    let to_client: fn(&PayloadRegistrar) = |r| unit(r.play_to_client(codec::<A>()));
    let both: fn(&PayloadRegistrar) = |r| unit(r.play_bidirectional(codec::<A>(), ignore));
    // 后两行是一边限定方向、另一边双向，照 design.md D7 第 3 步也算不符。
    let cases = [
        (to_client, to_server, "client.mismatch"),
        (to_server, to_client, "client.mismatch"),
        (to_client, both, "client.missing"),
        (both, to_client, "server.missing"),
    ];
    let registry =
        |register: fn(&PayloadRegistrar)| NetworkRegistry::setup(|e| register(&e.registrar("rmc_test", "1"))).unwrap();
    for (on_server, on_client, key) in cases {
        let mods = vec![mod_info("rmc_test", "测试模组", "1")];
        let mut server = start_server(Kind::Memory, registry(on_server), mods.clone());
        let mut client = start_client(&server, Kind::Memory, "Flow", registry(on_client), mods);
        let failure = negotiation_failure(&mut server, &mut client);
        assert_eq!(channel_names(&failure), [A::ID]);
        let reason = &failure.channels[0].1;
        assert_eq!(reason.key(), Some("neoforge.network.negotiation.failure.mod"));
        assert_eq!(reason.args()[0], Component::literal("测试模组"));
        let inner = reason.args()[1].key().unwrap();
        assert_eq!(inner, format!("neoforge.network.negotiation.failure.flow.{key}"));
        assert_eq!(failure.mods, ModDifference::default());
    }
}

/// 能力 net-protocol / 需求「协商模组消息通道」 / 场景「可选的缺了」
#[test]
fn missing_optional_channel_still_joins() {
    for kind in ALL {
        let (server_log, client_log) = (Log::default(), Log::default());
        // A 两边都有；B 只有服务端有，C 只有客户端有，都是可选的。
        let on_server = NetworkRegistry::setup(|e| {
            let r = e.registrar("rmc_test", "1");
            r.play_bidirectional(codec::<A>(), record(&server_log));
            r.optional().play_to_client(codec::<B>());
        });
        let on_client = NetworkRegistry::setup_client(
            |e| {
                let r = e.registrar("rmc_test", "1");
                r.play_bidirectional(codec::<A>(), ignore);
                r.optional().play_to_server(codec::<C>(), ignore);
            },
            |c| unit(c.register::<A>(record(&client_log))),
        );
        let mut server = start_server(kind, on_server.unwrap(), vec![mod_info("rmc_s", "服务端的", "1")]);
        let mods = vec![mod_info("rmc_c", "客户端的", "1")];
        let mut client = start_client(&server, kind, "Optional", on_client.unwrap(), mods);
        join(&mut server, &mut client);

        let handle = player(&server, "Optional");
        assert!(handle.has_channel::<A>() && client.inner.handle().has_channel::<A>(), "{kind:?}");
        assert!(!handle.has_channel::<B>(), "{kind:?}");
        assert!(!client.inner.handle().has_channel::<C>(), "{kind:?}");
        let e = handle.send_payload(B::new("没人要"));
        assert!(matches!(&e, Err(SendError::NoChannel(s)) if s.contains(B::ID)), "{kind:?} {e:?}");
        let e = client.inner.send_payload(C::new("没人要"));
        assert!(matches!(&e, Err(SendError::NoChannel(s)) if s.contains(C::ID)), "{kind:?} {e:?}");

        // 连接没断，两个方向照常。
        handle.send_payload(A::new("下行")).unwrap();
        client.inner.send_payload(A::new("上行")).unwrap();
        pump("两边都收到 A", &mut server, std::slice::from_mut(&mut client), |s, c| {
            assert_connected(s, c);
            !lines(&server_log).is_empty() && !lines(&client_log).is_empty()
        });
        assert_eq!((lines(&server_log), lines(&client_log)), (vec!["上行".to_string()], vec!["下行".to_string()]));
        assert!(client.disconnected().is_none() && server.left().is_empty(), "{kind:?}");
    }
}

// ---- 收发模组消息 ----

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「一问一答」
#[test]
fn request_and_reply() {
    for kind in ALL {
        let (questions, answers) = (Log::default(), Log::default());
        let register = |e: &mut RegisterPayloadHandlersEvent| {
            let log = questions.clone();
            let r = e.registrar("rmc_test", "1");
            r.play_to_server(codec::<A>(), move |p: &A, ctx| {
                assert_eq!((ctx.flow(), ctx.protocol()), (PacketFlow::Serverbound, ConnectionProtocol::Play));
                log.lock().unwrap().push(format!("{}：{}", ctx.profile().name, p.0));
                ctx.reply(B(format!("答 {}", p.0))).unwrap();
            });
            r.play_to_client(codec::<B>());
        };
        let on_server = NetworkRegistry::setup(register).unwrap();
        let on_client = NetworkRegistry::setup_client(register, |c| unit(c.register::<B>(record(&answers)))).unwrap();
        let mut server = start_server(kind, on_server, vec![]);
        let mut client = start_client(&server, kind, "Asker", on_client, vec![]);
        join(&mut server, &mut client);
        let long = "石a🪨".repeat(3000);
        client.inner.send_payload(A::new("一")).unwrap();
        client.inner.send_payload(A::new(&long)).unwrap();
        pump("收到两个回答", &mut server, std::slice::from_mut(&mut client), |s, c| {
            assert_connected(s, c);
            lines(&answers).len() == 2
        });
        assert_eq!(lines(&questions), ["Asker：一".to_string(), format!("Asker：{long}")], "{kind:?}");
        assert_eq!(lines(&answers), ["答 一".to_string(), format!("答 {long}")], "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「一问一答」（单人游戏：两端在同一个程序里，用同一份登记）
#[test]
fn request_and_reply_with_shared_registry() {
    for kind in [Kind::Memory, Kind::MemoryEncoded] {
        let answers = Log::default();
        let registry = NetworkRegistry::setup_client(
            |e| {
                let r = e.registrar("rmc_test", "1");
                r.play_to_server(codec::<A>(), |p: &A, ctx| ctx.reply(B(format!("答 {}", p.0))).unwrap());
                r.play_to_client(codec::<B>());
            },
            |c| unit(c.register::<B>(record(&answers))),
        )
        .unwrap();
        let mut server = start_server(kind, registry.clone(), vec![]);
        let mut client = start_client(&server, kind, "Single", registry, vec![]);
        join(&mut server, &mut client);
        client.inner.send_payload(A::new("一")).unwrap();
        pump("收到回答", &mut server, std::slice::from_mut(&mut client), |s, c| {
            assert_connected(s, c);
            !lines(&answers).is_empty()
        });
        assert_eq!(lines(&answers), ["答 一"], "{kind:?}");
    }
}

/// 调用方给 `process` 的对象。
#[derive(Default)]
struct World(Vec<String>);

/// 在游戏线程执行的处理器：改调用方给的对象。
fn on_main(p: &A, ctx: &mut PayloadContext) {
    assert!(ctx.host::<String>().is_none(), "类型不对的不能拿到");
    ctx.host::<World>().expect("Main 处理器拿不到调用方的对象").0.push(format!("Main {}", p.0));
}

/// 在 `tick` 里执行的处理器：记到 `log`，再交一件活。
fn on_network(log: &Log) -> impl Fn(&B, &mut PayloadContext) + Send + Sync + 'static {
    let log = log.clone();
    move |p, ctx| {
        let host = if ctx.host::<World>().is_some() { "，拿到了对象" } else { "" };
        log.lock().unwrap().push(format!("Network {}{host}", p.0));
        let text = format!("活 {}", p.0);
        ctx.enqueue_work(move |ctx| ctx.host::<World>().expect("活拿不到调用方的对象").0.push(text));
    }
}

const NETWORK_LOG: [&str; 2] = ["Network 2", "Network 4"];
const MAIN_LOG: [&str; 4] = ["Main 1", "活 2", "Main 3", "活 4"];

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「在哪里执行」（服务端）
#[test]
fn handler_threads_on_server() {
    for kind in ALL {
        let log = Log::default();
        let register = |e: &mut RegisterPayloadHandlersEvent| {
            let r = e.registrar("rmc_test", "1");
            r.executes_on(HandlerThread::Network).play_to_server(codec::<B>(), on_network(&log));
            // 上一行的设置不影响原来的，默认是 `Main`。
            r.play_to_server(codec::<A>(), on_main);
        };
        let registry = NetworkRegistry::setup(register).unwrap();
        let mut server = start_server(kind, registry.clone(), vec![]);
        let mut client = start_client(&server, kind, "Threads", registry, vec![]);
        join(&mut server, &mut client);
        client.inner.send_payload(A::new("1")).unwrap();
        client.inner.send_payload(B::new("2")).unwrap();
        client.inner.send_payload(A::new("3")).unwrap();
        client.inner.send_payload(B::new("4")).unwrap();
        // 只调服务端的 `tick`。同一条通道有序，最后一条的处理器执行了，前面的就都到了。
        wait_until("Network 处理器执行", || {
            client.step();
            server.inner.tick(&mut server.hooks);
            lines(&log).len() == 2
        });
        assert_eq!(lines(&log), NETWORK_LOG, "{kind:?}");
        let mut world = World::default();
        server.inner.process(&mut world, |_, e| panic!("不该有事件：{e:?}"));
        assert_eq!(world.0, MAIN_LOG, "{kind:?}");
        assert_eq!(lines(&log), NETWORK_LOG, "{kind:?} process 里不该再执行 Network 处理器");
        // 再调一次，不会重复执行。
        server.inner.process(&mut world, |_, e| panic!("不该有事件：{e:?}"));
        assert_eq!(world.0, MAIN_LOG, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「在哪里执行」（客户端）
#[test]
fn handler_threads_on_client() {
    for kind in ALL {
        let log = Log::default();
        let register = |e: &mut RegisterPayloadHandlersEvent| {
            e.registrar("rmc_test", "1").play_to_client(codec::<A>()).play_to_client(codec::<B>());
        };
        let on_client = NetworkRegistry::setup_client(register, |c| {
            c.register::<A>(on_main).register_on::<B>(HandlerThread::Network, on_network(&log));
        });
        let mut server = start_server(kind, NetworkRegistry::setup(register).unwrap(), vec![]);
        let mut client = start_client(&server, kind, "Threads", on_client.unwrap(), vec![]);
        join(&mut server, &mut client);
        let handle = player(&server, "Threads");
        handle.send_payload(A::new("1")).unwrap();
        handle.send_payload(B::new("2")).unwrap();
        handle.send_payload(A::new("3")).unwrap();
        handle.send_payload(B::new("4")).unwrap();
        wait_until("Network 处理器执行", || {
            server.step();
            client.inner.tick(&mut ());
            assert!(client.inner.closed().is_none(), "{kind:?} 客户端断开了：{:?}", client.inner.closed());
            lines(&log).len() == 2
        });
        assert_eq!(lines(&log), NETWORK_LOG, "{kind:?}");
        let mut world = World::default();
        client.inner.process(&mut world, |_, e| panic!("不该有事件：{e:?}"));
        assert_eq!(world.0, MAIN_LOG, "{kind:?}");
        assert_eq!(lines(&log), NETWORK_LOG, "{kind:?} process 里不该再执行 Network 处理器");
    }
}

/// 绕开发送时的检查，照 design.md D4 手写一条 `custom_payload`，从 `from` 底下的传输连接发出去。
fn send_raw(from: &ConnectionHandle, phase: ConnectionProtocol, flow: PacketFlow, name: &str, text: &str) {
    let info = protocols(Arc::default()).get(phase, flow).bind(None);
    let (packet_id, ..) = info.list_packets().find(|(_, t, _)| t.id == "minecraft:custom_payload").unwrap();
    let mut out = FriendlyByteBuf::new();
    let channel = match phase {
        ConnectionProtocol::Configuration => {
            out.write_byte(1);
            0
        }
        ConnectionProtocol::Play => 6,
        ConnectionProtocol::Login => unreachable!("登录阶段没有模组消息"),
    };
    out.write_var_int(packet_id as i32 + 1);
    out.write_utf(name).unwrap();
    out.write_utf(text).unwrap();
    from.transport().try_send(Channel::Reliable(channel), Message::from(out.into_vec())).unwrap();
}

/// 服务端登记了、客户端没有的可选消息（`B`），和两边都没有的消息。
const NOT_NEGOTIATED: [&str; 2] = [B::ID, "rmc_test:nobody_has_this"];

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「没协商过的消息」（游戏阶段，发往服务端）
#[test]
fn unnegotiated_payload_to_server_disconnects() {
    for kind in [Kind::MemoryEncoded, Kind::Quic, Kind::Ws] {
        for name in NOT_NEGOTIATED {
            let log = Log::default();
            let on_server = NetworkRegistry::setup(|e| {
                let r = e.registrar("rmc_test", "1");
                r.play_to_server(codec::<A>(), record(&log));
                r.optional().play_to_server(codec::<B>(), record(&log));
            });
            let on_client =
                NetworkRegistry::setup(|e| unit(e.registrar("rmc_test", "1").play_to_server(codec::<A>(), ignore)));
            let mut server = start_server(kind, on_server.unwrap(), vec![]);
            let mut client = start_client(&server, kind, "Raw", on_client.unwrap(), vec![]);
            join(&mut server, &mut client);
            // 先手写一条协商过的，说明字节的写法是对的。
            let handle = client.inner.handle().clone();
            send_raw(&handle, ConnectionProtocol::Play, PacketFlow::Serverbound, A::ID, "协商过");
            let clients = std::slice::from_mut(&mut client);
            pump("协商过的送到", &mut server, clients, |_, _| !lines(&log).is_empty());

            send_raw(&handle, ConnectionProtocol::Play, PacketFlow::Serverbound, name, "没协商");
            pump("服务端断开", &mut server, clients, |s, c| !s.left().is_empty() && c[0].disconnected().is_some());
            let left = server.left();
            assert_eq!(left.len(), 1);
            let LeaveReason::Disconnected(reason) = &left[0] else { panic!("{left:?}") };
            assert!(reason.to_string().contains(name), "{kind:?} 原因里没有 {name}：{reason:?}");
            assert_eq!(lines(&log), ["协商过"], "{kind:?} 没协商过的交给了处理器");
        }
    }
}

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「没协商过的消息」（配置阶段，发往服务端）
#[test]
fn unnegotiated_payload_in_configuration_disconnects() {
    for name in NOT_NEGOTIATED {
        let kind = Kind::Quic;
        let log = Log::default();
        let on_server = NetworkRegistry::setup(|e| {
            let r = e.registrar("rmc_test", "1");
            r.configuration_to_server(codec::<A>(), record(&log));
            r.optional().configuration_to_server(codec::<B>(), record(&log));
        });
        let on_client =
            NetworkRegistry::setup(|e| unit(e.registrar("rmc_test", "1").configuration_to_server(codec::<A>(), ignore)));
        let mut server = start_server(kind, on_server.unwrap(), vec![]);
        // 停在等出生点，这时协商已经做完。
        server.hooks.spawn_ready = false;
        let mut client = start_client(&server, kind, "Raw", on_client.unwrap(), vec![]);
        let clients = std::slice::from_mut(&mut client);
        pump("协商完", &mut server, clients, |_, c| c[0].inner.handle().has_channel::<A>());
        let handle = clients[0].inner.handle().clone();
        send_raw(&handle, ConnectionProtocol::Configuration, PacketFlow::Serverbound, A::ID, "协商过");
        pump("协商过的送到", &mut server, clients, |_, _| !lines(&log).is_empty());

        send_raw(&handle, ConnectionProtocol::Configuration, PacketFlow::Serverbound, name, "没协商");
        let reason = wait_disconnected(&mut server, &mut client);
        assert!(reason.to_string().contains(name), "原因里没有 {name}：{reason:?}");
        assert_eq!(lines(&log), ["协商过"], "没协商过的交给了处理器");
        assert_eq!(server.joined(), 0);
    }
}

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「没协商过的消息」（游戏阶段，发往客户端）
#[test]
fn unnegotiated_payload_to_client_disconnects() {
    for name in NOT_NEGOTIATED {
        let kind = Kind::Quic;
        let log = Log::default();
        let on_client = NetworkRegistry::setup_client(
            |e| {
                let r = e.registrar("rmc_test", "1");
                r.play_to_client(codec::<A>());
                r.optional().play_to_client(codec::<B>());
            },
            |c| unit(c.register::<A>(record(&log)).register::<B>(record(&log))),
        );
        let on_server = NetworkRegistry::setup(|e| unit(e.registrar("rmc_test", "1").play_to_client(codec::<A>())));
        let mut server = start_server(kind, on_server.unwrap(), vec![]);
        let mut client = start_client(&server, kind, "Raw", on_client.unwrap(), vec![]);
        join(&mut server, &mut client);
        let handle = player(&server, "Raw");
        send_raw(&handle, ConnectionProtocol::Play, PacketFlow::Clientbound, A::ID, "协商过");
        let clients = std::slice::from_mut(&mut client);
        pump("协商过的送到", &mut server, clients, |_, _| !lines(&log).is_empty());

        send_raw(&handle, ConnectionProtocol::Play, PacketFlow::Clientbound, name, "没协商");
        let reason = wait_disconnected(&mut server, &mut client);
        assert!(reason.to_string().contains(name), "原因里没有 {name}：{reason:?}");
        assert_eq!(lines(&log), ["协商过"], "没协商过的交给了处理器");
    }
}

/// 能力 net-protocol / 需求「收发模组消息」 / 场景「处理器出错」
#[test]
fn panicking_handler_only_drops_that_player() {
    let register = |e: &mut RegisterPayloadHandlersEvent| {
        let r = e.registrar("rmc_test", "1");
        r.play_to_server(codec::<A>(), |p: &A, ctx| match p.0.as_str() {
            "出错" => panic!("测试故意的：Main 处理器"),
            s => ctx.reply(C(format!("答 {s}"))).unwrap(),
        });
        r.executes_on(HandlerThread::Network).play_to_server(codec::<B>(), |p: &B, ctx| match p.0.as_str() {
            "出错" => panic!("测试故意的：Network 处理器"),
            _ => ctx.enqueue_work(|_| panic!("测试故意的：enqueue_work 交来的活")),
        });
        r.play_to_client(codec::<C>());
    };
    let answers = Log::default();
    let on_server = NetworkRegistry::setup(register).unwrap();
    let on_client = NetworkRegistry::setup_client(register, |c| unit(c.register::<C>(record(&answers)))).unwrap();
    let mut server = start_server(Kind::Memory, on_server, vec![]);
    let mut good = start_client(&server, Kind::Quic, "Good", on_client.clone(), vec![]);
    join(&mut server, &mut good);
    let mut clients = vec![good];

    let breaks: [(&str, fn(&Client)); 3] = [
        ("BadMain", |c| c.inner.send_payload(A::new("出错")).unwrap()),
        ("BadNetwork", |c| c.inner.send_payload(B::new("出错")).unwrap()),
        ("BadWork", |c| c.inner.send_payload(B::new("交活")).unwrap()),
    ];
    for (i, (name, send)) in breaks.into_iter().enumerate() {
        let mut bad = start_client(&server, Kind::Quic, name, on_client.clone(), vec![]);
        join(&mut server, &mut bad);
        let bad_handle = player(&server, name);
        send(&bad);
        clients.push(bad);
        pump(name, &mut server, &mut clients, |s, c| s.left().len() == i + 1 && c[i + 1].disconnected().is_some());
        let last = server.events.iter().rev().find_map(|e| match e {
            ServerEvent::PlayerLeft { connection, .. } => Some(connection.clone()),
            _ => None,
        });
        assert!(last == Some(bad_handle), "{name}：断开的不是出错的玩家");

        // 其他人照常收发。
        clients[0].inner.send_payload(A::new(name)).unwrap();
        pump("好的玩家收到回答", &mut server, &mut clients, |_, _| lines(&answers).len() == i + 1);
        assert_eq!(lines(&answers)[i], format!("答 {name}"));
        assert!(clients[0].disconnected().is_none());
        assert_eq!(server.left().len(), i + 1);
    }
    assert_eq!(server.inner.players().count(), 1);
}

// ---- 选择发给哪些玩家 ----

/// 测试用的世界：谁在哪、谁在看什么。
#[derive(Default)]
struct Source {
    players: Vec<PlayerRef>,
    chunks: HashMap<(Identifier, [i32; 2]), Vec<ConnectionHandle>>,
    entities: HashMap<i32, Vec<ConnectionHandle>>,
    player_entities: HashMap<i32, ConnectionHandle>,
}

impl PlayerSource for Source {
    fn players(&self) -> Vec<PlayerRef> {
        self.players.clone()
    }

    fn tracking_chunk(&self, dimension: Identifier, chunk: [i32; 2]) -> Vec<ConnectionHandle> {
        self.chunks.get(&(dimension, chunk)).cloned().unwrap_or_default()
    }

    fn tracking_entity(&self, entity: i32) -> Vec<ConnectionHandle> {
        self.entities.get(&entity).cloned().unwrap_or_default()
    }

    fn player_of(&self, entity: i32) -> Option<ConnectionHandle> {
        self.player_entities.get(&entity).cloned()
    }
}

/// 发往客户端的 A（必需）、B、C；`has_b` 为假的一端没有可选的 B。
fn to_client(has_b: bool) -> impl Fn(&mut RegisterPayloadHandlersEvent) {
    move |e| {
        let r = e.registrar("rmc_test", "1");
        r.play_to_client(codec::<A>()).play_to_client(codec::<C>());
        if has_b {
            r.optional().play_to_client(codec::<B>());
        }
    }
}

/// 起一个服务端和几个客户端，全部进游戏。返回每个客户端收到的内容和服务端的句柄。
fn start_players(players: &[(&str, Kind, bool)]) -> (Server, Vec<Client>, Vec<Log>, Vec<ConnectionHandle>) {
    // 有人用强制编码的内存通道时，服务端也要打开强制编码。
    let encoded = players.iter().any(|p| p.1 == Kind::MemoryEncoded);
    let server_kind = if encoded { Kind::MemoryEncoded } else { Kind::Memory };
    let mut server = start_server(server_kind, NetworkRegistry::setup(to_client(true)).unwrap(), vec![]);
    let (mut clients, mut logs, mut handles) = (vec![], vec![], vec![]);
    for &(name, kind, has_b) in players {
        let log = Log::default();
        let registry = NetworkRegistry::setup_client(to_client(has_b), |c| {
            c.register::<A>(record(&log)).register::<C>(record(&log));
            if has_b {
                c.register::<B>(record(&log));
            }
        });
        let mut client = start_client(&server, kind, name, registry.unwrap(), vec![]);
        join(&mut server, &mut client);
        handles.push(player(&server, name));
        clients.push(client);
        logs.push(log);
    }
    (server, clients, logs, handles)
}

/// 给每个人直接发一条“结束”，等都收到。模组消息都走一条通道，所以这之后没收到的就是没发。
fn finish(server: &mut Server, clients: &mut [Client], logs: &[Log], handles: &[ConnectionHandle]) {
    for h in handles {
        h.send_payload(A::new("结束")).unwrap();
    }
    pump("每个人都收到结束", server, clients, |s, c| {
        assert_connected(s, c);
        logs.iter().all(|l| lines(l).last().is_some_and(|s| s == "结束"))
    });
}

/// 能力 net-protocol / 需求「选择发给哪些玩家」 / 场景「各种选法」
#[test]
fn distributor_selects_exactly_the_right_players() {
    let (mut server, mut clients, logs, h) = start_players(&[
        ("P0", Kind::Memory, true),
        ("P1", Kind::Quic, true),
        ("P2", Kind::Ws, true),
        ("P3", Kind::Memory, true),
        ("P4", Kind::Quic, true),
    ]);
    let (over, nether) = (id("rmc_test:over"), id("rmc_test:nether"));
    let at = |i: usize, dimension, position| PlayerRef { connection: h[i].clone(), dimension, position };
    let source = Source {
        players: vec![
            at(0, over, [0.0, 64.0, 0.0]),
            // 离原点正好 5。
            at(1, over, [3.0, 64.0, 4.0]),
            at(2, over, [3.0, 64.0, 3.9]),
            // 坐标在范围里，但在另一个维度。
            at(3, nether, [0.0, 64.0, 0.0]),
            // 水平方向在范围里，高度不在。
            at(4, over, [0.0, 70.0, 0.0]),
        ],
        chunks: HashMap::from([
            ((over, [0, 0]), vec![h[0].clone(), h[2].clone()]),
            ((nether, [0, 0]), vec![h[3].clone()]),
        ]),
        // 7 号实体是 P0 自己，8 号不是玩家。
        entities: HashMap::from([(7, vec![h[1].clone(), h[2].clone()]), (8, vec![h[4].clone()])]),
        player_entities: HashMap::from([(7, h[0].clone())]),
    };
    let to = PacketDistributor::new(&source);
    let center = [0.0, 64.0, 0.0];
    let mut expected = vec![Vec::<String>::new(); h.len()];
    let mut check = |what: &str, players: &[usize], skipped: Vec<Skipped>| {
        assert!(skipped.is_empty(), "{what}：{skipped:?}");
        players.iter().for_each(|&i| expected[i].push(what.into()));
    };

    to.send_to_player(&h[1], A::new("单人")).unwrap();
    check("单人", &[1], vec![]);
    check("主世界", &[0, 1, 2, 4], to.send_to_players_in_dimension(over, A::new("主世界")));
    check("下界", &[3], to.send_to_players_in_dimension(nether, A::new("下界")));
    check("附近", &[0, 2], to.send_to_players_near(over, None, center, 5.0, A::new("附近")));
    check("附近除 P0", &[2], to.send_to_players_near(over, Some(&h[0]), center, 5.0, A::new("附近除 P0")));
    check("下界附近", &[3], to.send_to_players_near(nether, None, center, 5.0, A::new("下界附近")));
    check("全部", &[0, 1, 2, 3, 4], to.send_to_all_players(A::new("全部")));
    check("看着 7", &[1, 2], to.send_to_players_tracking_entity(7, A::new("看着 7")));
    check("看着 7 和自己", &[0, 1, 2], to.send_to_players_tracking_entity_and_self(7, A::new("看着 7 和自己")));
    check("看着 8 和自己", &[4], to.send_to_players_tracking_entity_and_self(8, A::new("看着 8 和自己")));
    check("主世界区块", &[0, 2], to.send_to_players_tracking_chunk(over, [0, 0], A::new("主世界区块")));
    check("下界区块", &[3], to.send_to_players_tracking_chunk(nether, [0, 0], A::new("下界区块")));
    check("没人看的区块", &[], to.send_to_players_tracking_chunk(over, [1, 0], A::new("没人看的区块")));

    finish(&mut server, &mut clients, &logs, &h);
    for (i, log) in logs.iter().enumerate() {
        expected[i].push("结束".into());
        assert_eq!(lines(log), expected[i], "P{i}");
    }
}

/// 每个人都在同一个维度的世界。
fn everyone(handles: &[ConnectionHandle]) -> Source {
    let at = |h: &ConnectionHandle| PlayerRef {
        connection: h.clone(),
        dimension: id("rmc_test:over"),
        position: [0.0; 3],
    };
    Source { players: handles.iter().map(at).collect(), ..Default::default() }
}

/// 能力 net-protocol / 需求「选择发给哪些玩家」 / 场景「有人没有这个通道」
#[test]
fn broadcast_skips_players_without_the_channel() {
    // 没装的排在中间，后面的人也要收到。
    let (mut server, mut clients, logs, h) = start_players(&[
        ("P0", Kind::Memory, true),
        ("P1", Kind::Quic, false),
        ("P2", Kind::Ws, true),
        ("P3", Kind::Quic, true),
    ]);
    let source = everyone(&h);
    let skipped = PacketDistributor::new(&source).send_to_all_players(B::new("可选的"));
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    assert!(skipped[0].connection == h[1], "跳过的不是 P1");
    assert!(matches!(&skipped[0].error, SendError::NoChannel(s) if s.contains(B::ID)), "{:?}", skipped[0].error);

    finish(&mut server, &mut clients, &logs, &h);
    for (i, log) in logs.iter().enumerate() {
        let expected: &[&str] = if i == 1 { &["结束"] } else { &["可选的", "结束"] };
        assert_eq!(lines(log), expected, "P{i}");
    }
}

/// 三条消息一次发出，断言没有 B 的客户端一次性收到另外两条。
fn check_three_at_once(send: impl Fn(&PacketDistributor, &ConnectionHandle, Payloads)) {
    for kind in ALL {
        let (mut server, mut clients, logs, h) = start_players(&[("P0", kind, false)]);
        let source = everyone(&h);
        let received = |c: &Client| c.inner.handle().transport().stats().messages_received;
        let before = received(&clients[0]);
        let three = Payloads(vec![AnyPayload::new(A::new("甲")), AnyPayload::new(B::new("乙")), AnyPayload::new(C::new("丙"))]);
        send(&PacketDistributor::new(&source), &h[0], three);
        pump("收到两条", &mut server, &mut clients, |s, c| {
            assert_connected(s, c);
            let n = lines(&logs[0]).len();
            assert_ne!(n, 1, "{kind:?} 两条不是一次性收到的");
            n > 0
        });
        assert_eq!(lines(&logs[0]), ["甲", "丙"], "{kind:?}");
        // 上面可能碰巧同一次 `tick` 收到，再看传输层：两条装在一条消息里。
        assert_eq!(received(&clients[0]) - before, 1, "{kind:?} 不是一条消息");
        finish(&mut server, &mut clients, &logs, &h);
        assert_eq!(lines(&logs[0]), ["甲", "丙", "结束"], "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「选择发给哪些玩家」 / 场景「一次发几条」（群发）
#[test]
fn several_payloads_arrive_together_broadcast() {
    check_three_at_once(|to, _, three| {
        let skipped = to.send_to_all_players(three);
        assert!(skipped.is_empty(), "{skipped:?}");
    });
}

/// 能力 net-protocol / 需求「选择发给哪些玩家」 / 场景「一次发几条」（发给单人）
#[test]
fn several_payloads_arrive_together_single_player() {
    check_three_at_once(|to, player, three| to.send_to_player(player, three).unwrap());
}
