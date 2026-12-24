use std::net::SocketAddr;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use tokio::sync::watch;
use tokio::task::AbortHandle;
use tokio::time::timeout;

use crate::addr::{Address, Scheme};
use crate::cert::{ServerAuth, Verifier};
use crate::config::{ClientConfig, NetConfig, ServerConfig};
use crate::conn::{ConnectError, Connection};
use crate::handshake::{self, Failure};
use crate::listener::Listener;
use crate::{quic, ws};

/// 要连的一个地址，和这个地址的证书怎么验。
#[derive(Clone)]
pub struct Target {
    pub address: Address,
    pub auth: ServerAuth,
}

/// 网络的后台线程。丢掉时关掉它的全部连接，最多等 0.5 秒。
pub struct Net {
    runtime: Option<tokio::runtime::Runtime>,
    shared: Arc<Shared>,
    _timer: TimerResolution,
}

pub(crate) struct Shared {
    pub shutdown: watch::Sender<bool>,
    /// 连出去用的 QUIC 端点，IPv4、IPv6 各一个，第一次用时建。
    clients: Mutex<[Option<quinn::Endpoint>; 2]>,
    /// 全部端点，关的时候要等它们把"断开"发出去。
    endpoints: Mutex<Vec<quinn::Endpoint>>,
}

impl Shared {
    pub fn track(&self, e: &quinn::Endpoint) {
        self.endpoints.lock().unwrap().push(e.clone());
    }

    /// 不再管它：最后一条连接断了以后，端口就放出来。
    pub fn untrack(&self, addr: Option<SocketAddr>) {
        self.endpoints.lock().unwrap().retain(|e| e.local_addr().ok() != addr);
    }

    fn client_endpoint(&self, v6: bool) -> std::io::Result<quinn::Endpoint> {
        let mut c = self.clients.lock().unwrap();
        if let Some(e) = &c[v6 as usize] {
            return Ok(e.clone());
        }
        let e = quic::client_endpoint(v6)?;
        self.track(&e);
        c[v6 as usize] = Some(e.clone());
        Ok(e)
    }
}

