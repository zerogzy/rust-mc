//! 能力 net-protocol 的场景测试：登录时验证账号、档案的属性。
//!
//! 账号服务器是内存里的假对象 [`Accounts`]：客户端那头登记、服务端那头查询，两边给的字符串都记下来。

use crate::common;

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use common::*;
use net::{Channel, CloseReason, Limits, Message};
use protocol::codec::StreamCodec;
use protocol::codec::byte_buf_codecs::STRING_UTF8;
use protocol::game::chat::{ClientboundPlayerInfoUpdate, PlayerInfoAction, PlayerInfoActions, PlayerInfoEntry};
use protocol::packets::{ClientboundHello, Disconnect, Hello, LoginFinished, ServerboundKey};
use protocol::*;

// ---------- 假的账号服务器 ----------

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    /// 名字和字符串都登记过才给档案。
    Registered,
    /// 登记照收，查的时候说没有。
    NotFound,
    /// 查的时候连不上。
    Down,
    /// 不管登记过没有都给档案：服务端自己漏查了什么，玩家就会进来。
    Anyone,
}

#[derive(Default)]
struct State {
    /// 客户端登记的（名字，字符串）。
    joined: Vec<(String, String)>,
    /// 服务端查询的（名字，字符串）。
    asked: Vec<(String, String)>,
    released: bool,
    /// 卡在查询里的线程数。
    waiting: usize,
}

struct Accounts {
    answer: Answer,
    /// 查这个名字时一直不回答，直到 `release`。
    stuck: Option<&'static str>,
    state: Mutex<State>,
    changed: Condvar,
}

impl Accounts {
    fn new(answer: Answer, stuck: Option<&'static str>) -> Arc<Accounts> {
        Arc::new(Accounts { answer, stuck, state: Mutex::default(), changed: Condvar::new() })
    }

    fn joined(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().joined.clone()
    }

    fn asked(&self) -> Vec<(String, String)> {
        self.state.lock().unwrap().asked.clone()
    }

    fn release(&self) {
        self.state.lock().unwrap().released = true;
        self.changed.notify_all();
    }

    /// 放行卡住的查询，等那些线程都出来。
    fn release_and_wait(&self) {
        self.release();
        wait_until("卡住的查询退出", || self.state.lock().unwrap().waiting == 0);
    }
}

/// 测试中途失败时也放行卡住的线程。
struct ReleaseOnDrop(Arc<Accounts>);

impl Drop for ReleaseOnDrop {
    fn drop(&mut self) {
        self.0.release();
    }
}

impl SessionVerifier for Accounts {
    fn has_joined(
        &self,
        name: &str,
        server_hash: &str,
        _ip: Option<std::net::IpAddr>,
    ) -> Result<Option<GameProfile>, Unavailable> {
        let pair = (name.to_owned(), server_hash.to_owned());
        let mut state = self.state.lock().unwrap();
        state.asked.push(pair.clone());
        if self.stuck == Some(name) {
            state.waiting += 1;
            state = self.changed.wait_timeout_while(state, LONG, |s| !s.released).unwrap().0;
            state.waiting -= 1;
        }
        let found = match self.answer {
            Answer::Registered => state.joined.contains(&pair),
            Answer::NotFound => false,
            Answer::Down => return Err(Unavailable("测试：连不上".into())),
            Answer::Anyone => true,
        };
        Ok(found.then(|| account_profile(name)))
    }
}

/// 登录了 `name` 这个角色的客户端。
struct Account {
    name: &'static str,
    accounts: Arc<Accounts>,
}

impl SessionJoiner for Account {
    fn join(&self, server_hash: &str) -> Result<(), Component> {
        self.accounts.state.lock().unwrap().joined.push((self.name.to_owned(), server_hash.to_owned()));
        Ok(())
    }
}

/// 账号服务器上的档案：UUID 不是离线算法算的，带签过名的 `textures`。
fn account_profile(name: &str) -> GameProfile {
    let id = Uuid(Uuid::offline_player(name).0 ^ 0xffff_ffff);
    GameProfile { id, name: name.to_owned(), properties: vec![property("textures", "e30=", Some("c2lnbmF0dXJl"))] }
}

