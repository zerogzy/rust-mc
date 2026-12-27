//! net-transport 的场景测试：需求「在外面设好的线路上压测」（openspec 变更 net-linux-bench）。跑的是 `net_bench` 程序本身。
//!
//! 场景「走系统的网络栈」
//! - `wire_uses_the_system_stack`：照场景的命令，再加 `--bind 127.0.0.2` 跑一遍
//! - `wire_skips_the_built_in_relay`：带 `--wire` 时真的没有经过自带的坏网络
//! - `throughput_over_a_wire`：吞吐那一项也能这样跑
//!
//! 场景「写错种类」：`unknown_kind_is_an_error`
//!
//! 场景「Linux 上的用量」：`server_reports_cpu_and_memory`。`load` 要跑 100、500 个机器人，太重；这里只起它用的那个
//! 服务端子进程，照它的问法要用量。Windows 上走同一条测试。
//!
//! 只用回环地址，端口由系统分配。每个子进程都有时限，到点按自己的句柄结束。

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 一个子进程最多跑多久。只是防止卡死，不是性能要求。
const LIMIT: Duration = Duration::from_secs(60);

/// 测试没走完也要把子进程结束掉。
struct Running(Child);

impl Running {
    fn start(args: &[&str], stdin: Stdio) -> Running {
        let mut c = Command::new(env!("CARGO_BIN_EXE_net_bench"));
        c.args(args).stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
        Running(c.spawn().expect("起 net_bench"))
    }

    /// 等它自己退出，返回退出码；到点了结束它，返回 None。
    fn wait(&mut self) -> Option<i32> {
        let end = Instant::now() + LIMIT;
        while Instant::now() < end {
            if let Some(s) = self.0.try_wait().expect("问子进程的状态") {
                return Some(s.code().expect("不是被信号结束的"));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.stop();
        None
    }

    fn stop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 一边跑一边读完，管道满了子进程也不会卡住。
fn read_all(mut from: impl Read + Send + 'static) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        from.read_to_string(&mut s).expect("输出是 UTF-8");
        s
    })
}

struct Done {
    code: i32,
    out: String,
    err: String,
}

fn run(args: &[&str]) -> Done {
    let mut p = Running::start(args, Stdio::null());
    let out = read_all(p.0.stdout.take().unwrap());
    let err = read_all(p.0.stderr.take().unwrap());
    let code = p.wait();
    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    let code = code.unwrap_or_else(|| panic!("net_bench {args:?} 跑了 {LIMIT:?} 还没完\n{out}\n{err}"));
    Done { code, out, err }
}

/// 表格里的数据行（表头和分隔线不算），每行按格子拆开。
fn rows(out: &str) -> Vec<Vec<String>> {
    let table = out.lines().skip_while(|l| !l.starts_with("|---")).skip(1);
    table.filter(|l| l.starts_with('|')).map(cells).collect()
}

fn cells(line: &str) -> Vec<String> {
    line.trim().trim_matches('|').split('|').map(|c| c.trim().to_owned()).collect()
}

/// 「中位数 / p99」，毫秒；一条也没收到时不是数字，这里就失败。
fn latencies(cell: &str) -> (f64, f64) {
    let (a, b) = cell.split_once(" / ").unwrap_or_else(|| panic!("不是「中位数 / p99」：{cell}"));
    (a.parse().unwrap(), b.parse().unwrap())
}

/// 跑一次延迟，要成功、只有一行「直连」的 WebSocket。返回可靠消息的延迟。
fn one_ws_row(args: &[&str]) -> (f64, f64) {
    let r = run(args);
    assert_eq!(r.code, 0, "{args:?}\n{}\n{}", r.out, r.err);
    let rows = rows(&r.out);
    assert_eq!(rows.len(), 1, "{args:?} 应当只有一行：\n{}", r.out);
    assert_eq!(rows[0][0], "直连", "线路：\n{}", r.out);
    assert!(rows[0][1].contains("WebSocket"), "协议：\n{}", r.out);
    // 可靠消息少收一条它就报错、退出码不是 0，上面查过了；这一格有数字说明真的收到过
    let (mid, high) = latencies(&rows[0][2]);
    assert!(mid >= 0.0 && mid <= high, "{}", r.out);
    (mid, high)
}

// net-transport / 在外面设好的线路上压测 / 走系统的网络栈
#[test]
fn wire_uses_the_system_stack() {
    let spec = ["latency", "--wire", "直连", "--kind", "ws", "--conns", "1", "--seconds", "1"];
    one_ws_row(&spec);
    // 整个 127.0.0.0/8 都是回环，只有 Windows 和 Linux 是这样；别的系统默认只有 127.0.0.1
    if cfg!(any(windows, target_os = "linux")) {
        one_ws_row(&[&spec[..], &["--bind", "127.0.0.2"]].concat());
    }
}

// net-transport / 在外面设好的线路上压测 / 走系统的网络栈（不经自带的坏网络）
#[test]
fn wire_skips_the_built_in_relay() {
    // 自带的坏网络会让单程至少 2000 毫秒，差得远，机器忙也不会认错
    let args = ["latency", "--wire", "直连", "--kind", "ws", "--conns", "1", "--seconds", "1", "--rtt", "4000"];
    let (mid, _) = one_ws_row(&args);
    assert!(mid < 2000.0, "单程中位数 {mid} 毫秒，像是经过了自带的坏网络");
}

// net-transport / 在外面设好的线路上压测：「延迟和吞吐两项」，只跑一种协议
#[test]
fn throughput_over_a_wire() {
    let r = run(&["throughput", "--wire", "直连", "--kind", "ws", "--seconds", "1"]);
    assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
    let rows: Vec<_> = r.out.lines().filter(|l| l.starts_with('|')).map(cells).collect();
    assert_eq!(rows.len(), 1, "应当只有一行：\n{}", r.out);
    assert_eq!(rows[0].len(), 3, "线路、协议、MB/s（tools/bench/net-linux.sh 取第三格）：\n{}", r.out);
    assert_eq!(rows[0][0], "直连");
    assert!(rows[0][1].contains("WebSocket"), "{}", r.out);
    assert!(rows[0][2].parse::<f64>().unwrap() > 0.0, "{}", r.out);
}

// net-transport / 在外面设好的线路上压测 / 写错种类
#[test]
fn unknown_kind_is_an_error() {
    for cmd in ["latency", "throughput"] {
        let r = run(&[cmd, "--kind", "reno"]);
        assert_ne!(r.code, 0, "{cmd}\n{}\n{}", r.out, r.err);
        // 后面跟着的用法里没有 reno
        let said = r.err.lines().any(|l| l.contains("不认识") && l.contains("reno"));
        assert!(said, "{cmd} 要说明不认识 reno：\n{}", r.err);
        assert!(rows(&r.out).is_empty(), "{cmd} 不应当量出东西：\n{}", r.out);
    }
}

/// `load` 用的服务端子进程：标准输入来一行就报一次用量。
#[cfg(any(windows, target_os = "linux"))]
struct Server {
    // 先关标准输入，再结束进程
    input: Option<ChildStdin>,
    lines: Receiver<String>,
    process: Running,
}

#[cfg(any(windows, target_os = "linux"))]
impl Server {
    fn start() -> Server {
        let args = ["echo", "--child", "1", "--quic", "127.0.0.1:0", "--ws", "127.0.0.1:0"];
        let mut process = Running::start(&args, Stdio::piped());
        let out = process.0.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    return;
                }
            }
        });
        Server { input: process.0.stdin.take(), lines, process }
    }

    fn line(&self) -> String {
        self.lines.recv_timeout(LIMIT).expect("等服务端子进程报一行")
    }

    /// （CPU 秒数，内存字节数）
    fn usage(&mut self) -> (f64, u64) {
        writeln!(self.input.as_mut().unwrap()).unwrap();
        let l = self.line();
        let f: Vec<&str> = l.split(' ').collect();
        assert_eq!(f.len(), 3, "CPU、内存、连接数：{l}");
        (f[0].parse().unwrap(), f[1].parse().unwrap())
    }
}