impl Net {
    pub fn new(config: NetConfig) -> std::io::Result<Net> {
        let n = std::sync::atomic::AtomicUsize::new(0);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(config.threads.max(1))
            .thread_name_fn(move || format!("net-{}", n.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
            .enable_all()
            .on_thread_start(keep_awake)
            .build()?;
        let shared = Shared {
            shutdown: watch::Sender::new(false),
            clients: Mutex::default(),
            endpoints: Mutex::default(),
        };
        Ok(Net { runtime: Some(runtime), shared: Arc::new(shared), _timer: TimerResolution::raise() })
    }

    fn handle(&self) -> &tokio::runtime::Handle {
        self.runtime.as_ref().expect("只在 drop 里取走").handle()
    }

    /// 开始连：按顺序试 `targets`。马上返回，结果从 `Pending` 里取。
    pub fn connect(&self, targets: Vec<Target>, config: ClientConfig) -> Pending {
        let (tx, rx) = mpsc::channel();
        let shared = self.shared.clone();
        let task = self.handle().spawn(async move {
            let mut shutdown = shared.shutdown.subscribe();
            let result = tokio::select! {
                r = try_all(&shared, targets, &config) => r,
                _ = shutdown.wait_for(|s| *s) => Err(ConnectError::Shutdown),
            };
            let _ = tx.send(result);
        });
        Pending { result: Some(rx), task: task.abort_handle() }
    }

    /// 开服务端，按 `config` 里写的监听 QUIC、WebSocket 或两种。端口占用这类错误当场返回。
    pub fn listen(&self, config: ServerConfig) -> std::io::Result<Listener> {
        let _in_runtime = self.handle().enter();
        Listener::bind(config, &self.shared)
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.shared.shutdown.send_replace(true);
        let Some(rt) = self.runtime.take() else { return };
        let endpoints = std::mem::take(&mut *self.shared.endpoints.lock().unwrap());
        self.shared.clients.lock().unwrap().fill(None);
        for e in &endpoints {
            e.close(0u32.into(), b"");
        }
        let half = Duration::from_millis(250);
        rt.block_on(async {
            let all = async {
                for e in &endpoints {
                    e.wait_idle().await;
                }
            };
            let _ = timeout(half, all).await;
        });
        rt.shutdown_timeout(half);
    }
}

/// 正在进行的连接。丢掉就取消。
pub struct Pending {
    result: Option<mpsc::Receiver<Result<Box<dyn Connection>, ConnectError>>>,
    task: AbortHandle,
}

impl Pending {
    /// 有结果了就取走；取走以后总是 `None`。
    pub fn try_take(&mut self) -> Option<Result<Box<dyn Connection>, ConnectError>> {
        let r = match self.result.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err(ConnectError::Shutdown),
        };
        self.result = None;
        Some(r)
    }

    /// 等结果，最多 `timeout`。会卡住当前线程。
    pub fn wait_timeout(&mut self, timeout: Duration) -> Option<Result<Box<dyn Connection>, ConnectError>> {
        let r = match self.result.as_ref()?.recv_timeout(timeout) {
            Ok(r) => r,
            Err(mpsc::RecvTimeoutError::Timeout) => return None,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(ConnectError::Shutdown),
        };
        self.result = None;
        Some(r)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn try_all(shared: &Shared, targets: Vec<Target>, c: &ClientConfig) -> Result<Box<dyn Connection>, ConnectError> {
    handshake::check_config(&c.game_version, &c.payload).map_err(ConnectError::Config)?;
    if targets.is_empty() {
        return Err(ConnectError::Config("没有给地址".into()));
    }
    let mut failed = Vec::new();
    for t in targets {
        match try_one(shared, &t, c).await {
            Ok(conn) => return Ok(conn),
            Err(Failure::Fatal(e)) => return Err(e),
            Err(Failure::Line(why)) => failed.push((t.address, why)),
        }
    }
    Err(ConnectError::AllFailed(failed))
}

/// 试一个地址。解析出来的每个 IP 平分时限。
async fn try_one(shared: &Shared, t: &Target, c: &ClientConfig) -> Result<Box<dyn Connection>, Failure> {
    let a = &t.address;
    ws::check_host(a).map_err(Failure::Fatal)?;
    let limit = if a.scheme == Scheme::Quic { c.quic_timeout } else { c.ws_timeout };
    let start = tokio::time::Instant::now();
    let ips: Vec<SocketAddr> = match a.host.parse() {
        Ok(ip) => vec![SocketAddr::new(ip, a.port)],
        Err(_) => timeout(limit, tokio::net::lookup_host((a.host.as_str(), a.port)))
            .await
            .map_err(|_| "查域名超时".to_owned())?
            .map_err(|e| format!("查不到域名：{e}"))?
            .collect(),
    };
    if a.scheme != Scheme::Ws
        && matches!(t.auth, ServerAuth::Insecure)
        && !ips.iter().all(|i| i.ip().to_canonical().is_loopback())
    {
        return Err(Failure::Fatal(ConnectError::InsecureNotLoopback(a.clone())));
    }
    let mut why = "域名没有对应的 IP".to_owned();
    for (i, ip) in ips.iter().enumerate() {
        let left = limit.saturating_sub(start.elapsed()) / (ips.len() - i) as u32;
        match timeout(left, try_ip(shared, *ip, t, c)).await {
            Ok(Err(Failure::Line(e))) => why = e,
            Ok(done) => return done,
            Err(_) => why = "超时".into(),
        }
    }
    Err(Failure::Line(why))
}

async fn try_ip(shared: &Shared, ip: SocketAddr, t: &Target, c: &ClientConfig) -> Result<Box<dyn Connection>, Failure> {
    let a = &t.address;
    let verifier = Verifier::new(&t.auth, a.host_port()).map_err(Failure::Fatal)?;
    let wire = if a.scheme == Scheme::Quic {
        let e = shared.client_endpoint(ip.is_ipv6()).map_err(|e| e.to_string())?;
        quic::connect(&e, ip, &a.host, &verifier, &c.limits).await
    } else {
        ws::connect(ip, a, &verifier, c.limits.ws_send_buffer).await
    };
    // 证书的问题不换下一个地址试。
    let wire = wire.map_err(|e| verifier.take_failure().map_or(Failure::Line(e), Failure::Fatal))?;
    let conn = handshake::client(wire, c, shared.shutdown.subscribe()).await?;
    verifier.commit();
    Ok(conn)
}

/// Windows 默认的计时精度是 15.6 毫秒，QUIC 的重传和发送节奏会跟着变粗。
struct TimerResolution;

impl TimerResolution {
    fn raise() -> Self {
        #[cfg(windows)]
        // SAFETY: 没有指针参数；和 drop 里的 timeEndPeriod 成对。
        unsafe {
            windows_sys::Win32::Media::timeBeginPeriod(1);
        }
        TimerResolution
    }
}

impl Drop for TimerResolution {
    fn drop(&mut self) {
        #[cfg(windows)]
        // SAFETY: 同上。
        unsafe {
            windows_sys::Win32::Media::timeEndPeriod(1);
        }
    }
}

/// 当前线程不许系统为省电降频，优先级提一档。网络线程平时几乎不占 CPU，但是要随叫随到：
/// Windows 会把没有前台窗口的进程（专用服务器就是）放到小核低频跑，500 条连接时往返会从十几毫秒涨到一秒多。
fn keep_awake() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::*;
        let state = THREAD_POWER_THROTTLING_STATE {
            Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: 0,
        };
        // SAFETY: 句柄是当前线程的伪句柄；结构体活到调用结束，大小如实给。失败了只是照旧，不用管。
        unsafe {
            let me = GetCurrentThread();
            let size = size_of::<THREAD_POWER_THROTTLING_STATE>() as u32;
            SetThreadInformation(me, ThreadPowerThrottling, (&raw const state).cast(), size);
            SetThreadPriority(me, THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }
}
