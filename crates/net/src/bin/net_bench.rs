//! 传输层的回显服务器、机器人压测和性能数字（design.md D11）。用法见 `USAGE`。
//!
//! 坏网络下的 WebSocket 走 `netsim` 的 TCP 模型，不是真实 TCP 丢包。

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use net::netsim::{Conditions, TcpRelay, UdpRelay};
use net::{
    Address, Bytes, Channel, ClientConfig, Congestion, Connection, Identity, Limits, Listener, MemoryPins, Net,
    NetConfig, QuicBind, Scheme, ServerAuth, ServerConfig, Target, WsBind,
};

const USAGE: &str = "用法：net_bench <命令> [--选项 值]...
  echo        回显服务器，一直跑到 Ctrl+C
                --quic 地址（127.0.0.1:7777） --ws 地址（127.0.0.1:7778） --path /路径（/） --max 连接数（1000）
                --push 字节（0，每秒 20 次给每条连接推这么大的可靠消息） --threads 网络线程数（不写就和专用服务器一样，按核数 2～4 个）
  bots        机器人：连上去，每秒 20 次发可靠和不可靠消息，量往返
                --addr quic://127.0.0.1:7777 --count 个数（100） --seconds 秒（10）
  latency     丢包 0、1、5、10% 时两种消息的单程延迟
                --rtt 毫秒（50） --seconds 每档秒数（15） --conns 每种连接数（16） --bulk 千字节每秒（0，同时发的大块数据）
                --bandwidth 千字节每秒（0 不限，每条连接自己的线路）
  throughput  区块大小（100 KB，压不动）的数据的吞吐
                --rtt 毫秒（50） --seconds 每格秒数（4）
  latency、throughput 都能加：
                --wire 名字（不用自带的坏网络，线路由外面的 tc netem 设好，只跑一档，名字写进表里）
                --kind cubic、bbr 或 ws（只跑这一种） --bind 服务端的地址（127.0.0.1）
  load        100、500 个机器人时服务端进程的 CPU 和内存
                --seconds 每格秒数（10） --push 字节（2048）";

const VERSION: &str = "net_bench";
const TICK: Duration = Duration::from_millis(50);
const WAIT: Duration = Duration::from_secs(20);

type Res<T> = Result<T, String>;

struct Args(Vec<(String, String)>);

impl Args {
    fn parse(known: &[&str], mut it: impl Iterator<Item = String>) -> Res<Args> {
        let mut v = Vec::new();
        while let Some(k) = it.next() {
            let name = k.strip_prefix("--").filter(|n| known.contains(n)).ok_or(format!("不认识的参数 {k}"))?;
            v.push((name.to_owned(), it.next().ok_or(format!("{k} 后面要有值"))?));
        }
        Ok(Args(v))
    }

    fn get<T: std::str::FromStr>(&self, name: &str, default: T) -> Res<T> {
        match self.0.iter().rev().find(|(k, _)| k == name) {
            Some((_, v)) => v.parse().map_err(|_| format!("--{name} 的值不对：{v}")),
            None => Ok(default),
        }
    }
}

