//! 连一个服务器：地址、依次尝试、证书、登录，照 `ConnectScreen`（design.md D3、D4、D5）。

use std::sync::Arc;

use net::{Address, ClientConfig, ConnectError, Net, Pending, Scheme, ServerAuth, Target};
use protocol::{
    ClientConnection, ClientEvent, ClientHooks, ClientOptions, Component, ConnectionHandle, ConnectionProtocol, Protocols, RegistryAccess, ResourcePackAction,
    ResourcePackPush, ResourcePackResponse, Uuid,
};

use crate::replica::Replica;

/// 没写端口时用的，和专用服务器的默认值一样。
pub const DEFAULT_QUIC_PORT: u16 = 25565;
pub const DEFAULT_WS_PORT: u16 = 25566;

/// 玩家写的地址要依次试哪几个。写了协议的只有一个。
pub fn addresses(text: &str) -> Result<Vec<Address>, net::AddressError> {
    let text = text.trim();
    if text.contains("://") {
        // `quic://主机` 没写端口也用默认的
        let text = if text.starts_with("quic://") { text.trim_end_matches('/') } else { text };
        return text.parse().or_else(|e| format!("{text}:{DEFAULT_QUIC_PORT}").parse().map_err(|_| e)).map(|a| vec![a]);
    }
    // 借 `ws://` 的解析：它认主机、IPv6、端口，没写端口给 80，所以另外看写没写
    let ws: Address = format!("ws://{text}").parse()?;
    let host = text.split('/').next().unwrap_or_default();
    let has_port = host.rsplit_once(':').is_some_and(|(h, _)| !h.contains(':') || h.ends_with(']'));
    let (quic_port, ws_port) = if has_port { (ws.port, ws.port) } else { (DEFAULT_QUIC_PORT, DEFAULT_WS_PORT) };
    let quic = Address { scheme: Scheme::Quic, port: quic_port, path: String::new(), ..ws.clone() };
    Ok(vec![quic, Address { port: ws_port, ..ws }])
}

/// 连接页上显示的那一步。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Connecting,
    LoggingIn,
    Configuring,
}

impl Step {
    pub fn key(self) -> &'static str {
        match self {
            Step::Connecting => "connect.connecting",
            Step::LoggingIn => "connect.authorizing",
            Step::Configuring => "connect.joining",
        }
    }
}

/// 没连上或者断开了，断开页照它显示。
#[derive(Clone, Debug)]
pub struct Failure {
    pub title: &'static str,
    pub reason: Component,
    /// 证书换过了：这个 `主机:端口` 记着旧的指纹。
    pub changed_certificate: Option<String>,
}

impl Failure {
    pub fn connect(reason: Component) -> Failure {
        Failure { title: "connect.failed", reason, changed_certificate: None }
    }

    /// 转过来没连上的，标题另有一句；连上以后断开的不变。
    fn transferred(self) -> Failure {
        let title = if self.title == "connect.failed" { "connect.failed.transfer" } else { self.title };
        Failure { title, ..self }
    }

    /// 连上以后断开的。
    pub fn lost(reason: Component) -> Failure {
        Failure { title: "disconnect.lost", reason, changed_certificate: None }
    }
}

impl From<ConnectError> for Failure {
    fn from(e: ConnectError) -> Failure {
        let changed = match &e {
            ConnectError::PinMismatch { host, .. } => Some(host.clone()),
            _ => None,
        };
        let reason = match e {
            // 服务器说的话原样给玩家看
            ConnectError::Rejected { reason, .. } | ConnectError::CheckFailed(reason) => reason,
            e => e.to_string(),
        };
        Failure { changed_certificate: changed, ..Failure::connect(Component::literal(reason)) }
    }
}

/// 进了游戏阶段的连接，交给游戏。
pub struct RemoteSession {
    pub connection: ClientConnection,
    pub registries: Arc<RegistryAccess>,
    /// 开世界之前收到的都在这里。
    pub replica: Replica,
}

pub enum Progress {
    Going(Step),
    Joined(Box<RemoteSession>),
    Failed(Failure),
}

enum State {
    Dialing(Pending, Protocols, Box<ClientOptions>),
    /// 登录或者配置。
    LoggingIn(Box<ClientConnection>, Step),
    /// 结果已经交出去了。
    Done,
}

/// 服务器要装的资源包，还没处理的。
#[derive(Default)]
struct Pushed(Vec<ResourcePackPush>);

impl ClientHooks for Pushed {
    fn resource_pack(&mut self, _: &ConnectionHandle, push: &ResourcePackPush) {
        self.0.push(push.clone());
    }
}

