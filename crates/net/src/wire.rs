//! 一种网络协议要实现的东西。队列、背压、统计、握手、关闭都在外面，换协议只写一个 [`Wire`]。

use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;

use crate::conn::{CloseReason, TransportKind};
use crate::link::Link;
use crate::secure::Secrets;

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Peer {
    pub kind: TransportKind,
    pub remote: SocketAddr,
    pub ip: IpAddr,
}

/// 一条连上了、还没握手的线路。丢掉就是断开。
pub(crate) trait Wire: Send {
    fn peer(&self) -> Peer;
    fn send_handshake(&mut self, data: Bytes) -> BoxFuture<'_, Result<(), String>>;
    /// 长度要按 `handshake::MAX_LEN` 封顶。
    fn recv_handshake(&mut self) -> BoxFuture<'_, Result<Bytes, String>>;
    /// 外面那层加密只有两端知道的导出密钥；没有加密、或者加密不一定到对端为止（过 CDN 的 TLS）时是空的。
    fn exported(&self) -> Result<Vec<u8>, String>;
    /// 握手数据都收发完了，之后的内容用这两把密钥加密。外面那层已经是端到端加密的不用管。
    fn secure(&mut self, secrets: Secrets);
    /// 握手没成：等刚发的那条送到（自己限时），再断开。
    fn finish(self: Box<Self>) -> BoxFuture<'static, ()>;
    /// 在 `run` 之前、连接交给上层之前调一次：挂上统计（`Link::set_stats_source`）。
    fn attach(&mut self, link: &Link);
    /// 握手成了：把 `link.out` 搬到网络、把网络搬进 `link.inn`，直到断开，返回原因。
    ///
    /// - `link.close_requested()` 有了以后，把 `link.out` 里剩下的可靠消息送完（最多 `CLOSE_TIMEOUT`）再断。
    /// - 对端送来的可靠消息要全部放进 `link.inn` 以后才能返回。
    /// - 随时可能被取消（`Net` 丢掉时）。
    fn run(self: Box<Self>, link: Arc<Link>) -> BoxFuture<'static, CloseReason>;
}
