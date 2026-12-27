use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use bytes::Bytes;

use crate::addr::Address;
use crate::cert::Fingerprint;
use crate::message::{Channel, Message};

/// 一条建立好的连接。三种实现都是它；`Sync`，可以放进 `Arc` 给几个线程用。丢掉等于 `close("")`。
pub trait Connection: Send + Sync {
    /// 排进发送队列。可靠通道队列满了返回 `Full`，消息在里面还回来；不可靠通道满了丢最旧的，不返回 `Full`。
    ///
    /// `Message::Packet` 编码后才知道多长：超过上限时，可靠通道上连接以 `Protocol` 关闭，不可靠通道上这条丢掉、计数。
    fn try_send(&self, channel: Channel, message: Message) -> Result<(), SendError>;
    /// 取一条收到的消息，各通道轮流。连接关了以后先把剩下的给完，再返回关闭原因。
    fn try_recv(&self) -> Result<Option<(Channel, Message)>, CloseReason>;
    /// 只取一条通道的。通道号超出范围时返回 `Ok(None)`。
    fn try_recv_on(&self, channel: Channel) -> Result<Option<Message>, CloseReason>;
    /// 和 `try_recv` 一样，但最多等 `timeout`。会卡住当前线程，不要在游戏线程上用。
    fn recv_timeout(&self, timeout: Duration) -> Result<Option<(Channel, Message)>, CloseReason>;
    fn stats(&self) -> Stats;
    fn info(&self) -> &ConnInfo;
    /// 开始关：之后不能再发，已经排队的可靠消息送完（最多 3 秒）再带着原因关。原因最多 512 字节，长了截断。
    fn close(&self, reason: &str);
    /// 关闭原因；还开着（或者正在送剩下的消息）时是 `None`。收到的消息可能还没读完。
    fn closed(&self) -> Option<CloseReason>;
}

#[derive(Debug)]
pub enum SendError {
    /// 队列满了，消息还给你，过一会儿再发。
    Full(Message),
    /// 超过上限（自己的 `Limits::max_message` 和对端的取小；不可靠通道是 `MAX_UNRELIABLE`）。
    TooLarge { max: usize },
    /// 通道号超出范围。
    BadChannel,
    /// 连接关了，或者正在关。
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// 这边调了 `close`（或丢掉了连接）。
    Local(String),
    /// 对端调了 `close`，带着它给的原因。
    Remote(String),
    /// 太久没收到对端的任何东西。
    TimedOut,
    /// 底下的连接断了。
    Lost(String),
    /// 收到或要发的数据不合规矩。
    Protocol(String),
    /// `Net` 被丢掉了。
    Shutdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransportKind {
    Memory,
    Quic,
    WebSocket,
}

/// 连接的来历和对端在握手时说的话。
#[derive(Clone, Debug)]
pub struct ConnInfo {
    pub transport: TransportKind,
    /// 套接字直接连着的地址；过代理时是代理的。内存通道没有。
    pub remote: Option<SocketAddr>,
    /// 客户端真正的 IP：配置了可信代理时从请求头里取，否则和 `remote` 一样。
    pub ip: Option<IpAddr>,
    /// 对端的游戏版本。
    pub game_version: String,
    /// 对端在握手时带的数据：服务端看到的是客户端的 `ClientConfig::payload`，客户端看到的是服务端检查函数返回的。
    pub payload: Bytes,
    /// 只有这条连接的两端知道的密钥，两端相同；中间有人各和两端建一条连接来转发时，两端的不同。
    /// 内存通道没有；服务端的握手检查里还没有（那时还没算出来）。
    pub session: Option<[u8; 32]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// 线路的往返时间，不含排队和等重传：最近 10 秒里最小的。内存通道没有；WebSocket 要等第一次 ping 回来。
    pub rtt: Option<Duration>,
    /// 这边发出去的包丢了多少（0～1）。只有 QUIC 有。
    pub loss: Option<f32>,
    /// 传输层实际发出、收到的字节数（QUIC 是 UDP 负载，WebSocket 是帧的内容）。内存通道是 0。
    pub bytes_sent: u64,
    pub bytes_received: u64,
    /// 发出、收到的 UDP 报文个数。只有 QUIC 有，别的是 0。
    pub datagrams_sent: u64,
    pub datagrams_received: u64,
    /// 交给线路发走的消息数、收进接收队列的消息数。
    pub messages_sent: u64,
    pub messages_received: u64,
    /// 还在发送队列里的字节数（内存通道是对端还没读的）。
    pub queued_bytes: usize,
    /// 因为发不出去或来不及收而丢掉的不可靠消息数（不含网络上丢的）。
    pub unreliable_dropped: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectCode {
    /// 传输版本不同。
    Protocol,
    /// 游戏版本不同。
    GameVersion,
    /// 上层的检查没通过。
    Check,
    /// 服务器满了。
    Full,
}

#[derive(Clone, Debug)]
pub enum ConnectError {
    /// 服务端拒绝。
    Rejected { code: RejectCode, reason: String },
    /// 客户端自己的检查没通过。
    CheckFailed(String),
    /// 证书验不过。
    Certificate(String),
    /// 证书的指纹和以前记下的不一样。
    PinMismatch { host: String, expected: Fingerprint, got: Fingerprint },
    /// 不验证证书只许连回环地址。
    InsecureNotLoopback(Address),
    /// 每个地址都没连上，逐个列出原因。
    AllFailed(Vec<(Address, String)>),
    /// 配置写错了（没给地址、握手数据太长之类）。
    Config(String),
    /// 这边的 `Net` 或 `Listener` 已经关了。
    Shutdown,
}

impl fmt::Display for CloseReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CloseReason::Local(r) => write!(f, "已断开：{r}"),
            CloseReason::Remote(r) => write!(f, "对方断开：{r}"),
            CloseReason::TimedOut => write!(f, "连接超时"),
            CloseReason::Lost(r) => write!(f, "连接断了：{r}"),
            CloseReason::Protocol(r) => write!(f, "数据不对：{r}"),
            CloseReason::Shutdown => write!(f, "网络已关闭"),
        }
    }
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SendError::Full(_) => write!(f, "发送队列满了"),
            SendError::TooLarge { max } => write!(f, "消息超过上限 {max} 字节"),
            SendError::BadChannel => write!(f, "没有这条通道"),
            SendError::Closed => write!(f, "连接已关闭"),
        }
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectError::Rejected { reason, .. } => write!(f, "服务器拒绝：{reason}"),
            ConnectError::CheckFailed(r) => write!(f, "{r}"),
            ConnectError::Certificate(r) => write!(f, "证书验证失败：{r}"),
            ConnectError::PinMismatch { host, expected, got } => {
                write!(f, "{host} 的证书和以前不一样：以前是 {expected}，现在是 {got}")
            }
            ConnectError::InsecureNotLoopback(a) => write!(f, "{a} 不是本机地址，不能跳过证书验证"),
            ConnectError::AllFailed(list) => {
                write!(f, "连不上")?;
                for (a, e) in list {
                    write!(f, "；{a}：{e}")?;
                }
                Ok(())
            }
            ConnectError::Config(r) => write!(f, "{r}"),
            ConnectError::Shutdown => write!(f, "网络已关闭"),
        }
    }
}

impl std::error::Error for CloseReason {}
impl std::error::Error for SendError {}
impl std::error::Error for ConnectError {}
