//! 状态查询：不登录就问服务器的说明、人数、版本。照 `protocol/status`、`protocol/ping`，
//! 只是没有单独的阶段，放在登录阶段开头（openspec 变更 dedicated-server，design.md D7）。

use std::fmt;
use std::time::{Duration, Instant};

use net::Bytes;

use crate::buf::CodecError;
use crate::codec::byte_buf_codecs::*;
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::connection::{Connection, ConnectionOptions};
use crate::game::types::bytes;
use crate::info::{ConnectionProtocol, PacketFlow, Received};
use crate::packets::Protocols;
use crate::uuid::GameProfile;
use crate::{GAME_VERSION, PROTOCOL_MAJOR, PROTOCOL_MINOR};

/// 样本最多几个玩家，照 `MinecraftServer.MAX_STATUS_PLAYER_SAMPLE`。
pub const MAX_PLAYER_SAMPLE: usize = 12;

/// 问状态。一条连接只答一次。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusRequest;

/// 量往返时间；服务端原样送回，然后断开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PingRequest(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PongResponse(pub i64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusResponse(pub ServerStatus);

/// 图标最多多少字节。
pub const MAX_FAVICON: usize = 1 << 20;

/// 照 `ServerStatus`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerStatus {
    pub description: Component,
    pub players: Option<StatusPlayers>,
    pub version: StatusVersion,
    /// 服务器的图标，PNG。
    pub favicon: Option<Bytes>,
    pub enforces_secure_chat: bool,
}

/// 照 `ServerStatus.Players`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusPlayers {
    pub max: i32,
    pub online: i32,
    /// 最多 [`MAX_PLAYER_SAMPLE`] 个。
    pub sample: Vec<GameProfile>,
}

/// 照 `ServerStatus.Version`，协议的版本分大小两个号。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusVersion {
    pub name: String,
    pub major: i32,
    pub minor: i32,
}

impl StatusVersion {
    /// 这个程序自己的版本。
    pub fn current() -> StatusVersion {
        StatusVersion { name: GAME_VERSION.into(), major: PROTOCOL_MAJOR, minor: PROTOCOL_MINOR }
    }

    /// 连不连得上：大小版本都要和自己的一样。
    pub fn compatible(&self) -> bool {
        (self.major, self.minor) == (PROTOCOL_MAJOR, PROTOCOL_MINOR)
    }
}

/// 和 [`crate::HANDSHAKE_VERSION`] 同一种写法。
impl fmt::Display for StatusVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}.{}", self.name, self.major, self.minor)
    }
}

pub(crate) fn status_response() -> impl StreamCodec<Value = StatusResponse> {
    let players = || {
        of(
            |o, p: &StatusPlayers| {
                o.write_var_int(p.max);
                o.write_var_int(p.online);
                list_max(NAME_AND_ID, MAX_PLAYER_SAMPLE).encode(o, &p.sample)
            },
            |i| {
                Ok(StatusPlayers {
                    max: i.read_var_int()?,
                    online: i.read_var_int()?,
                    sample: list_max(NAME_AND_ID, MAX_PLAYER_SAMPLE).decode(i)?,
                })
            },
        )
    };
    of(
        move |o, StatusResponse(s): &StatusResponse| {
            COMPONENT.encode(o, &s.description)?;
            optional(players()).encode(o, &s.players)?;
            o.write_utf(&s.version.name)?;
            o.write_var_int(s.version.major);
            o.write_var_int(s.version.minor);
            optional(bytes(MAX_FAVICON)).encode(o, &s.favicon)?;
            o.write_bool(s.enforces_secure_chat);
            Ok::<_, CodecError>(())
        },
        move |i| {
            Ok(StatusResponse(ServerStatus {
                description: COMPONENT.decode(i)?,
                players: optional(players()).decode(i)?,
                version: StatusVersion { name: i.read_utf()?, major: i.read_var_int()?, minor: i.read_var_int()? },
                favicon: optional(bytes(MAX_FAVICON)).decode(i)?,
                enforces_secure_chat: i.read_bool()?,
            }))
        },
    )
}

/// 没查到状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusError {
    /// 对方断开了，带原因。
    Closed(Component),
    TimedOut,
    /// 回了别的东西。
    Unexpected,
}

impl fmt::Display for StatusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StatusError::Closed(c) => write!(f, "连接断开：{c}"),
            StatusError::TimedOut => f.write_str("没有等到回答"),
            StatusError::Unexpected => f.write_str("回答不是状态"),
        }
    }
}

impl std::error::Error for StatusError {}

/// 问一次状态，返回状态和往返时间，然后断开。会一直等到有结果或过了 `timeout`，不要在游戏线程上调。
pub fn query(
    connection: Box<dyn net::Connection>,
    protocols: &Protocols,
    timeout: Duration,
) -> Result<(ServerStatus, Duration), StatusError> {
    let deadline = Instant::now() + timeout;
    let mut connection = Connection::new(connection, ConnectionOptions::default());
    let login = |flow| protocols.get(ConnectionProtocol::Login, flow).bind(None);
    connection.setup_inbound_protocol(login(PacketFlow::Clientbound));
    connection.handle().setup_outbound_protocol(login(PacketFlow::Serverbound));

    let closed = |e: crate::connection::SendError| StatusError::Closed(e.into());
    connection.handle().send(StatusRequest).map_err(closed)?;
    let status = match wait(&mut connection, deadline)?.get::<StatusResponse>() {
        Some(StatusResponse(s)) => s.clone(),
        None => return Err(StatusError::Unexpected),
    };
    let sent = Instant::now();
    connection.handle().send(PingRequest(1)).map_err(closed)?;
    match wait(&mut connection, deadline)?.get::<PongResponse>() {
        Some(PongResponse(1)) => Ok((status, sent.elapsed())),
        _ => Err(StatusError::Unexpected),
    }
}

fn wait(connection: &mut Connection, deadline: Instant) -> Result<Received, StatusError> {
    loop {
        if let Some(r) = connection.receive() {
            return Ok(r);
        }
        if let Some(reason) = connection.closed() {
            return Err(StatusError::Closed(reason.clone()));
        }
        if Instant::now() >= deadline {
            return Err(StatusError::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