// net-transport / 在外面设好的线路上压测 / Linux 上的用量
#[cfg(any(windows, target_os = "linux"))]
#[test]
fn server_reports_cpu_and_memory() {
    let start = Instant::now();
    let mut s = Server::start();
    let banner = [s.line(), s.line(), s.line()];
    let addr = banner.iter().find(|l| l.starts_with("ws://")).unwrap_or_else(|| panic!("没有报地址：{banner:?}"));

    let (idle, _) = s.usage();
    // CPU 按 1/100 秒（Windows 上 1/64 秒）一跳，给它活干，直到看得出来
    let (cpu, memory) = loop {
        let r = run(&["bots", "--addr", addr, "--count", "20", "--seconds", "1"]);
        assert_eq!(r.code, 0, "{}\n{}", r.out, r.err);
        let (cpu, memory) = s.usage();
        if cpu > idle {
            break (cpu, memory);
        }
        assert!(start.elapsed() < LIMIT, "一直有机器人在发，CPU 还是 {cpu} 秒");
    };
    // 单位对不对：CPU 不会比「过去的时间 × 处理器个数」多，内存有几 MB
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let most = start.elapsed().as_secs_f64() * cores as f64 + 0.1;
    assert!(cpu > 0.0 && cpu <= most, "CPU {cpu} 秒，最多 {most}");
    assert!((1_000_000..4_000_000_000).contains(&memory), "内存 {memory} 字节");

    // 关了标准输入它自己退出
    drop(s.input.take());
    assert_eq!(s.process.wait(), Some(0));
}
