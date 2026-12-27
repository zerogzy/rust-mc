use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::config::{ClientConfig, ServerConfig, WsBind};
use crate::conn::{ConnectError, Connection};
use crate::link::{Slot, Taken};
use crate::wire::Wire;
use crate::{handshake, quic, runtime, ws};

/// 服务端。丢掉时停止接受新连接，已经取走的连接不受影响。
pub struct Listener {
    shared: Arc<Shared>,
    tasks: Vec<AbortHandle>,
    quic: Option<(quinn::Endpoint, Arc<runtime::Shared>)>,
    quic_addr: Option<SocketAddr>,
    ws_addr: Option<SocketAddr>,
}

struct Shared {
    config: ServerConfig,
    /// 握手完、等上层来取的。
    ready: Mutex<VecDeque<Box<dyn Connection>>>,
    arrived: Condvar,
    connections: Taken,
    handshakes: Arc<AtomicUsize>,
    closed: AtomicBool,
}

impl Shared {
    fn new(config: ServerConfig) -> Arc<Shared> {
        Arc::new(Shared {
            config,
            ready: Mutex::default(),
            arrived: Condvar::new(),
            connections: Taken::default(),
            handshakes: Arc::default(),
            closed: AtomicBool::new(false),
        })
    }

    fn deliver(&self, c: Box<dyn Connection>) {
        let mut q = self.ready.lock().unwrap();
        if self.closed.load(Ordering::Acquire) {
            drop(q);
            return; // 丢掉就是断开
        }
        q.push_back(c);
        drop(q);
        self.arrived.notify_one();
    }

    /// 握手，整个过程（从 TCP 或 QUIC 的首包起）有一个时限。
    fn shake(
        self: &Arc<Self>,
        guard: Slot,
        shutdown: watch::Receiver<bool>,
        wire: impl Future<Output = Result<Box<dyn Wire>, String>> + Send + 'static,
    ) {
        let shared = self.clone();
        tokio::spawn(async move {
            let _guard = guard;
            let mut stop = shutdown.clone();
            let work = async {
                let wire = wire.await.ok()?;
                handshake::server(wire, &shared.config, &shared.connections, shutdown).await
            };
            let done = tokio::select! {
                r = timeout(shared.config.handshake_timeout, work) => r,
                _ = stop.wait_for(|s| *s) => return,
            };
            if let Ok(Some(c)) = done {
                shared.deliver(c);
            }
        });
    }
}

impl Listener {
    /// 只接受 `connect_local` 的服务端（单人）。不看 `quic`、`ws` 两项，不起后台线程。
    pub fn memory(config: ServerConfig) -> Listener {
        Listener { shared: Shared::new(config), tasks: Vec::new(), quic: None, quic_addr: None, ws_addr: None }
    }

    /// 要在 `tokio` 运行时里调。
    pub(crate) fn bind(config: ServerConfig, net: &Arc<runtime::Shared>) -> std::io::Result<Listener> {
        let bad = |e: String| std::io::Error::new(std::io::ErrorKind::InvalidInput, e);
        handshake::check_config(&config.game_version, &Default::default()).map_err(bad)?;
        let mut l = Listener::memory(config);
        let config = &l.shared.config;
        // 两个都绑好了再开始接，有一个绑不上时不会留下半个服务端。
        let ws = match &config.ws {
            Some(b) => Some((bind_tcp(b, config.limits.ws_send_buffer)?, b.clone())),
            None => None,
        };
        let quic = match &config.quic {
            Some(b) => Some(quic::listen(b.addr, &b.identity, &config.limits)?),
            None => None,
        };
        if let Some((tcp, bind)) = ws {
            let tls = match &bind.identity {
                Some(i) => Some(i.tls(&[b"http/1.1"]).map_err(|e| bad(e.to_string()))?),
                None => None,
            };
            let tls = tls.map(|t| tokio_rustls::TlsAcceptor::from(Arc::new(t)));
            l.ws_addr = Some(tcp.local_addr()?);
            let task = tokio::spawn(accept_ws(tcp, Arc::new(bind), tls, l.shared.clone(), net.shutdown.subscribe()));
            l.tasks.push(task.abort_handle());
        }
        if let Some(e) = quic {
            l.quic_addr = Some(e.local_addr()?);
            net.track(&e);
            let task = tokio::spawn(accept_quic(e.clone(), l.shared.clone(), net.shutdown.subscribe()));
            l.tasks.push(task.abort_handle());
            l.quic = Some((e, net.clone()));
        }
        Ok(l)
    }

