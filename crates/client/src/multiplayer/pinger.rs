//! 查服务器的状态，照 `ServerStatusPinger` 和 `ServerSelectionList` 里开查询的那段（design.md D2）。

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use net::{ClientConfig, ConnectError, MemoryPins, Net, RejectCode, ServerAuth, Target};
use protocol::status::{self, ServerStatus};
use protocol::{Component, Protocols};

use super::connect::addresses;

/// 同时最多查几个，照原版线程池的大小。
pub const MAX_PINGS: usize = 5;
/// 连上以后等回答等多久，照 `ServerStatusPinger` 的读超时。
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);

/// 一次查询的结果，对应 `ServerData.State` 里查完的三种。
#[derive(Clone, Debug)]
pub enum Pinged {
    Successful { status: Box<ServerStatus>, ping: Duration },
    /// 版本不同。连状态都问不到时只有服务器说的话。
    Incompatible { version: String, status: Option<Box<ServerStatus>> },
    Unreachable(Component),
}

struct Job {
    key: usize,
    address: String,
}

struct Shared {
    jobs: Mutex<VecDeque<Job>>,
    wake: Condvar,
    stop: AtomicBool,
}

/// 列表页开着时有一个，关掉列表页就丢掉：没开始的不查了，正在查的结果没人要。
pub struct Pinger {
    shared: Arc<Shared>,
    results: Receiver<(usize, Pinged)>,
}

impl Pinger {
    pub fn new(net: Arc<Net>, protocols: Protocols) -> Pinger {
        let shared = Arc::new(Shared { jobs: Mutex::default(), wake: Condvar::new(), stop: AtomicBool::new(false) });
        let (tx, results) = channel();
        for i in 0..MAX_PINGS {
            let (shared, net, protocols, tx) = (shared.clone(), net.clone(), protocols.clone(), tx.clone());
            let work = move || run(&shared, &net, &protocols, &tx);
            std::thread::Builder::new().name(format!("Server Pinger #{i}")).spawn(work).expect("开不了线程");
        }
        Pinger { shared, results }
    }

    /// 排上一个。`key` 原样跟着结果回来。
    pub fn ping(&self, key: usize, address: &str) {
        self.shared.jobs.lock().unwrap().push_back(Job { key, address: address.to_owned() });
        self.shared.wake.notify_one();
    }

    /// 取一个查完的，不等。
    pub fn poll(&self) -> Option<(usize, Pinged)> {
        self.results.try_recv().ok()
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        // 拿着锁改，免得刚看过标志、还没睡下的线程错过叫醒
        let mut jobs = self.shared.jobs.lock().unwrap();
        self.shared.stop.store(true, Ordering::Relaxed);
        jobs.clear();
        self.shared.wake.notify_all();
    }
}

fn run(shared: &Shared, net: &Net, protocols: &Protocols, results: &Sender<(usize, Pinged)>) {
    loop {
        let mut jobs = shared.jobs.lock().unwrap();
        let job = loop {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            match jobs.pop_front() {
                Some(j) => break j,
                None => jobs = shared.wake.wait(jobs).unwrap(),
            }
        };
        drop(jobs);
        let Some(result) = query(shared, net, protocols, &job.address) else { return };
        if results.send((job.key, result)).is_err() {
            return;
        }
    }
}

/// 列表页关了就返回 `None`。
fn query(shared: &Shared, net: &Net, protocols: &Protocols, address: &str) -> Option<Pinged> {
    let cannot = |key| Pinged::Unreachable(Component::translatable(key));
    let Ok(targets) = addresses(address) else { return Some(cannot("multiplayer.status.cannot_resolve")) };
    // 看一眼不等于信任它：什么证书都行，也不记下来
    let auth = ServerAuth::Pinned(Arc::new(MemoryPins::default()));
    let targets = targets.into_iter().map(|address| Target { address, auth: auth.clone() }).collect();
    let mut pending = net.connect(targets, ClientConfig::new(protocol::HANDSHAKE_VERSION));
    let connection = loop {
        match pending.wait_timeout(Duration::from_millis(50)) {
            Some(Ok(c)) => break c,
            Some(Err(ConnectError::Rejected { code: RejectCode::Protocol | RejectCode::GameVersion, reason })) => {
                return Some(Pinged::Incompatible { version: reason, status: None });
            }
            Some(Err(_)) => return Some(cannot("multiplayer.status.cannot_connect")),
            None if shared.stop.load(Ordering::Relaxed) => return None,
            None => {}
        }
    };
    Some(match status::query(connection, protocols, ANSWER_TIMEOUT) {
        Ok((s, ping)) if s.version.compatible() => Pinged::Successful { status: Box::new(s), ping },
        // 原版只显示名字；这里同一个原版版本有许多协议版本，不写出来看不出差在哪
        Ok((s, _)) => Pinged::Incompatible { version: s.version.to_string(), status: Some(Box::new(s)) },
        Err(_) => cannot("multiplayer.status.cannot_connect"),
    })
}