fn property(name: &str, value: &str, signature: Option<&str>) -> Property {
    Property { name: name.into(), value: value.into(), signature: signature.map(Into::into) }
}

// ---------- 两端 ----------

/// 测试用的游戏包，两个方向都有。
struct Note(String);

fn protocols() -> Protocols {
    let add = |b: ProtocolInfoBuilder| {
        b.add_packet("test:note", STRING_UTF8.map(Note, |n: &Note| n.0.clone()), PacketSpec::on(PacketChannel::Chat))
    };
    Protocols::new(Arc::default(), add, add).unwrap()
}

/// 向 `accounts` 验证账号的服务端。
fn server_with(kind: Kind, protocols: &Protocols, accounts: &Arc<Accounts>, options: ServerOptions) -> Server {
    let options = ServerOptions { verifier: Some(accounts.clone()), connection: common::options(kind), ..options };
    Server::new(protocols.clone(), options, ServerData::default())
}

fn server(kind: Kind, protocols: &Protocols, accounts: &Arc<Accounts>) -> Server {
    server_with(kind, protocols, accounts, ServerOptions::default())
}

/// 登录了账号的客户端用的设置。
fn logged_in(name: &'static str, accounts: &Arc<Accounts>) -> ClientOptions {
    ClientOptions { joiner: Some(Arc::new(Account { name, accounts: accounts.clone() })), ..ClientOptions::new(name) }
}

fn last_joined(server: &Server) -> (ConnectionHandle, GameProfile) {
    let joined = |e: &ServerEvent| match e {
        ServerEvent::PlayerJoined { connection, profile, .. } => Some((connection.clone(), profile.clone())),
        _ => None,
    };
    server.events.iter().rev().find_map(joined).expect("还没有玩家进入")
}

/// 服务端清掉了全部连接，而且从来没有玩家进入。
fn assert_nobody_entered(server: &mut Server, what: &str) {
    wait_until("服务端清掉连接", || {
        server.step();
        server.inner.connection_count() == 0
    });
    assert!(server.events.is_empty(), "{what}：{:?}", server.events);
}

/// 游戏阶段两个方向各发一个包，都要到。
fn exchange(server: &mut Server, client: &mut Client, connection: &ConnectionHandle, text: &str) {
    connection.send(Note(format!("去 {text}"))).unwrap();
    client.inner.send(Note(format!("回 {text}"))).unwrap();
    let is = |p: &Received, want: &str| p.get::<Note>().is_some_and(|n| n.0 == want);
    let (to_client, to_server) = (format!("去 {text}"), format!("回 {text}"));
    wait_until("双向的游戏包", || {
        server.step();
        client.step();
        assert_eq!(client.disconnected(), None, "收发时断开了");
        client.events.iter().any(|e| matches!(e, ClientEvent::Packet(p) if is(p, &to_client)))
            && server.events.iter().any(|e| matches!(e, ServerEvent::Packet { packet, .. } if is(packet, &to_server)))
    });
}

// ---------- 手拼字节的一端 ----------

/// 登录阶段的一条消息：`阶段 0 + VarInt(包号+1) + 内容`。登录阶段的包号都小于 127，占一个字节。
fn login_message<T: Send + Sync + 'static>(protocols: &Protocols, packet: &T) -> Message {
    let mut body = protocols.get(ConnectionProtocol::Login, PacketFlow::Serverbound).bind(None).encode(packet).unwrap();
    assert!(body[0] < 127);
    body[0] += 1;
    body.insert(0, 0);
    Message::from(body)
}

/// 解开服务端在登录阶段发来的一条消息。
fn read_login(protocols: &Protocols, message: &[u8]) -> Received {
    assert_eq!(message[0], 0, "不是登录阶段的消息");
    let mut body = message[1..].to_vec();
    body[0] -= 1;
    protocols.get(ConnectionProtocol::Login, PacketFlow::Clientbound).bind(None).decode(&body).unwrap()
}