    /// 取一条握手完成的连接，不分协议。
    pub fn try_accept(&self) -> Option<Box<dyn Connection>> {
        self.shared.ready.lock().unwrap().pop_front()
    }

    /// 等一条连接，最多 `timeout`。会卡住当前线程。
    pub fn accept_timeout(&self, timeout: Duration) -> Option<Box<dyn Connection>> {
        let q = self.shared.ready.lock().unwrap();
        self.shared.arrived.wait_timeout_while(q, timeout, |q| q.is_empty()).unwrap().0.pop_front()
    }

    /// 同进程连上来，走内存通道。握手的检查照样做，当场返回。
    pub fn connect_local(&self, config: ClientConfig) -> Result<Box<dyn Connection>, ConnectError> {
        let (client, server) = handshake::local(&config, &self.shared.config, &self.shared.connections)?;
        self.shared.deliver(server);
        Ok(client)
    }

    /// 实际监听的地址（绑 0 号端口时用它看分到了哪个）。
    pub fn quic_addr(&self) -> Option<SocketAddr> {
        self.quic_addr
    }

    pub fn ws_addr(&self) -> Option<SocketAddr> {
        self.ws_addr
    }

    /// 现在有多少条连接（含还没取走的）。
    pub fn connection_count(&self) -> usize {
        self.shared.connections.all.load(Ordering::Acquire)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.tasks.iter().for_each(AbortHandle::abort);
        if let Some((e, net)) = &self.quic {
            e.set_server_config(None); // 端点还在给已有的连接收发，只是不接新的
            net.untrack(self.quic_addr);
        }
        let left = {
            let mut q = self.shared.ready.lock().unwrap();
            self.shared.closed.store(true, Ordering::Release);
            std::mem::take(&mut *q)
        };
        drop(left);
    }
}

fn bind_tcp(b: &WsBind, send_buffer: Option<u32>) -> std::io::Result<tokio::net::TcpListener> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::for_address(b.addr), Type::STREAM, Some(Protocol::TCP))?;
    if b.addr.is_ipv6() && b.addr.ip().is_unspecified() {
        s.set_only_v6(false)?;
    }
    // Windows 上 SO_REUSEADDR 会让两个程序同时占一个端口，只在别的系统上开（重启后马上能再绑）。
    #[cfg(not(windows))]
    s.set_reuse_address(true)?;
    if let Some(n) = send_buffer {
        let _ = s.set_send_buffer_size(n as usize); // 接进来的连接会继承
    }
    s.bind(&b.addr.into())?;
    s.listen(1024)?;
    s.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(s.into())
}

async fn accept_ws(
    tcp: tokio::net::TcpListener,
    bind: Arc<WsBind>,
    tls: Option<tokio_rustls::TlsAcceptor>,
    shared: Arc<Shared>,
    shutdown: watch::Receiver<bool>,
) {
    loop {
        let (stream, remote) = match tcp.accept().await {
            Ok(x) => x,
            Err(_) => {
                // 对方刚连就断、句柄用光都会到这里，歇一下接着接。
                tokio::time::sleep(Duration::from_millis(20)).await;
                continue;
            }
        };
        let Some(guard) = Slot::take(&shared.handshakes, shared.config.max_handshakes) else { continue };
        let (bind, tls) = (bind.clone(), tls.clone());
        shared.shake(guard, shutdown.clone(), async move { ws::accept(stream, remote, tls, &bind).await });
    }
}

async fn accept_quic(e: quinn::Endpoint, shared: Arc<Shared>, shutdown: watch::Receiver<bool>) {
    while let Some(incoming) = e.accept().await {
        let max = shared.config.max_handshakes;
        // 忙的时候先让对方证明地址是真的，伪造源地址的就占不了名额。
        if shared.handshakes.load(Ordering::Relaxed) * 2 >= max && incoming.may_retry() {
            let _ = incoming.retry();
            continue;
        }
        match Slot::take(&shared.handshakes, max) {
            Some(guard) => shared.shake(guard, shutdown.clone(), quic::accept(incoming)),
            None => incoming.refuse(),
        }
    }
}