fn main() -> ExitCode {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let r = match cmd.as_str() {
        "echo" => Args::parse(&["quic", "ws", "path", "max", "push", "threads", "child"], it).and_then(|a| echo(&a)),
        "bots" => Args::parse(&["addr", "count", "seconds"], it).and_then(|a| bots(&a)),
        "latency" => Args::parse(&["rtt", "seconds", "conns", "bulk", "bandwidth", "wire", "kind", "bind"], it).and_then(|a| latency(&a)),
        "throughput" => Args::parse(&["rtt", "seconds", "wire", "kind", "bind"], it).and_then(|a| throughput(&a)),
        "load" => Args::parse(&["seconds", "push"], it).and_then(|a| load(&a)),
        "" => Err("要写命令".into()),
        c => Err(format!("不认识的命令 {c}")),
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn new_net() -> Res<Net> {
    Net::new(NetConfig::default()).map_err(|e| format!("网络线程起不来：{e}"))
}

fn micros(since: Instant) -> u64 {
    since.elapsed().as_micros() as u64
}

// ---- 回显服务器 ----

fn echo(a: &Args) -> Res<()> {
    let bad = |e: std::net::AddrParseError| format!("监听地址不对：{e}");
    let mut c = ServerConfig::new(VERSION);
    c.max_connections = a.get("max", 1000)?;
    c.max_handshakes = c.max_connections;
    let identity = Identity::self_signed(&["localhost"]).map_err(|e| e.to_string())?;
    println!("fingerprint {}", identity.fingerprint());
    let addr = a.get("quic", "127.0.0.1:7777".to_owned())?.parse().map_err(bad)?;
    c.quic = Some(QuicBind { addr, identity });
    let mut ws = WsBind::new(a.get("ws", "127.0.0.1:7778".to_owned())?.parse().map_err(bad)?);
    ws.path = a.get("path", "/".to_owned())?;
    c.ws = Some(ws);
    let push: usize = a.get("push", 0)?;
    let net = NetConfig { threads: a.get("threads", NetConfig::server().threads)? };
    let net = Net::new(net).map_err(|e| format!("网络线程起不来：{e}"))?;
    let l = net.listen(c).map_err(|e| format!("监听不了：{e}"))?;
    println!("quic://{}", l.quic_addr().expect("上面开了"));
    println!("ws://{}{}", l.ws_addr().expect("上面开了"), a.get("path", "/".to_owned())?);
    if a.get("child", 0)? == 0 {
        return serve(&l, push, || true);
    }
    // 压测起的子进程：标准输入来一行就报一次用量，关了就退出，父进程没了也不会留下。
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in std::io::stdin().lines().map_while(Result::ok) {
            if tx.send(()).is_err() {
                return;
            }
        }
    });
    serve(&l, push, || match rx.try_recv() {
        Ok(()) => {
            let (cpu, mem) = usage();
            println!("{cpu} {mem} {}", l.connection_count());
            std::io::stdout().flush().is_ok()
        }
        Err(std::sync::mpsc::TryRecvError::Empty) => true,
        Err(_) => false,
    })
}