/// 正在连的一个服务器；第二项是不是别的服务器转过来的。丢掉就取消。
pub struct Connector(State, bool, Pushed);

impl Connector {
    pub fn start(net: &Net, auth: ServerAuth, address: &str, protocols: Protocols, options: ClientOptions) -> Result<Connector, Failure> {
        Self::open(net, auth, address, protocols, options, false)
    }

    /// 别的服务器用 `transfer` 转过来的：握手时说明，没连上的标题也不同（`ConnectScreen` 的 `transferState`）。
    pub fn transfer(net: &Net, auth: ServerAuth, address: &str, protocols: Protocols, options: ClientOptions) -> Result<Connector, Failure> {
        Self::open(net, auth, address, protocols, options, true).map_err(Failure::transferred)
    }

    fn open(net: &Net, auth: ServerAuth, address: &str, protocols: Protocols, options: ClientOptions, transferred: bool) -> Result<Connector, Failure> {
        let targets = addresses(address).map_err(|e| Failure::connect(Component::literal(e.to_string())))?;
        let targets = targets.into_iter().map(|address| Target { address, auth: auth.clone() }).collect();
        let mut config = ClientConfig::new(protocol::HANDSHAKE_VERSION);
        if transferred {
            config.payload = net::Bytes::from_static(protocol::TRANSFER_INTENT);
        }
        Ok(Connector(State::Dialing(net.connect(targets, config), protocols, Box::new(options)), transferred, Pushed::default()))
    }

    /// 每帧调一次，不等网络。`Joined`、`Failed` 只给一次。
    pub fn poll(&mut self) -> Progress {
        match self.advance() {
            Progress::Failed(f) if self.1 => Progress::Failed(f.transferred()),
            p => p,
        }
    }

    fn advance(&mut self) -> Progress {
        if let State::Dialing(pending, ..) = &mut self.0 {
            let Some(result) = pending.try_take() else { return Progress::Going(Step::Connecting) };
            let State::Dialing(_, protocols, options) = std::mem::replace(&mut self.0, State::Done) else { unreachable!() };
            match result {
                Ok(c) => self.0 = State::LoggingIn(Box::new(ClientConnection::new(c, protocols, *options)), Step::LoggingIn),
                Err(e) => return Progress::Failed(e.into()),
            }
        }
        let State::LoggingIn(c, step) = &mut self.0 else { return Progress::Going(Step::Connecting) };
        c.tick(&mut self.2);
        let (mut joined, mut lost) = (None, None);
        // 停在 `Joined`：后面的包留给游戏自己取
        c.process_until(&mut (), |_, e| {
            match e {
                ClientEvent::Joined { registries, .. } => joined = Some(registries),
                ClientEvent::Disconnected { reason, .. } => lost = Some(reason),
                _ => {}
            }
            joined.is_some()
        });
        if let Some(registries) = joined {
            let State::LoggingIn(mut connection, _) = std::mem::replace(&mut self.0, State::Done) else { unreachable!() };
            // 编号对不上的话，后面的方块和物品全是错的
            if let Err(reason) = protocol::content::check(&registries) {
                connection.disconnect(reason.clone());
                return Progress::Failed(Failure::lost(reason));
            }
            let mut replica = Replica::default();
            replica.joined(&registries);
            return Progress::Joined(Box::new(RemoteSession { connection: *connection, registries, replica }));
        }
        if c.protocol() == Some(ConnectionProtocol::Configuration) {
            *step = Step::Configuring;
        }
        let step = *step;
        if let Some(reason) = lost {
            self.0 = State::Done;
            // 登录完再断开的，原版的标题就是「连接已丢失」了
            return Progress::Failed(if step == Step::Configuring { Failure::lost(reason) } else { Failure::connect(reason) });
        }
        Progress::Going(step)
    }

    /// 服务器要装的下一个资源包；要用 [`Self::answer`] 回。
    pub fn take_pack(&mut self) -> Option<ResourcePackPush> {
        (!self.2.0.is_empty()).then(|| self.2.0.remove(0))
    }

    pub fn answer(&self, id: Uuid, action: ResourcePackAction) {
        if let State::LoggingIn(c, _) = &self.0 {
            // 发不出去的是已经断开了，`poll` 会说
            let _ = c.send(ResourcePackResponse { id, action });
        }
    }

    /// 告诉服务器不连了。
    pub fn cancel(self) {
        self.refuse(Component::translatable("connect.aborted"));
    }

    /// 同 [`Self::cancel`]，说明原因。
    pub fn refuse(mut self, reason: Component) {
        if let State::LoggingIn(c, _) = &mut self.0 {
            c.disconnect(reason);
        }
    }
}