fn send(raw: &dyn net::Connection, message: Message) {
    raw.try_send(Channel::Reliable(0), message).unwrap();
}

/// 每次先做 `step`，直到 `raw` 收到一条消息。
fn next_message(raw: &dyn net::Connection, mut step: impl FnMut()) -> net::Bytes {
    let mut got = None;
    wait_until("对端的下一条消息", || {
        step();
        got = raw.try_recv().expect("等消息时断开了");
        got.is_some()
    });
    let (channel, message) = got.unwrap();
    assert_eq!(channel, Channel::Reliable(0));
    message.into_bytes()
}

/// 推进服务端，直到它断开 `raw`；返回期间收到的登录包。
fn read_until_closed(server: &mut Server, protocols: &Protocols, raw: &dyn net::Connection) -> Vec<Received> {
    let mut got = Vec::new();
    let mut closed = None;
    wait_until("服务端断开这条连接", || {
        server.step();
        loop {
            match raw.try_recv() {
                Ok(Some((_, message))) => got.push(read_login(protocols, &message.into_bytes())),
                Ok(None) => return false,
                Err(reason) => {
                    closed = Some(reason);
                    return true;
                }
            }
        }
    });
    assert!(matches!(closed, Some(CloseReason::Remote(_))), "不是服务端主动断开的：{closed:?}");
    got
}

fn alice() -> Hello {
    Hello { name: "Alice".into(), id: Uuid::offline_player("Alice") }
}

/// 手拼的客户端发了 `hello`，返回它收到的挑战。
fn challenged(server: &mut Server, protocols: &Protocols, raw: &dyn net::Connection) -> Vec<u8> {
    send(raw, login_message(protocols, &alice()));
    let packet = read_login(protocols, &next_message(raw, || server.step()));
    let hello = packet.get::<ClientboundHello>().expect("服务端应该先发挑战");
    assert!(hello.should_authenticate);
    assert!(!hello.challenge.is_empty());
    hello.challenge.clone()
}

// ---------------------------------------------------------------- 登录时验证账号

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「验证通过」
#[test]
fn verified_login() {
    let protocols = protocols();
    let want = account_profile("Alice");
    assert_ne!(want.id, Uuid::offline_player("Alice"));
    let mut hashes = Vec::new();
    for kind in NETWORK {
        let accounts = Accounts::new(Answer::Registered, None);
        let mut server = server(kind, &protocols, &accounts);
        let mut client = Client::connect(&server, kind, protocols.clone(), logged_in("Alice", &accounts));
        join(&mut server, &mut client);

        let joined = accounts.joined();
        assert_eq!(joined.len(), 1, "{kind:?} 应该只登记一次：{joined:?}");
        assert_eq!(joined[0].0, "Alice");
        assert_eq!(accounts.asked(), joined, "{kind:?} 登记和查询用的不同");
        hashes.push(joined[0].1.clone());

        assert_eq!(client.inner.profile(), Some(&want), "{kind:?} 客户端看到的档案");
        let (connection, profile) = last_joined(&server);
        assert_eq!(profile, want, "{kind:?} 进入事件里的档案");
        assert_eq!(connection.profile(), Some(&want), "{kind:?} 服务端连接上的档案");
    }
    assert_ne!(hashes[0], hashes[1], "两条连接的会话密钥不同，登记用的字符串也该不同");
}