/// 一个线程轮询全部连接，像游戏线程那样。
fn serve(l: &Listener, push: usize, mut go_on: impl FnMut() -> bool) -> Res<()> {
    let mut conns: Vec<Box<dyn Connection>> = Vec::new();
    let data = Bytes::from(noise(1, push));
    let mut next = Instant::now();
    while go_on() {
        while let Some(c) = l.try_accept() {
            conns.push(c);
        }
        let push_now = push > 0 && Instant::now() >= next;
        if push_now {
            next = Instant::now() + TICK;
        }
        conns.retain(|c| {
            if push_now {
                let _ = c.try_send(Channel::Reliable(1), data.clone().into());
            }
            loop {
                match c.try_recv() {
                    Ok(Some((ch, m))) => drop(c.try_send(ch, m)),
                    Ok(None) => return true,
                    Err(_) => return false,
                }
            }
        });
        std::thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

// ---- 机器人 ----

fn target(address: Address) -> Target {
    let local = address.host.parse::<std::net::IpAddr>().is_ok_and(|i| i.is_loopback());
    let auth = if local { ServerAuth::Insecure } else { ServerAuth::Pinned(std::sync::Arc::new(MemoryPins::default())) };
    Target { address, auth }
}

fn connect(net: &Net, address: &Address, limits: &Limits) -> Res<Box<dyn Connection>> {
    let mut c = ClientConfig::new(VERSION);
    c.limits = limits.clone();
    (c.quic_timeout, c.ws_timeout) = (WAIT, WAIT);
    let r = net.connect(vec![target(address.clone())], c).wait_timeout(WAIT * 2);
    r.ok_or("一直连不上")?.map_err(|e| e.to_string())
}

#[derive(Default)]
struct Samples(Vec<u64>);

impl Samples {
    fn text(&mut self) -> String {
        if self.0.is_empty() {
            return "没有收到".into();
        }
        self.0.sort_unstable();
        let at = |p: f64| self.0[((self.0.len() - 1) as f64 * p) as usize] as f64 / 1000.0;
        format!("{:.1} / {:.1}", at(0.5), at(0.99))
    }
}

struct BotResult {
    reliable: Samples,
    unreliable: Samples,
    sent: usize,
    /// 停止发送时已经收回的可靠消息；其余的那时还在路上。
    in_time: usize,
}

/// 每 50 个机器人一个 `Net`（各有自己的线程和 UDP 套接字），免得瓶颈在压测这头。一个线程带全部机器人：每 50 毫秒各发一条可靠（100 字节）、一条不可靠（60 字节），收回显。
fn run_bots(addr: &Address, count: usize, time: Duration, mut measure: impl FnMut()) -> Res<BotResult> {
    let nets = (0..count.div_ceil(50)).map(|_| new_net()).collect::<Res<Vec<_>>>()?;
    let mut conns = Vec::new();
    // 分批连，别一下子把握手的名额占满。
    for batch in (0..count).collect::<Vec<_>>().chunks(32) {
        let mut waiting: Vec<_> = batch
            .iter()
            .map(|i| {
                let mut c = ClientConfig::new(VERSION);
                (c.quic_timeout, c.ws_timeout) = (WAIT, WAIT);
                nets[i / 50].connect(vec![target(addr.clone())], c)
            })
            .collect();
        for p in &mut waiting {
            conns.push(p.wait_timeout(WAIT * 2).ok_or("一直连不上")?.map_err(|e| e.to_string())?);
        }
    }
    let mut r = BotResult { reliable: Samples::default(), unreliable: Samples::default(), sent: 0, in_time: 0 };
    let start = Instant::now();
    let ticks = (time.as_millis() / TICK.as_millis()) as usize;
    for tick in 0..ticks {
        if tick == ticks / 10 {
            measure(); // 热身完，开始算用量
        }
        let end = start + TICK * (tick as u32 + 1);
        for (i, c) in conns.iter().enumerate() {
            let now = micros(start).to_le_bytes();
            let mut m = vec![i as u8; 100];
            m[..8].copy_from_slice(&now);
            c.try_send(Channel::Reliable(0), m.clone().into()).map_err(|e| e.to_string())?;
            m.truncate(60);
            c.try_send(Channel::Unreliable, m.into()).map_err(|e| e.to_string())?;
            r.sent += 1;
        }
        while Instant::now() < end {
            r.take(&conns, start)?;
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    measure(); // 连接还在的时候
    // 到点时还在路上的不算丢：可靠消息等到收齐，等满了还没有才是真的没送到。
    r.in_time = r.reliable.0.len();
    let end = Instant::now() + WAIT;
    while r.reliable.0.len() < r.sent && Instant::now() < end {
        r.take(&conns, start)?;
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(r)
}

impl BotResult {
    /// 收下已经到了的。
    fn take(&mut self, conns: &[Box<dyn Connection>], start: Instant) -> Res<()> {
        for c in conns {
            while let Some((ch, m)) = c.try_recv().map_err(|e| e.to_string())? {
                let b = m.into_bytes();
                let Some(t) = b.first_chunk::<8>() else { continue };
                let lat = micros(start).saturating_sub(u64::from_le_bytes(*t));
                match ch {
                    Channel::Reliable(0) => self.reliable.0.push(lat),
                    Channel::Unreliable => self.unreliable.0.push(lat),
                    _ => {}
                }
            }
        }
        Ok(())
    }
}

fn bots(a: &Args) -> Res<()> {
    let addr: Address = a.get("addr", "quic://127.0.0.1:7777".to_owned())?.parse().map_err(|e| format!("{e}"))?;
    let (count, secs) = (a.get("count", 100)?, a.get("seconds", 10)?);
    let mut r = run_bots(&addr, count, Duration::from_secs(secs), || {})?;
    println!("{count} 个机器人，{secs} 秒，每种发了 {} 条", r.sent);
    println!("可靠：收回 {} 条（停止发送时 {} 条），往返中位数 / p99 {} 毫秒", r.reliable.0.len(), r.in_time, r.reliable.text());
    println!("不可靠：收回 {} 条，往返中位数 / p99 {} 毫秒", r.unreliable.0.len(), r.unreliable.text());
    Ok(())
}

fn load(a: &Args) -> Res<()> {
    let (secs, push): (u64, usize) = (a.get("seconds", 10)?, a.get("push", 2048)?);
    println!("| 协议 | 连接数 | 服务端 CPU（占一个核的百分比） | 服务端内存 MB | 每条连接 KB | 可靠往返 中位数 / p99 毫秒 | 不可靠往返 中位数 / p99 毫秒 |");
    println!("|---|---|---|---|---|---|---|");
    for (name, scheme) in [("QUIC", "quic://"), ("WebSocket", "ws://")] {
        for count in [100, 500] {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut child = Command::new(exe)
                .args(["echo", "--child", "1", "--quic", "127.0.0.1:0", "--ws", "127.0.0.1:0", "--push"])
                .arg(push.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .map_err(|e| format!("起不了服务端进程：{e}"))?;
            let r = load_one(&mut child, scheme, count, Duration::from_secs(secs));
            drop(child.stdin.take()); // 关了标准输入它就退出
            let _ = child.wait();
            let (cpu, mem, base, mut b) = r?;
            println!(
                "| {name} | {count} | {cpu:.1} | {:.1} | {:.0} | {} | {} |",
                mem as f64 / 1e6,
                mem.saturating_sub(base) as f64 / 1e3 / count as f64,
                b.reliable.text(),
                b.unreliable.text()
            );
        }
    }
    Ok(())
}

fn load_one(child: &mut std::process::Child, scheme: &str, count: usize, time: Duration) -> Res<(f64, u64, u64, BotResult)> {
    let mut input = child.stdin.as_ref().expect("上面接了管道");
    let mut lines = BufReader::new(child.stdout.as_mut().expect("上面接了管道")).lines();
    let mut line = || lines.next().ok_or("服务端进程退出了")?.map_err(|e| e.to_string());
    let mut addr = None;
    for _ in 0..3 {
        let l = line()?;
        if l.starts_with(scheme) {
            addr = Some(l.parse::<Address>().map_err(|e| e.to_string())?);
        }
    }
    let addr = addr.ok_or("服务端没有报地址")?;
    let mut ask = || -> Res<(f64, u64)> {
        writeln!(input).map_err(|e| e.to_string())?;
        let l = line()?;
        let mut f = l.split(' ');
        let mut next = || f.next().ok_or("用量读不懂".to_owned());
        Ok((next()?.parse().map_err(|_| "用量读不懂")?, next()?.parse().map_err(|_| "用量读不懂")?))
    };
    let (_, base) = ask()?;
    let mut points = Vec::new();
    let r = run_bots(&addr, count, time, || points.push(ask().map(|u| (u, Instant::now()))))?;
    let [a, b] = <[_; 2]>::try_from(points).map_err(|_| "时间太短")?;
    let (((cpu0, _), t0), ((cpu1, mem), t1)) = (a?, b?);
    Ok(((cpu1 - cpu0) / (t1 - t0).as_secs_f64() * 100.0, mem, base, r))
}

/// 本进程用掉的 CPU 秒数和私有内存字节数。
#[cfg(windows)]
fn usage() -> (f64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: 全是整数字段，零是合法值。
    let mut mem: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    mem.cb = size;
    // SAFETY: 指针都指向上面的局部变量，大小如实给了；EX 版本的前半和普通版本布局相同，这是文档写的用法。
    unsafe {
        let me = GetCurrentProcess();
        GetProcessTimes(me, &mut created, &mut exited, &mut kernel, &mut user);
        K32GetProcessMemoryInfo(me, (&raw mut mem).cast::<PROCESS_MEMORY_COUNTERS>(), size);
    }
    let secs = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    (secs(kernel) + secs(user), mem.PrivateUsage as u64)
}

/// 同上，读 `/proc`；内存是常驻的那部分。读不到是 0。
#[cfg(not(windows))]
fn usage() -> (f64, u64) {
    let read = |f| std::fs::read_to_string(f).unwrap_or_default();
    // 进程名里可能有空格，从右括号后面数起：第 12、13 个是用户态、内核态的滴答，Linux 上一秒 100 个
    let stat = read("/proc/self/stat");
    let ticks: f64 = stat.rsplit(')').next().unwrap_or("").split_whitespace().skip(11).take(2).filter_map(|v| v.parse::<f64>().ok()).sum();
    let status = read("/proc/self/status");
    let kb: u64 = status.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|l| l.split_whitespace().next()?.parse().ok()).unwrap_or(0);
    (ticks / 100.0, kb * 1024)
}

// ---- 坏网络下的延迟和吞吐 ----

#[derive(Clone, Copy)]
struct Kind {
    name: &'static str,
    scheme: Scheme,
    congestion: Congestion,
}

const KINDS: [Kind; 3] = [
    Kind { name: "QUIC（Cubic）", scheme: Scheme::Quic, congestion: Congestion::Cubic },
    Kind { name: "QUIC（BBR）", scheme: Scheme::Quic, congestion: Congestion::Bbr },
    Kind { name: "WebSocket（TCP 模型）", scheme: Scheme::Ws, congestion: Congestion::Cubic },
];

/// `--wire`、`--kind`、`--bind`：线路的名字（None = 用自带的坏网络），跑哪几种，服务端在哪个地址上听。
fn picked(a: &Args) -> Res<(Option<String>, Vec<Kind>, std::net::IpAddr)> {
    let bind = a.get("bind", std::net::Ipv4Addr::LOCALHOST.into())?;
    let wire = Some(a.get("wire", String::new())?).filter(|w| !w.is_empty());
    let which = match a.get("kind", String::new())?.as_str() {
        "" => 0..3,
        "cubic" => 0..1,
        "bbr" => 1..2,
        "ws" => 2..3,
        k => return Err(format!("不认识的 --kind {k}")),
    };
    let mut kinds = KINDS[which].to_vec();
    if wire.is_some() {
        kinds.iter_mut().filter(|k| k.scheme == Scheme::Ws).for_each(|k| k.name = "WebSocket（系统的 TCP）");
    }
    Ok((wire, kinds, bind))
}

/// 一对连接，中间隔着坏网络。中继要活到量完。
struct Line {
    client: Box<dyn Connection>,
    server: Box<dyn Connection>,
    _listener: Listener,
    _relays: (Option<UdpRelay>, Option<TcpRelay>),
}

/// 服务端在 `bind` 上听。
fn line(net: &Net, kind: Kind, bind: std::net::IpAddr, cond: Option<Conditions>) -> Res<Line> {
    let any = std::net::SocketAddr::new(bind, 0);
    let limits = Limits { congestion: kind.congestion, compress_over: None, ..Limits::default() };
    let mut c = ServerConfig::new(VERSION);
    c.handshake_timeout = WAIT;
    c.limits = limits.clone();
    if kind.scheme == Scheme::Quic {
        let identity = Identity::self_signed(&["localhost"]).map_err(|e| e.to_string())?;
        c.quic = Some(QuicBind { addr: any, identity });
    } else {
        c.ws = Some(WsBind::new(any));
    }
    let l = net.listen(c).map_err(|e| e.to_string())?;
    let mut addr = l.quic_addr().or(l.ws_addr()).expect("上面开了一个");
    let mut relays = (None, None);
    if let Some(cond) = cond {
        if kind.scheme == Scheme::Quic {
            let r = UdpRelay::start(addr, cond).map_err(|e| e.to_string())?;
            addr = r.addr();
            relays.0 = Some(r);
        } else {
            let r = TcpRelay::start(addr, cond).map_err(|e| e.to_string())?;
            addr = r.addr();
            relays.1 = Some(r);
        }
    }
    let address: Address = match kind.scheme {
        Scheme::Quic => format!("quic://{addr}"),
        _ => format!("ws://{addr}/"),
    }
    .parse()
    .map_err(|e: net::AddressError| e.to_string())?;
    let client = connect(net, &address, &limits)?;
    let server = l.accept_timeout(WAIT).ok_or("服务端没有接到连接")?;
    Ok(Line { client, server, _listener: l, _relays: relays })
}

fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 56) as u8
        })
        .collect()
}

fn latency(a: &Args) -> Res<()> {
    let (rtt, secs, conns, bulk): (u64, u64, u64, usize) =
        (a.get("rtt", 50)?, a.get("seconds", 15)?, a.get("conns", 16)?, a.get("bulk", 0)?);
    let bandwidth = Some(a.get("bandwidth", 0u64)? * 1000).filter(|b| *b > 0);
    let (wire, kinds, bind) = picked(a)?;
    let net = new_net()?;
    let path = match &wire {
        Some(w) => format!("线路 {w}"),
        None => format!("往返 {rtt} 毫秒，线路带宽 {}", bandwidth.map_or("不限".into(), |b| format!("{} KB/s", b / 1000))),
    };
    println!("{path}，每种 {conns} 条连接、{secs} 秒，服务端每 50 毫秒各发一条 100 字节的消息，同时发 {bulk} KB/s 大块数据。单程延迟，中位数 / p99，毫秒。");
    println!("| {} | 协议 | 可靠 | 不可靠 | 不可靠送到 | 大块数据 KB/s |", if wire.is_some() { "线路" } else { "丢包" });
    println!("|---|---|---|---|---|---|");
    let all = [0.0, 0.01, 0.05, 0.10];
    for &loss in if wire.is_some() { &all[..1] } else { &all[..] } {
        let label = wire.clone().unwrap_or_else(|| format!("{:.0}%", loss * 100.0));
        // 三种一起跑，机器上别的负载对它们一样。
        let rows = std::thread::scope(|sc| {
            let all: Vec<_> = kinds
                .iter()
                .map(|kind| {
                    let runs: Vec<_> = (0..conns)
                        .map(|seed| {
                            let cond = Conditions {
                                delay: Duration::from_micros(rtt * 500),
                                loss,
                                bandwidth,
                                seed: seed + 1,
                                ..Default::default()
                            };
                            let (net, relay) = (&net, wire.is_none());
                            sc.spawn(move || latency_one(line(net, *kind, bind, relay.then_some(cond))?, *kind, seed + 1, Duration::from_secs(secs), bulk))
                        })
                        .collect();
                    (kind, runs)
                })
                .collect();
            all.into_iter()
                .map(|(kind, runs)| {
                    let (mut rel, mut unrel, mut sent, mut bytes) = (Samples::default(), Samples::default(), 0, 0);
                    for r in runs {
                        let (r, u, s, b) = r.join().map_err(|_| "量延迟的线程崩了".to_owned())??;
                        rel.0.extend(r);
                        unrel.0.extend(u);
                        sent += s;
                        bytes += b;
                    }
                    let arrived = unrel.0.len() as f64 / sent as f64 * 100.0;
                    let rate = bytes as f64 / 1e3 / (secs * conns) as f64;
                    Ok(format!(
                        "| {label} | {} | {} | {} | {arrived:.1}% | {rate:.0} |",
                        kind.name, rel.text(), unrel.text()
                    ))
                })
                .collect::<Res<Vec<_>>>()
        })?;
        rows.iter().for_each(|r| println!("{r}"));
    }
    Ok(())
}

type LatencyRun = (Vec<u64>, Vec<u64>, usize, usize);

/// 返回（可靠的延迟，不可靠的延迟，每种发了几条，收到的大块数据字节数）。
fn latency_one(l: Line, kind: Kind, seed: u64, time: Duration, bulk: usize) -> Res<LatencyRun> {
    let start = Instant::now();
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        let send = sc.spawn(|| {
            let mut sent = 0;
            // 大块按 50 毫秒一份发，像区块那样走另一条通道；排满了就跳过。
            let chunk = Bytes::from(noise(seed, bulk * 1000 / 20));
            while start.elapsed() < time {
                let mut m = vec![7; 100];
                m[..8].copy_from_slice(&micros(start).to_le_bytes());
                if !chunk.is_empty() && l.server.stats().queued_bytes < 200_000 {
                    let _ = l.server.try_send(Channel::Reliable(1), chunk.clone().into());
                }
                let r = l.server.try_send(Channel::Reliable(0), m.clone().into());
                let u = l.server.try_send(Channel::Unreliable, m.into());
                if r.is_err() || u.is_err() {
                    return Err("发不出去".to_owned());
                }
                sent += 1;
                std::thread::sleep((start + TICK * sent as u32).saturating_duration_since(Instant::now()));
            }
            Ok(sent)
        });
        let recv = sc.spawn(|| {
            let (mut rel, mut unrel, mut bytes) = (Vec::new(), Vec::new(), 0);
            loop {
                match l.client.recv_timeout(Duration::from_millis(100)).map_err(|e| e.to_string())? {
                    Some((Channel::Reliable(1), m)) => bytes += m.into_bytes().len(),
                    Some((ch, m)) => {
                        let b = m.into_bytes();
                        let t = u64::from_le_bytes(b[..8].try_into().expect("自己发的有 100 字节"));
                        let v = if ch == Channel::Unreliable { &mut unrel } else { &mut rel };
                        v.push(micros(start) - t);
                    }
                    None if done.load(std::sync::atomic::Ordering::Relaxed) => return Ok::<_, String>((rel, unrel, bytes)),
                    None => {}
                }
            }
        });
        let sent = send.join().map_err(|_| "发送线程崩了".to_owned())?;
        // 等在路上的到齐，可靠消息一条都不能少算，否则最慢的那些不在统计里。
        let end = Instant::now() + WAIT;
        while l.client.stats().messages_received < l.server.stats().messages_sent && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
            // WebSocket 什么都不丢，自己的队列空了也可能还排在系统的发送缓冲里，要等到收齐
            if kind.scheme == Scheme::Quic && l.server.stats().queued_bytes == 0 && start.elapsed() > time + Duration::from_secs(3) {
                break; // 剩下的差额是丢掉的不可靠消息
            }
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        let (rel, unrel, bytes) = recv.join().map_err(|_| "接收线程崩了".to_owned())??;
        let sent = sent?;
        if rel.len() != sent {
            return Err(format!("{} 的可靠消息发了 {sent} 条，只收到 {}", kind.name, rel.len()));
        }
        Ok((rel, unrel, sent, bytes))
    })
}

