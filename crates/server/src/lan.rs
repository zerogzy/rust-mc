//! 单人世界对局域网开放：开了端口的第二个监听（openspec 变更 open-to-lan D1、D2）。
//! 照 26.3 `IntegratedServer.{publishServer,unpublishServer}`。

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use ::game::lan::LanHost;
use net::{Identity, Net, NetConfig, QuicBind, ServerConfig};
use protocol::status::{StatusPlayers, StatusVersion};
use protocol::*;

use crate::lan_ping::{Announcer, GROUP, Ping};
use crate::payloads::{self, Inbound, Inlet};

/// 连房主在内最多几个人（`IntegratedServer.getMaxPlayers`）。
pub const MAX_PLAYERS: usize = 8;
/// 关闭时最多等多久让断开的原因送到。
const STOP_LINGER: Duration = Duration::from_millis(500);

pub struct LanOptions {
    pub owner: GameProfile,
    /// 世界的名字；列表里显示「房主 - 世界」。
    pub world: String,
    /// 房主登录了账号时，来客也要在同一个账号服务器登录过。
    pub verifier: Option<Arc<dyn SessionVerifier>>,
    pub timeouts: Timeouts,
    /// 在哪个地址听。
    pub ip: IpAddr,
    /// 往哪广播。
    pub announce: SocketAddr,
    /// 房主装的模组：来客要有一样的消息才进得来。
    pub mods: Arc<sim::hooks::Hooks>,
}

impl LanOptions {
    pub fn new(owner: GameProfile, world: String) -> LanOptions {
        LanOptions { owner, world, mods: sim::hooks::Hooks::shared_empty(),verifier: None, timeouts: Timeouts::default(), ip: Ipv4Addr::UNSPECIFIED.into(), announce: GROUP.into() }
    }
}

struct Open {
    // 先丢 listener 再丢 net，次序就是写的次序
    listener: ServerConnectionListener,
    _announcer: Option<Announcer>,
    _net: Net,
}

struct State {
    options: LanOptions,
    /// 开放着的端口。
    port: Option<u16>,
    /// 正在 [`Lan::poll`] 里用着时是空的，看开没开放要看 `port`。
    open: Option<Open>,
    /// 关闭时离开的来客，等下一次 [`Lan::poll`] 交出去。
    left: Vec<ServerEvent>,
}

/// 开放和关闭的句柄。一份给 `Game`（命令、世界选项页），一份在 [`crate::Server`] 里收连接。
#[derive(Clone)]
pub struct Lan(Arc<Mutex<State>>);