/// 登录了账号的客户端验证不过：两边都问过账号服务器，客户端收到 `reason`，没有玩家进入。
fn verification_fails(answer: Answer, reason: &'static str) {
    let protocols = protocols();
    for kind in NETWORK {
        let accounts = Accounts::new(answer, None);
        let mut server = server(kind, &protocols, &accounts);
        let mut client = Client::connect(&server, kind, protocols.clone(), logged_in("Alice", &accounts));
        assert_eq!(wait_disconnected(&mut server, &mut client), Component::translatable(reason), "{kind:?}");
        assert_eq!(accounts.asked().len(), 1, "{kind:?}");
        assert_eq!(accounts.asked(), accounts.joined(), "{kind:?}");
        assert!(!client.joined(), "{kind:?}");
        assert_nobody_entered(&mut server, &format!("{kind:?}"));
    }
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「没有登记」
#[test]
fn not_registered() {
    verification_fails(Answer::NotFound, "multiplayer.disconnect.unverified_username");
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「账号服务器连不上」
#[test]
fn account_server_down() {
    verification_fails(Answer::Down, "multiplayer.disconnect.authservers_down");
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「客户端没登录」
#[test]
fn client_without_account() {
    let protocols = protocols();
    let want = Component::translatable_with(
        "disconnect.loginFailedInfo",
        [Component::translatable("disconnect.loginFailedInfo.invalidSession")],
    );
    for kind in NETWORK {
        let accounts = Accounts::new(Answer::Anyone, None);
        let mut server = server(kind, &protocols, &accounts);
        let mut client = Client::connect(&server, kind, protocols.clone(), ClientOptions::new("Alice"));
        assert_eq!(wait_disconnected(&mut server, &mut client), want, "{kind:?}");
        assert!(!client.joined(), "{kind:?}");
        assert_nobody_entered(&mut server, &format!("{kind:?}"));
        assert!(accounts.asked().is_empty(),"{kind:?} 客户端没说登记好，不该去查");
    }
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「转发别人的登录」
#[test]
fn relayed_login() {
    let protocols = protocols();
    for kind in NETWORK {
        let accounts = Accounts::new(Answer::Registered, None);
        let mut real = server(kind, &protocols, &accounts);

        // 玩家连的是恶意服务器；恶意服务器自己另外连着正主。
        let evil = listen_net(Limits::default());
        let connection = connect_net(&evil, kind, Limits::default());
        let inner = ClientConnection::new(connection, protocols.clone(), logged_in("Alice", &accounts));
        let mut player = Client { inner, events: Vec::new() };
        let to_player = evil.accept_timeout(LONG).expect("恶意服务器没有接到玩家");
        let to_real = connect_net(real.inner.listener(), kind, Limits::default());

        // 用玩家的名字连正主，把正主的 hello 一个字节不改地转给玩家。
        send(&*to_real, next_message(&*to_player, || player.step()).into());
        let hello = next_message(&*to_real, || real.step());
        assert!(read_login(&protocols, &hello).is::<ClientboundHello>(), "{kind:?} 正主应该发挑战");
        send(&*to_player, hello.into());

        // 玩家登记完才会回 key，再原样转给正主。
        let key = next_message(&*to_player, || {
            player.step();
            assert_eq!(player.disconnected(), None, "{kind:?} 玩家没有登记就断开了");
        });
        assert_eq!(accounts.joined().len(), 1, "{kind:?} 玩家还没登记就回了 key");
        send(&*to_real, key.into());

        let got = read_until_closed(&mut real, &protocols, &*to_real);
        let [only] = &got[..] else { panic!("{kind:?} 应该只收到断开：{got:?}") };
        let reason = &only.get::<Disconnect>().expect("应该是带原因的断开").reason;
        assert_eq!(reason, &Component::translatable("multiplayer.disconnect.unverified_username"), "{kind:?}");
        assert_nobody_entered(&mut real, &format!("{kind:?}"));

        // 名字、服务器 id、挑战都一样，差的只有会话密钥。
        let (joined, asked) = (accounts.joined(), accounts.asked());
        assert_eq!(asked.len(), 1, "{kind:?}");
        assert_eq!(joined[0].0, asked[0].0, "{kind:?}");
        assert_ne!(joined[0].1, asked[0].1, "{kind:?} 两条连接算出了一样的字符串");
    }
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「挑战不对」
#[test]
fn wrong_challenge() {
    let protocols = protocols();
    let key = |challenge: Vec<u8>| login_message(&protocols, &ServerboundKey { challenge });
    let refused = |server: &mut Server, raw: &dyn net::Connection, what: &str| {
        let got = read_until_closed(server, &protocols, raw);
        assert!(!got.iter().any(|p| p.is::<LoginFinished>()), "{what}：登录被接受了");
        assert_nobody_entered(server, what);
    };
    for kind in NETWORK {
        // 对照：账号服务器谁都放行，挑战对就能登录。下面的都只能是服务端自己拦下的。
        let accounts = Accounts::new(Answer::Anyone, None);
        let mut ok = server(kind, &protocols, &accounts);
        let raw = connect_net(ok.inner.listener(), kind, Limits::default());
        let challenge = challenged(&mut ok, &protocols, &*raw);
        send(&*raw, key(challenge));
        let reply = read_login(&protocols, &next_message(&*raw, || ok.step()));
        assert!(reply.is::<LoginFinished>(), "{kind:?} 挑战对却没登录成：{reply:?}");

        // 挑战和服务端发的不同。
        let changes: [(&str, fn(&mut Vec<u8>)); 4] = [
            ("改了一位", |c| c[0] ^= 1),
            ("空的", |c| c.clear()),
            ("少一个字节", |c| c.truncate(c.len() - 1)),
            ("多一个字节", |c| c.push(0)),
        ];
        for (what, change) in changes {
            let what = format!("{kind:?} 挑战{what}");
            let accounts = Accounts::new(Answer::Anyone, None);
            let mut server = server(kind, &protocols, &accounts);
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            let mut challenge = challenged(&mut server, &protocols, &*raw);
            change(&mut challenge);
            send(&*raw, key(challenge));
            refused(&mut server, &*raw, &what);
            assert!(accounts.asked().is_empty(),"{what}：不该去查");
        }

        // 没等到 hello 就发 key：自己的 hello 也没发，或者发了但没等服务端的。
        for hello_first in [false, true] {
            let what = format!("{kind:?} 没等到 hello 就发 key，自己先发了 hello：{hello_first}");
            let accounts = Accounts::new(Answer::Anyone, None);
            let mut server = server(kind, &protocols, &accounts);
            let raw = connect_net(server.inner.listener(), kind, Limits::default());
            if hello_first {
                send(&*raw, login_message(&protocols, &alice()));
            }
            send(&*raw, key(vec![0; 4]));
            refused(&mut server, &*raw, &what);
            assert!(accounts.asked().is_empty(),"{what}：不该去查");
        }

        // 验证的时候又发一次 key，内容和第一次一样。
        let what = format!("{kind:?} 验证时又发 key");
        let accounts = Accounts::new(Answer::Anyone, Some("Alice"));
        let _release = ReleaseOnDrop(accounts.clone());
        let mut server = server(kind, &protocols, &accounts);
        let raw = connect_net(server.inner.listener(), kind, Limits::default());
        let challenge = challenged(&mut server, &protocols, &*raw);
        send(&*raw, key(challenge.clone()));
        wait_until("服务端开始查询", || {
            server.step();
            !accounts.asked().is_empty()
        });
        send(&*raw, key(challenge));
        refused(&mut server, &*raw, &what);
        // 查询这时才有结果，而且是放行：人已经断了，不能再进来。
        accounts.release_and_wait();
        assert_nobody_entered(&mut server, &what);
        assert_eq!(accounts.asked().len(), 1, "{what}：只该查一次");
    }
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「查询卡住」
#[test]
fn stuck_query() {
    let protocols = protocols();
    let login = Duration::from_secs(1);
    for kind in NETWORK {
        let accounts = Accounts::new(Answer::Registered, Some("Alice"));
        let _release = ReleaseOnDrop(accounts.clone());
        let timeouts = Timeouts { login, ..Default::default() };
        let options = ServerOptions { timeouts, ..Default::default() };
        let mut server = server_with(kind, &protocols, &accounts, options);
        let mut steve = Client::connect(&server, kind, protocols.clone(), logged_in("Steve", &accounts));
        join(&mut server, &mut steve);
        let (to_steve, _) = last_joined(&server);

        let start = Instant::now();
        let mut alice = Client::connect(&server, kind, protocols.clone(), logged_in("Alice", &accounts));
        wait_until("服务端开始查 Alice", || {
            server.step();
            alice.step();
            assert_eq!(alice.disconnected(), None, "{kind:?} 还没查就断开了");
            accounts.asked().iter().any(|(name, _)| name == "Alice")
        });

        // 卡着的时候 Steve 一直在收发。
        let mut rounds = 0;
        while alice.disconnected().is_none() {
            assert!(start.elapsed() < LONG, "{kind:?} 过了时限也没有断开");
            exchange(&mut server, &mut steve, &to_steve, &rounds.to_string());
            alice.step();
            rounds += 1;
        }
        assert_eq!(alice.disconnected(), Some(&Component::translatable("multiplayer.disconnect.slow_login")), "{kind:?}");
        assert!(start.elapsed() >= login, "{kind:?} 没到时限就断开了：{:?}", start.elapsed());
        assert!(rounds >= 5, "{kind:?} 等的时候别的玩家只收发了 {rounds} 轮");

        // 迟到的结果（登记过，会放行）不能让她再进来，Steve 不受影响。
        accounts.release_and_wait();
        exchange(&mut server, &mut steve, &to_steve, "之后");
        assert_eq!(server.joined(), 1, "{kind:?}");
        assert!(server.left().is_empty(),"{kind:?}");
        assert_eq!(server.inner.connection_count(), 1, "{kind:?}");
    }
}

/// 能力 net-protocol / 需求「登录时验证账号」 / 场景「内存通道不验证」
#[test]
fn memory_is_not_verified() {
    let protocols = protocols();
    for kind in [Kind::Memory, Kind::MemoryEncoded] {
        // 单人玩家的档案由调用方给，或者没给、按离线算；客户端登录了账号也不去登记。
        for single in [Some(account_profile("Alice")), None] {
            let what = format!("{kind:?}，单人档案 {single:?}");
            let accounts = Accounts::new(Answer::Down, None);
            let want = single.clone().unwrap_or_else(|| GameProfile::offline("Alice"));
            let options = ServerOptions { singleplayer_profile: single, ..Default::default() };
            let mut server = server_with(kind, &protocols, &accounts, options);
            let mut client = Client::connect(&server, kind, protocols.clone(), logged_in("Alice", &accounts));
            join(&mut server, &mut client);
            assert_eq!(client.inner.profile(), Some(&want), "{what}");
            assert_eq!(last_joined(&server).1, want, "{what}");
            assert!(accounts.joined().is_empty(),"{what}：去登记了");
            assert!(accounts.asked().is_empty(),"{what}：去查询了");
        }
    }
}

// ---------------------------------------------------------------- 档案的属性

/// 带档案的两种包。
#[derive(Clone, Copy, Debug)]
enum Carrier {
    LoginFinished,
    PlayerInfoUpdate,
}

const CARRIERS: [Carrier; 2] = [Carrier::LoginFinished, Carrier::PlayerInfoUpdate];

fn add_player(profile: &GameProfile) -> ClientboundPlayerInfoUpdate {
    let entry = PlayerInfoEntry { profile: Some(profile.clone()), ..PlayerInfoEntry::new(profile.id) };
    ClientboundPlayerInfoUpdate { actions: PlayerInfoActions::of(&[PlayerInfoAction::AddPlayer]), entries: vec![entry] }
}

impl Carrier {
    fn table(self, protocols: &Protocols) -> Arc<ProtocolInfo> {
        let protocol = match self {
            Carrier::LoginFinished => ConnectionProtocol::Login,
            Carrier::PlayerInfoUpdate => ConnectionProtocol::Play,
        };
        protocols.get(protocol, PacketFlow::Clientbound).bind(None)
    }

    fn encode(self, protocols: &Protocols, profile: &GameProfile) -> Result<Vec<u8>, CodecError> {
        let table = self.table(protocols);
        match self {
            Carrier::LoginFinished => table.encode(&LoginFinished { profile: profile.clone() }),
            Carrier::PlayerInfoUpdate => table.encode(&add_player(profile)),
        }
    }

    /// 解码，并确认整个包就是装着 `want` 的那个。
    fn assert_decodes_to(self, protocols: &Protocols, bytes: &[u8], want: &GameProfile, what: &str) {
        let got = self.table(protocols).decode(bytes).unwrap_or_else(|e| panic!("{self:?} {what} 解不开：{e}"));
        match self {
            Carrier::LoginFinished => {
                assert!(got.get::<LoginFinished>() == Some(&LoginFinished { profile: want.clone() }), "{self:?} {what} 和原来的不同");
            }
            Carrier::PlayerInfoUpdate => {
                assert!(got.get::<ClientboundPlayerInfoUpdate>() == Some(&add_player(want)), "{self:?} {what} 和原来的不同");
            }
        }
    }

    /// 手写同样的字节，不查上限。
    fn by_hand(self, protocols: &Protocols, profile: &GameProfile) -> Vec<u8> {
        let (id, head): (_, &[u8]) = match self {
            Carrier::LoginFinished => ("minecraft:login_finished", &[]),
            // 动作的位集（只有 ADD_PLAYER）、一项
            Carrier::PlayerInfoUpdate => ("minecraft:player_info_update", &[1, 1]),
        };
        let index = self.table(protocols).list_packets().find(|p| p.1.id == id).expect("包表里没有这种包").0;
        let mut out = FriendlyByteBuf::new();
        out.write_var_int(index as i32);
        out.write_bytes(head);
        out.write_uuid(profile.id);
        out.write_byte_array(profile.name.as_bytes()).unwrap();
        out.write_count(profile.properties.len()).unwrap();
        for p in &profile.properties {
            out.write_byte_array(p.name.as_bytes()).unwrap();
            out.write_byte_array(p.value.as_bytes()).unwrap();
            out.write_bool(p.signature.is_some());
            if let Some(s) = &p.signature {
                out.write_byte_array(s.as_bytes()).unwrap();
            }
        }
        out.into_vec()
    }
}

fn profile_with(properties: Vec<Property>) -> GameProfile {
    GameProfile { properties, ..account_profile("Alice") }
}

/// 能力 net-protocol / 需求「档案的属性」 / 场景「往返」
#[test]
fn properties_round_trip() {
    let protocols = Protocols::game(Arc::default()).unwrap();
    let profile = profile_with(vec![property("textures", "e30=", Some("c2ln")), property("说明", "没有签名", None)]);
    for carrier in CARRIERS {
        let bytes = carrier.encode(&protocols, &profile).unwrap();
        carrier.assert_decodes_to(&protocols, &bytes, &profile, "往返");
    }
}

/// 能力 net-protocol / 需求「档案的属性」 / 场景「超过上限」
#[test]
fn properties_over_the_limit() {
    let protocols = Protocols::game(Arc::default()).unwrap();
    let count = |n| profile_with(vec![property("a", "b", None); n]);
    let one = |name: usize, value: usize, signature: usize| {
        profile_with(vec![property(&"n".repeat(name), &"v".repeat(value), Some(&"s".repeat(signature)))])
    };
    for carrier in CARRIERS {
        // 正好到上限的可以，手写的字节也解得开：下面解码报错只会是因为超了。
        for (what, profile) in [("16 条", count(16)), ("各项都到上限", one(64, 32767, 1024))] {
            let bytes = carrier.encode(&protocols, &profile).unwrap_or_else(|e| panic!("{carrier:?} {what}：{e}"));
            carrier.assert_decodes_to(&protocols, &bytes, &profile, what);
            carrier.assert_decodes_to(&protocols, &carrier.by_hand(&protocols, &profile), &profile, what);
        }
        // 前两个是场景写明的，后两个是需求里的另外两条上限。
        let over = [
            ("17 条", count(17)),
            ("值 32768 个字符", one(1, 32768, 1)),
            ("名字 65 个字符", one(65, 1, 1)),
            ("签名 1025 个字符", one(1, 1, 1025)),
        ];
        for (what, profile) in over {
            assert!(carrier.encode(&protocols, &profile).is_err(), "{carrier:?} {what}：编码没有报错");
            let bytes = carrier.by_hand(&protocols, &profile);
            assert!(carrier.table(&protocols).decode(&bytes).is_err(), "{carrier:?} {what}：解码没有报错");
        }
    }
}