fn throughput(a: &Args) -> Res<()> {
    let (rtt, secs): (u64, u64) = (a.get("rtt", 50)?, a.get("seconds", 4)?);
    let net = new_net()?;
    let time = Duration::from_secs(secs);
    let (wire, kinds, bind) = picked(a)?;
    if let Some(w) = wire {
        for kind in kinds {
            let l = line(&net, kind, bind, None)?;
            println!("| {w} | {} | {:.2} |", kind.name, pour(&*l.server, &*l.client, time)?);
        }
        return Ok(());
    }
    println!("一条连接，100 KB 的消息，压缩关掉，{secs} 秒。MB/s。");
    println!("| 协议 | 回环直连 | 往返 {rtt} 毫秒 | 加丢包 1% | 加丢包 5% |");
    println!("|---|---|---|---|---|");
    let memory = {
        let l = Listener::memory(ServerConfig::new(VERSION));
        let c = l.connect_local(ClientConfig::new(VERSION)).map_err(|e| e.to_string())?;
        pour(&*l.try_accept().ok_or("没有接到内存连接")?, &*c, time)?
    };
    println!("| 内存通道 | {memory:.0} | | | |");
    for kind in kinds {
        print!("| {} |", kind.name);
        for loss in [None, Some(0.0), Some(0.01), Some(0.05)] {
            let delay = Duration::from_micros(rtt * 500);
            let l = line(&net, kind, bind, loss.map(|loss| Conditions { delay, loss, ..Default::default() }))?;
            print!(" {:.2} |", pour(&*l.server, &*l.client, time)?);
            let _ = std::io::stdout().flush();
        }
        println!();
    }
    Ok(())
}

/// 一头灌、一头收，返回 MB/s。前十分之一的时间不算（窗口还在涨）。
fn pour(from: &dyn Connection, to: &dyn Connection, time: Duration) -> Res<f64> {
    let data = Bytes::from(noise(9, 100_000));
    let start = Instant::now();
    std::thread::scope(|sc| {
        sc.spawn(|| {
            while start.elapsed() < time {
                if from.try_send(Channel::Reliable(1), data.clone().into()).is_err() {
                    std::thread::sleep(Duration::from_micros(200));
                }
            }
        });
        let (mut bytes, mut begin) = (0, None);
        while start.elapsed() < time {
            let m = to.recv_timeout(Duration::from_millis(20)).map_err(|e| e.to_string())?;
            if start.elapsed() > time / 10 {
                begin.get_or_insert_with(Instant::now);
                bytes += m.map_or(0, |(_, m)| m.into_bytes().len());
            }
        }
        Ok(bytes as f64 / 1e6 / begin.ok_or("什么都没收到")?.elapsed().as_secs_f64())
    })
}