impl Lan {
    pub fn new(options: LanOptions) -> Lan {
        Lan(Arc::new(Mutex::new(State { options, port: None, open: None, left: Vec::new() })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// 世界的名字，局域网列表里看得到；开世界之前还不知道的，开好了再填。
    pub(crate) fn set_world(&self, name: &str) {
        self.state().options.world = name.into();
    }

    /// 接新连接、收包，事件和模组消息接在 `inlet` 后面。
    pub(crate) fn poll(&self, inlet: &mut Inlet, kind: &world::dimension::DimensionType) {
        // 处理器里可能执行 `unpublish`，所以不拿着锁调它们
        let (open, mut hooks) = {
            let mut s = self.state();
            inlet.0.extend(s.left.drain(..).map(Inbound::Event));
            let Some(open) = s.open.take() else { return };
            let online = open.listener.players().map(|c| c.profile().expect("在游戏里的都登录过").clone()).collect();
            (open, Hooks { owner: s.options.owner.clone(), motd: s.options.motd(), online, kind })
        };
        let mut open = open;
        open.listener.tick(&mut hooks);
        open.listener.process(inlet, |inlet, e| inlet.0.push(Inbound::Event(e)));
        let mut s = self.state();
        if s.port.is_some() && s.open.is_none() {
            s.open = Some(open);
        } else {
            drop(s);
            inlet.0.extend(close(open).into_iter().map(Inbound::Event));
        }
    }
}

/// 带原因断开所有来客，放掉端口。返回他们离开的事件。
fn close(mut open: Open) -> Vec<ServerEvent> {
    open.listener.stop(Component::translatable("multiplayer.disconnect.server_shutdown"));
    let mut left = Vec::new();
    open.listener.process(&mut (), |_, e| left.push(e));
    let end = Instant::now() + STOP_LINGER;
    while open.listener.listener().connection_count() > 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    left
}

impl LanOptions {
    fn motd(&self) -> String {
        format!("{} - {}", self.owner.name, self.world)
    }

    fn open(&self, port: u16) -> Result<(Open, u16), String> {
        let mut config = ServerConfig::new(HANDSHAKE_VERSION);
        // 每次开放现生成，不存盘
        let identity = Identity::self_signed(&["localhost"]).map_err(|e| e.to_string())?;
        config.quic = Some(QuicBind { addr: SocketAddr::new(self.ip, port), identity });
        config.limits.idle_timeout = config.limits.idle_timeout.min(self.timeouts.read);
        let net = Net::new(NetConfig::default()).map_err(|e| e.to_string())?;
        let listener = net.listen(config).map_err(|e| e.to_string())?;
        let port = listener.quic_addr().ok_or("没有监听上")?.port();
        let options = ServerOptions {
            // 房主不从这里进来
            max_players: MAX_PLAYERS - 1,
            verifier: self.verifier.clone(),
            timeouts: self.timeouts,
            ..Default::default()
        };
        let protocols = Protocols::game(payloads::registry(&self.mods)?).map_err(|e| e.to_string())?;
        let ping = Ping { motd: self.motd(), port, version: GAME_VERSION.into() };
        // 广播不了照样能手动填地址连
        let announcer = Announcer::start(&ping, self.announce).inspect_err(|e| eprintln!("局域网广播发不出去：{e}")).ok();
        Ok((Open { listener: ServerConnectionListener::new(listener, protocols, options), _announcer: announcer, _net: net }, port))
    }
}

impl LanHost for Lan {
    fn port(&self) -> Option<u16> {
        self.state().port
    }

    fn publish(&mut self, port: u16) -> Result<u16, String> {
        let mut s = self.state();
        if s.port.is_some() {
            return Err("已经开放着".into());
        }
        let (open, port) = s.options.open(port)?;
        (s.open, s.port) = (Some(open), Some(port));
        Ok(port)
    }

    fn unpublish(&mut self) -> bool {
        let (was, open) = {
            let mut s = self.state();
            (s.port.take().is_some(), s.open.take())
        };
        if let Some(open) = open {
            let mut left = close(open);
            self.state().left.append(&mut left);
        }
        was
    }
}

struct Hooks<'a> {
    kind: &'a world::dimension::DimensionType,
    owner: GameProfile,
    motd: String,
    online: Vec<GameProfile>,
}

impl ServerHooks for Hooks<'_> {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        Arc::new(ServerData { brand: "rust-mc".into(), registries: crate::sync::level_registries(self.kind), ..Default::default() })
    }

    /// 离线模式谁都能报房主的名字，进来了就会被当成房主。
    fn can_player_login(&mut self, _: Option<IpAddr>, profile: &GameProfile) -> Option<Component> {
        let owner = profile.id == self.owner.id || profile.name.eq_ignore_ascii_case(&self.owner.name);
        owner.then(|| Component::translatable("multiplayer.disconnect.name_taken"))
    }

    fn status(&mut self) -> Option<ServerStatus> {
        let mut sample = vec![self.owner.clone()];
        sample.append(&mut self.online);
        Some(ServerStatus {
            description: Component::literal(self.motd.clone()),
            players: Some(StatusPlayers { max: MAX_PLAYERS as i32, online: sample.len() as i32, sample }),
            version: StatusVersion::current(),
            favicon: None,
            enforces_secure_chat: false,
        })
    }
}
