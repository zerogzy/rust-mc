//! 联机总验收（openspec 变更 net-acceptance）：起一个专用服务器进程、两个客户端进程，QUIC 和 WebSocket 各走一遍，
//! 逐项核对。单人先走一遍同样的操作，证明检查本身是好的。
//!
//! `mods`（QUIC）、`mods-ws`（WebSocket）两轮三个进程都装着 `run/mods/` 里的 jar，别的几轮都不装。
//! 每一轮的每个进程都另外装上默认不装的枪和驯鹿（[`installed`]）。
//!
//! `lan` 一轮没有服务器进程：一个客户端把单人世界对局域网开放，另一个连进来。
//!
//! `quic-bad`、`ws-bad` 两轮中间隔着一个中继，有延迟、会丢包（[`BAD`]）。
//!
//! 用法：`net_acceptance [solo|lan|quic|ws|quic-bad|ws-bad|mods|mods-ws]`，不写就都走。旁边要有同一次编的 `server`、`client`：
//! `cargo build --release -p server -p client`。
//! CI 编的也行（`tools/ci/fetch-exe.ps1` 取下来）：编译时的源码目录本机没有，用环境变量 `RMC_GAME_DIR` 指着 worktree 的 `run`，
//! 客户端用它当游戏目录，模组 jar 也从那里复制。
//!
//! 还没做到的项写在 [`PENDING`] 里，标着由哪个变更补上：它们不过不算失败，过了反而算，提醒把那一行删掉。

use std::cell::Cell;
use std::collections::VecDeque;
use std::fmt::Display;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use net::netsim::{Conditions, TcpRelay, UdpRelay};
use serde_json::Value;

/// 还没做到的：哪一项、哪个变更补上。做完的那个变更删掉自己的行。
const PENDING: &[(&str, &str)] = &[];

/// 一步最多等多久。
const PATIENCE: Duration = Duration::from_secs(10);
/// 客户端开起来、服务器起来。
const START: Duration = Duration::from_secs(120);
/// 服务器进程突然没了，客户端多久以内要说：网络层闲 15 秒算断。
const LOST: Duration = Duration::from_secs(30);

type Check = Result<(), String>;

fn text(e: impl Display) -> String {
    e.to_string()
}

/// 一个子进程，标准输入写行、标准输出读行。丢掉时结束它。
struct Process {
    child: Child,
    input: ChildStdin,
    lines: Receiver<String>,
    /// 最后说的几行，出错时给人看。
    tail: Arc<Mutex<VecDeque<String>>>,
}

impl Process {
    fn start(mut command: Command) -> Result<Process, String> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{command:?} 起不来：{e}"))?;
        let input = child.stdin.take().expect("要了管道");
        let (tx, lines) = channel();
        let tail: Arc<Mutex<VecDeque<String>>> = Arc::default();
        let outs: [Box<dyn std::io::Read + Send>; 2] = [Box::new(child.stdout.take().expect("要了管道")), Box::new(child.stderr.take().expect("要了管道"))];
        for out in outs {
            let (tx, tail) = (tx.clone(), tail.clone());
            std::thread::spawn(move || {
                let mut out = BufReader::new(out);
                let mut line = Vec::new();
                while matches!(out.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    let s = String::from_utf8_lossy(&line).trim_end().to_string();
                    line.clear();
                    if !s.starts_with("@@") {
                        let mut tail = tail.lock().expect("没有线程会带着锁出错");
                        tail.push_back(s.clone());
                        if tail.len() > 15 {
                            tail.pop_front();
                        }
                    }
                    let _ = tx.send(s);
                }
            });
        }
        Ok(Process { child, input, lines, tail })
    }

    fn write(&mut self, line: &str) -> Check {
        writeln!(self.input, "{line}").and_then(|()| self.input.flush()).map_err(|e| format!("进程没了：{e}"))
    }

    /// 等到 `f` 认的一行。
    fn wait<T>(&self, limit: Duration, f: impl Fn(&str) -> Option<T>) -> Result<T, String> {
        let end = Instant::now() + limit;
        loop {
            match self.lines.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(l) => {
                    if let Some(v) = f(&l) {
                        return Ok(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => return Err(format!("{} 秒没有回音", limit.as_secs())),
                Err(RecvTimeoutError::Disconnected) => return Err("进程没了".into()),
            }
        }
    }

    fn print_tail(&self, who: &str) {
        println!("  {who} 最后说的：");
        for l in self.tail.lock().expect("没有线程会带着锁出错").iter() {
            println!("    {l}");
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 一轮里客户端怎么连服务器。
#[derive(Clone, Copy)]
struct Way {
    ws: bool,
    /// 装着 `run/mods/` 里的 Java 模组。
    mods: bool,
    /// 中间隔着坏线路。
    bad: bool,
}

impl Way {
    fn of(round: &str) -> Way {
        Way { ws: round.contains("ws"), mods: round.starts_with("mods"), bad: round.ends_with("-bad") }
    }
}

/// 坏线路，两个方向各是这样。
const BAD: Conditions = Conditions { delay: Duration::from_millis(50), jitter: Duration::from_millis(10), loss: 0.02, reorder: 0.0, bandwidth: None, seed: 27 };

/// 丢掉时停。
enum Relay {
    Udp(UdpRelay),
    Tcp(TcpRelay),
}

struct Server {
    process: Process,
    /// `quic://…` 或者 `ws://…`；坏线路的是中继的。
    address: String,
    _relay: Option<Relay>,
}

impl Server {
    /// `dir` 里已经有世界的接着用。`more` = 另加的配置，每行带换行。
    fn start(dir: &Path, way: Way, more: &str) -> Result<Server, String> {
        let Way { ws, mods, bad } = way;
        // 两样都开着，客户端走 `way` 那一样
        let config = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=0\nwhite-list=false\nonline-mode=false\nlevel-type=minecraft:flat\nview-distance=4\nspawn-protection=0\n";
        std::fs::write(dir.join("server.properties"), format!("{config}{more}")).map_err(text)?;
        let mut command = Command::new(beside("server")?);
        command.arg(dir).args(["--mods", &installed()]);
        let process = Process::start(command)?;
        let mark = if ws { "WebSocket 听 " } else { "QUIC 听 " };
        // 兼容桥装完说「装上 N 个」，在开端口之前
        let bridged = Cell::new(false);
        let port = process.wait(START, |l| {
            if l.starts_with("兼容桥：装上 ") && !l.contains("装上 0 个") {
                bridged.set(true);
            }
            let rest = l.split_once(mark)?.1;
            rest.split('，').next()?.rsplit(':').next()?.trim().parse::<u16>().ok()
        });
        let port = port.inspect_err(|_| process.print_tail("服务器"))?;
        if bridged.get() != mods {
            process.print_tail("服务器");
            return Err(format!("服务器{}装上 Java 模组", if mods { "没有" } else { "不该" }));
        }
        let mut at = SocketAddr::from(([127, 0, 0, 1], port));
        let relay = match (bad, ws) {
            (false, _) => None,
            (true, false) => Some(Relay::Udp(UdpRelay::start(at, BAD).map_err(text)?)),
            (true, true) => Some(Relay::Tcp(TcpRelay::start(at, BAD).map_err(text)?)),
        };
        match &relay {
            Some(Relay::Udp(r)) => at = r.addr(),
            Some(Relay::Tcp(r)) => at = r.addr(),
            None => {}
        }
        Ok(Server { process, address: format!("{}://{at}", if ws { "ws" } else { "quic" }), _relay: relay })
    }

    fn console(&mut self, line: &str) -> Check {
        self.process.write(line)
    }
}

/// `--mods` 写什么：默认装的，加上默认不装的枪和驯鹿：两项开枪的、骑乘的几项要用。它只装写上的，所以默认的也要写。
fn installed() -> String {
    let default = modload::selected(None).expect("默认的列表里没有错的 id");
    default.iter().map(|m| m.id).chain(["pointblank", "betteranimalsplus"]).collect::<Vec<_>>().join(",")
}

struct Client {
    process: Process,
    name: &'static str,
}

impl Client {
    /// `mods` = 装 `run/mods/` 里的 Java 模组。
    fn start(name: &'static str, mods: bool) -> Result<Client, String> {
        let mut command = Command::new(beside("client")?);
        command.args(["--mods", &installed()]);
        if !mods {
            command.arg("--no-java");
        }
        command.args(["--offscreen","--size", "640x360", "--view", "4", "--lod", "0", "--preset", "上次", "--ui-test"]);
        command.arg(format!("accept:{name}"));
        command.arg("--game-dir").arg(game_dir()?);
        Ok(Client { process: Process::start(command)?, name })
    }

    fn ask(&mut self, line: &str, limit: Duration) -> Result<Value, String> {
        self.process.write(line)?;
        self.answer(line, limit)
    }

    /// 等 `line` 的回答。
    fn answer(&mut self, line: &str, limit: Duration) -> Result<Value, String> {
        let answer = self.process.wait(limit, |l| l.strip_prefix("@@").map(str::to_string)).map_err(|e| format!("{} {line}：{e}", self.name))?;
        let v: Value = serde_json::from_str(&answer).map_err(text)?;
        match v["error"].as_str() {
            Some(e) => Err(format!("{} {line}：{e}", self.name)),
            None => Ok(v),
        }
    }

    fn act(&mut self, line: &str) -> Check {
        self.ask(line, PATIENCE).map(drop)
    }

    /// 等到现在的样子合要求。`at` 是要看的那一格。
    fn until(&mut self, what: &str, at: [i32; 3], limit: Duration, ok: impl Fn(&Value) -> bool) -> Check {
        let end = Instant::now() + limit;
        let line = format!("state {} {} {}", at[0], at[1], at[2]);
        loop {
            let v = self.ask(&line, limit)?;
            if ok(&v) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!("{} 没等到{what}，现在是 {v}", self.name));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// 反复做 `line`，做到现在的样子合要求，最多二十秒。
    fn repeat(&mut self, line: &str, what: &str, ok: impl Fn(&Value) -> bool) -> Check {
        let end = Instant::now() + 2 * PATIENCE;
        loop {
            self.act(line)?;
            let v = self.ask("state 0 0 0", PATIENCE)?;
            if ok(&v) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!("{} 一直做 {line}，没等到{what}，现在是 {v}", self.name));
            }
        }
    }

    fn sees_block(&mut self, at: [i32; 3], name: &str) -> Check {
        self.until(&format!(" {at:?} 变成 {name}"), at, PATIENCE, |v| v["block"] == name)
    }

    fn hears(&mut self, words: &str) -> Check {
        self.until(&format!("聊天栏里的「{words}」"), [0; 3], PATIENCE, |v| has(&v["said"], |l| l.contains(words)))
    }

    fn join(&mut self, address: &str) -> Check {
        self.act(&format!("join {address}"))?;
        self.until("连上", [0; 3], PATIENCE, |v| v["link"] == "joined")
    }

    /// 断开页开着，写着原因。`words` 是原因里要有的一段（字或者翻译键）。
    fn told_lost(&mut self, words: &[&str], limit: Duration) -> Check {
        self.until("断开页和原因", [0; 3], limit, |v| {
            let said = |k: &str| v[k].as_str().is_some_and(|r| !r.trim().is_empty() && words.iter().any(|w| r.contains(w)));
            v["page"] == "minecraft:menu/disconnected" && (said("reason") || said("reason_key"))
        })
    }

    /// 用命令站到 `pos`，换成 `mode`。
    fn stand(&mut self, pos: [f64; 3], mode: &str) -> Check {
        self.act(&format!("command tp {} {} {}", pos[0], pos[1], pos[2]))?;
        self.act(&format!("command gamemode {mode}"))?;
        self.until(&format!("站到 {pos:?}、{mode}"), [0; 3], PATIENCE, |v| near(&v["pos"], pos) && v["mode"] == mode)
    }

    fn hold(&mut self, slot: usize, item: &str) -> Check {
        self.act(&format!("command item replace entity @s hotbar.{slot} with {item}"))?;
        self.act(&format!("slot {slot}"))?;
        let name = item.split(' ').next().unwrap_or(item);
        self.until(&format!("手里的 {name}"), [0; 3], PATIENCE, |v| v["held"] == name)
    }

    /// 拿一把新枪，装上弹。
    fn load_gun(&mut self) -> Check {
        // 副手拿着东西换不了弹；单人的测试世界里拿着
        self.act("command item replace entity @s weapon.offhand with air")?;
        self.act("command give @s ammo556 64")?;
        self.act("command give @s ammo556 64")?;
        // 这一格可能还拿着上一项用剩的同一种枪：先等它没了，不然线路慢时看到的「拿着枪、有弹」是旧的，新的空枪后到
        self.act("slot 2")?;
        self.act("command item replace entity @s hotbar.2 with air")?;
        self.until("旧枪没了", [0; 3], PATIENCE, |v| v["held"].is_null())?;
        self.hold(2, "m249")?;
        // 刚拿出来、正在换的时候按键不算，所以按到做成为止
        self.repeat("press reload 5", "装上弹", |v| v["loaded"].as_u64().is_some_and(|n| n > 0))
    }

    fn click(&mut self, at: [f64; 3], key: &str) -> Check {
        self.act(&format!("look {} {} {}", at[0], at[1], at[2]))?;
        self.act(key)
    }

    fn sees_in_box(&mut self, item: Option<&str>) -> Check {
        self.until(&format!("开着的箱子里是 {item:?}"), [0; 3], PATIENCE, |v| v["box"].is_array() && item.is_none_or(|i| has(&v["box"], |l| l == i)))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.process.child.kill();
        let _ = self.process.child.wait();
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("rmc-test-client-{}", self.process.child.id())));
    }
}

fn has(list: &Value, f: impl Fn(&str) -> bool) -> bool {
    list.as_array().is_some_and(|l| l.iter().filter_map(Value::as_str).any(f))
}

fn near(v: &Value, to: [f64; 3]) -> bool {
    to.iter().enumerate().all(|(i, t)| v[i].as_f64().is_some_and(|x| (x - t).abs() < 0.6))
}

/// 和自己在一个文件夹里的程序。
fn beside(name: &str) -> Result<PathBuf, String> {
    let p = std::env::current_exe().map_err(text)?.with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if p.exists() { Ok(p) } else { Err(format!("没有 {}，先编出来", p.display())) }
}

/// 客户端的游戏目录：`RMC_GAME_DIR` 指的，没设就是编译时源码目录的 `run`（客户端默认也用它）。
fn game_dir() -> Result<PathBuf, String> {
    let (dir, from) = match std::env::var_os("RMC_GAME_DIR") {
        Some(d) => (std::path::absolute(d).map_err(text)?, "RMC_GAME_DIR 指的"),
        None => (Path::new(env!("CARGO_MANIFEST_DIR")).join("../../run"), "编译时的"),
    };
    if dir.is_dir() { Ok(dir) } else { Err(format!("没有{from}游戏目录 {}，用环境变量 RMC_GAME_DIR 指定", dir.display())) }
}

/// 临时目录，丢掉时删。
struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("临时目录 {} 没删掉：{e}", self.0.display());
        }
    }
}

/// 一轮里各项的结果。
struct Report {
    round: &'static str,
    /// 没料到的几项。
    wrong: u32,
}

impl Report {
    /// 记一项，返回过没过。
    fn note(&mut self, item: &str, started: Instant, r: Check) -> bool {
        // 单人的操作早就有了，没有等着做的
        let pending = PENDING.iter().find(|p| p.0 == item && self.round != "solo").map(|p| p.1);
        let (word, wrong) = match (&r, pending) {
            (Ok(()), None) => ("过".into(), false),
            (Ok(()), Some(change)) => (format!("过了，把 PENDING 里 {change} 这一行删掉"), true),
            (Err(e), None) => (format!("没过：{e}"), true),
            (Err(e), Some(change)) => (format!("还没做到，等 {change}（{e}）"), false),
        };
        println!("{} {item}：{word}  [{:.1} 秒]", self.round, started.elapsed().as_secs_f64());
        self.wrong += wrong as u32;
        r.is_ok()
    }
}

/// 脚下那层地面上面一格的高度。单人自测的世界是厚平地，专用服务器开的是超平坦。
const SOLO_FEET: i32 = 64;
const FLAT_FEET: i32 = -60;

/// 两个人（单人时是同一个人）站在一起做的几件事。`b` 是 None 时都由 `a` 做。
fn together(report: &mut Report, a: &mut Client, mut b: Option<&mut Client>, feet: i32) {
    let y = feet as f64;
    let (here, there) = ([0.5, y, 0.5], [0.5, y, 3.5]);

    let t = Instant::now();
    let r = a.act("chat 大家好").and_then(|()| a.hears("> 大家好")).and_then(|()| match &mut b {
        Some(b) => b.hears("> 大家好").and_then(|()| b.act("chat 你也好")).and_then(|()| a.hears("> 你也好")),
        None => Ok(()),
    });
    report.note("聊天", t, r);

    let t = Instant::now();
    let r = a.stand(here, "creative").and_then(|()| b.as_mut().map_or(Ok(()), |b| b.stand(there, "creative")));
    report.note("命令", t, r);

    if let Some(b) = &mut b {
        let t = Instant::now();
        let sees = |c: &mut Client, who: &str, at: [f64; 3]| {
            c.until(&format!("站在 {at:?} 的 {who}"), [0; 3], PATIENCE, |v| v["others"].as_array().is_some_and(|l| l.iter().any(|o| o["name"] == who && near(&o["pos"], at))))
        };
        let r = sees(a, b.name, there).and_then(|()| sees(b, a.name, here));
        report.note("互相看得见", t, r);
    }

    let t = Instant::now();
    let hole = [1, feet - 1, 1];
    let r = a.until("地面", hole, PATIENCE, |v| v["block"].is_string() && v["block"] != "air");
    let r = r.and_then(|()| a.click([1.5, y - 0.5, 1.5], "attack")).and_then(|()| a.sees_block(hole, "air"));
    let r = r.and_then(|()| b.as_mut().map_or(Ok(()), |b| b.sees_block(hole, "air")));
    report.note("挖", t, r);

    // 放的是另一个人
    let t = Instant::now();
    let spot = [2, feet, 2];
    let put = |c: &mut Client| c.hold(0, "stone").and_then(|()| c.click([2.5, y, 2.5], "use")).and_then(|()| c.sees_block(spot, "stone"));
    let r = match &mut b {
        Some(b) => put(b).and_then(|()| a.sees_block(spot, "stone")),
        None => put(a),
    };
    report.note("放", t, r);

    // 两个人同时开着
    let t = Instant::now();
    let chest = [1.5, y + 0.4, 2.5];
    let r = a.act(&format!("command setblock 1 {feet} 2 chest")).and_then(|()| a.sees_block([1, feet, 2], "chest"));
    let r = r.and_then(|()| a.hold(1, "diamond 3")).and_then(|()| a.click(chest, "use")).and_then(|()| a.sees_in_box(None));
    let r = r.and_then(|()| match &mut b {
        Some(b) => b.click(chest, "use").and_then(|()| b.sees_in_box(None)),
        None => Ok(()),
    });
    let r = r.and_then(|()| a.act("store 1")).and_then(|()| a.sees_in_box(Some("diamond")));
    let r = r.and_then(|()| b.as_mut().map_or(Ok(()), |b| b.sees_in_box(Some("diamond"))));
    report.note("同一个箱子", t, r);
    let _ = a.act("close");

    if let Some(b) = &mut b {
        let _ = b.act("close");
        let t = Instant::now();
        let mut hit = |a: &mut Client, b: &mut Client, at: [f64; 3]| {
            a.act("slot 8")?;
            a.click([at[0], at[1] + 1.0, at[2]], "attack")?;
            b.until("掉血", [0; 3], PATIENCE, |v| v["health"].as_f64().is_some_and(|h| h < 20.0))
        };
        let close = [0.5, y, 2.5];
        let r = a.stand(here, "survival").and_then(|()| b.stand(close, "survival"));
        let r = r.and_then(|()| hit(a, b, close)).and_then(|()| hit(b, a, here));
        report.note("互相打得到", t, r);

        // 后面要在野外待一阵，别让怪打死
        let _ = a.act("command gamerule spawn_mobs false").and_then(|()| a.act("command difficulty peaceful"));
        // 离前面挖的坑、放的箱子远一点
        let start = [10.5, y, 0.5];
        for (item, keys) in [("走路不被拉回", "forward"), ("边跑边跳不被拉回", "forward+sprint+jump")] {
            let t = Instant::now();
            let r = walk(a, b, start, keys);
            report.note(item, t, r);
        }

        let t = Instant::now();
        let r = cracks(a, b, [40, feet, 0]);
        report.note("别人挖的裂纹看得到", t, r);

        let t = Instant::now();
        let r = wall_map(a, b, [50, feet, 0]);
        report.note("墙上的地图两个人都看得到", t, r);
    }

    let t = Instant::now();
    let r = shoot(a, b.as_deref_mut(), [20.5, y, 0.5]);
    report.note("开枪打得到", t, r);

    if let Some(b) = b {
        let t = Instant::now();
        let r = duel(a, b, [30.5, y, 0.5]);
        report.note("拿枪互相打得到", t, r);
    }
}

/// 两个人隔六格站着，各拿一把装好弹的枪朝对方开，对方掉血。
fn duel(a: &mut Client, b: &mut Client, from: [f64; 3]) -> Check {
    let to = [from[0], from[1], from[2] + 6.0];
    for (c, at) in [(&mut *a, from), (&mut *b, to)] {
        c.stand(at, "survival")?;
        // 几发就打得死人，后一个人要活着开枪
        c.act("command effect give @s resistance 600 3")?;
        c.load_gun()?;
    }
    fire(a, b, to)?;
    fire(b, a, from)
}

/// `a` 朝站在 `at` 的 `b` 开枪，直到 `b` 掉血。
fn fire(a: &mut Client, b: &mut Client, at: [f64; 3]) -> Check {
    // 和平难度会回血，先等前面挨的打回满
    b.until("满血", [0; 3], 2 * PATIENCE, |v| v["health"].as_f64().is_some_and(|h| h >= 20.0))?;
    let end = Instant::now() + 2 * PATIENCE;
    loop {
        a.act(&format!("look {} {} {}", at[0], at[1] + 1.0, at[2]))?;
        a.act("press attack 4")?;
        let v = b.ask("state 0 0 0", PATIENCE)?;
        if v["health"].as_f64().is_some_and(|h| h < 20.0) {
            return Ok(());
        }
        if Instant::now() >= end {
            let own = a.ask("state 0 0 0", PATIENCE)?;
            return Err(format!("{} 开了二十秒枪，{} 没掉血，现在是 {v}；开枪的是 {own}", a.name, b.name));
        }
    }
}

/// `a` 从 `from` 往南按住 `keys` 走三秒：服务器一次都没有挪过他，走出去了，`b` 看到他停在同一处。
fn walk(a: &mut Client, b: &mut Client, from: [f64; 3], keys: &str) -> Check {
    a.stand(from, "survival")?;
    a.act(&format!("look {} {} {}", from[0], from[1] + 1.62, from[2] + 40.0))?;
    let before = a.ask(STATE, PATIENCE)?;
    a.act(&format!("press {keys} 60"))?;
    // 停稳，也等得到迟来的拉回
    std::thread::sleep(Duration::from_secs(1));
    let after = a.ask(STATE, PATIENCE)?;
    let at = |v: &Value| -> Option<[f64; 3]> { serde_json::from_value(v["pos"].clone()).ok() };
    let (Some(p), Some(q)) = (at(&before), at(&after)) else { return Err(format!("没有位置：{before} {after}")) };
    if q[2] - p[2] < 10.0 {
        return Err(format!("三秒只走了 {:.2} 格", q[2] - p[2]));
    }
    if before["teleport"] != after["teleport"] {
        return Err(format!("路上被服务器挪过：传送编号 {} → {}，走到 {q:?}", before["teleport"], after["teleport"]));
    }
    let name = a.name;
    b.until(&format!("停在 {q:?} 的 {name}"), [0; 3], PATIENCE, |v| {
        v["others"].as_array().is_some_and(|l| l.iter().any(|o| o["name"] == name && near(&o["pos"], q)))
    })
}

/// `a` 站在 `feet` 空手挖面前的石头，没挖完就松手：`b` 看到裂纹变大，松手以后没有了。
fn cracks(a: &mut Client, b: &mut Client, feet: [i32; 3]) -> Check {
    let [x, y, z] = feet;
    let at = [x, y + 1, z + 2];
    let center = |x: i32, y: i32, z: i32| [x as f64 + 0.5, y as f64, z as f64 + 0.5];
    a.stand(center(x, y, z), "survival")?;
    b.stand(center(x + 3, y, z), "survival")?;
    a.act("slot 8")?;
    a.act(&format!("command setblock {} {} {} stone", at[0], at[1], at[2]))?;
    a.sees_block(at, "stone")?;
    a.act(&format!("look {} {} {}", x as f64 + 0.5, y as f64 + 1.5, z as f64 + 2.5))?;
    let stage = |v: &Value| v["cracks"].as_array().and_then(|l| l.iter().find(|c| c[0] == serde_json::json!(at))?[1].as_u64());
    // 空手挖石头要 150 刻，按住 80 刻挖不完；按着的时候就要看到，不等它回话
    a.process.write("press attack 80")?;
    let seen = b.until("石头上的裂纹", at, PATIENCE, |v| stage(v).is_some_and(|s| s >= 3));
    a.process.wait(PATIENCE, |l| l.strip_prefix("@@").map(drop)).map_err(|e| format!("{} 按住左键：{e}", a.name))?;
    // 没看到的也先收走上面那句回话再报，不然后面的回话都错开一位
    seen?;
    b.until("裂纹没了、石头还在", at, PATIENCE, |v| stage(v).is_none() && v["block"] == "stone")
}

/// `a` 站在 `feet` 展开一张地图，画出地面以后挂到面前的墙上：没拿过它的 `b` 看到的和 `a` 一样，带着展示框的标记。
fn wall_map(a: &mut Client, b: &mut Client, feet: [i32; 3]) -> Check {
    let [x, y, z] = feet;
    let wall = [x, y + 1, z + 2];
    let face = [x as f64 + 0.5, y as f64 + 1.5, z as f64 + 2.0];
    a.stand([x as f64 + 0.5, y as f64, z as f64 + 0.5], "survival")?;
    b.stand([x as f64 + 3.5, y as f64, z as f64 + 0.5], "survival")?;
    a.act(&format!("command setblock {} {} {} stone", wall[0], wall[1], wall[2]))?;
    a.sees_block(wall, "stone")?;
    let map = |v: &Value, f: &dyn Fn(&Value) -> bool| v["maps"].as_array().is_some_and(|l| l.iter().any(f));
    a.hold(3, "map")?;
    a.act("use")?;
    a.until("手里展开的地图", [0; 3], PATIENCE, |v| v["held"] == "filled_map")?;
    a.until("画出地面的地图", [0; 3], PATIENCE, |v| map(v, &|m| m["painted"].as_u64().is_some_and(|n| n > 1000)))?;
    a.hold(4, "item_frame")?;
    a.click(face, "use")?;
    a.until("展示框挂上了", [0; 3], PATIENCE, |v| v["held"].is_null())?;
    // 手里先空，展示框后到；没到就点会点在墙上
    a.until("看得到展示框", [0; 3], PATIENCE, |v| v["hung"].as_array().is_some_and(|l| !l.is_empty()))?;
    a.act("slot 3")?;
    a.click(face, "use")?;
    a.until("地图放进了展示框", [0; 3], PATIENCE, |v| v["held"].is_null())?;
    let framed = |m: &Value| m["frames"] == 1;
    a.until("地图上展示框的标记", [0; 3], PATIENCE, |v| map(v, &framed))?;
    let v = a.ask("state 0 0 0", PATIENCE)?;
    let print = v["maps"].as_array().and_then(|l| l.iter().find(|m| framed(m))).map(|m| m["print"].clone()).ok_or("地图没了")?;
    b.until(&format!("墙上的地图 {print}"), [0; 3], PATIENCE, |v| map(v, &|m| framed(m) && m["print"] == print))
}

/// `a` 装好弹，朝六格外站着的牛开枪，直到两个人（单人时是他自己）都看不到活的牛。
fn shoot(a: &mut Client, mut b: Option<&mut Client>, from: [f64; 3]) -> Check {
    let [x, y, z] = from;
    a.stand(from, "survival")?;
    a.act("command kill @e[type=cow]")?;
    let cows = |n: usize| move |v: &Value| v["cows"].as_array().is_some_and(|l| l.len() == n);
    a.until("没有牛", [0; 3], PATIENCE, cows(0))?;
    a.act(&format!("command summon cow {x} {y} {}", z + 6.0))?;
    a.until("一头牛", [0; 3], PATIENCE, cows(1))?;
    if let Some(b) = &mut b {
        b.until("一头牛", [0; 3], PATIENCE, cows(1))?;
    }
    a.load_gun()?;
    // 牛挨了打会跑，每次对着它现在的位置
    let end = Instant::now() + 2 * PATIENCE;
    loop {
        let v = a.ask("state 0 0 0", PATIENCE)?;
        let Some(at) = v["cows"].get(0).and_then(|c| serde_json::from_value::<[f64; 3]>(c.clone()).ok()) else { break };
        if Instant::now() >= end {
            return Err(format!("开了二十秒枪，牛还活着，现在是 {v}"));
        }
        a.act(&format!("look {} {} {}", at[0], at[1] + 0.8, at[2]))?;
        a.act("press attack 4")?;
    }
    b.map_or(Ok(()), |b| b.until("牛没了", [0; 3], PATIENCE, cows(0)))
}

fn solo() -> Result<u32, String> {
    let mut report = Report { round: "solo", wrong: 0 };
    let mut a = Client::start("solo", false)?;
    a.until("进世界", [0; 3], START, |v| v["in_world"] == true)?;
    together(&mut report, &mut a, None, SOLO_FEET);
    if report.wrong > 0 {
        a.process.print_tail("单人客户端");
    }
    Ok(report.wrong)
}

/// 一个客户端开单人世界、对局域网开放，另一个连进来（openspec 变更 lan-guests）。
fn lan() -> Result<u32, String> {
    let mut report = Report { round: "lan", wrong: 0 };
    let (mut a, mut b) = (Client::start("solo", false)?, Client::start("Bob", false)?);
    // 单人没登录时用的名字
    a.name = "Player";
    a.until("进世界", [0; 3], START, |v| v["in_world"] == true).inspect_err(|_| a.process.print_tail(a.name))?;
    b.until("标题画面", [0; 3], START, |v| v["page"] == "minecraft:menu/title").inspect_err(|_| b.process.print_tail(b.name))?;

    let t = Instant::now();
    let mut address = String::new();
    let r = a.act("command publish true").and_then(|()| a.until("开放的端口", [0; 3], PATIENCE, |v| v["port"].is_u64()));
    let r = r.and_then(|()| a.ask("state 0 0 0", PATIENCE)).and_then(|v| {
        address = format!("quic://127.0.0.1:{}", v["port"]);
        b.join(&address)
    });
    let r = r.and_then(|()| a.hears("Bob"));
    if report.note("来客进来", t, r) {
        together(&mut report, &mut a, Some(&mut b), SOLO_FEET);

        let t = Instant::now();
        let hole = [-2, SOLO_FEET - 1, 1];
        // 前面互相打的时候拿着枪，左键是开枪，换成空手才挖得动；枪收好了才真的换过去
        let r = b.stand([0.5, SOLO_FEET as f64, 2.5], "creative").and_then(|()| b.act("slot 8"));
        let r = r.and_then(|()| b.until("空着手", [0; 3], PATIENCE, |v| v["held"].is_null())).and_then(|()| a.act("pause"));
        let r = r.and_then(|()| a.until("地面", hole, PATIENCE, |v| v["page"] == "minecraft:menu/pause" && v["block"].is_string() && v["block"] != "air"));
        let r = r.and_then(|()| b.click([-1.5, SOLO_FEET as f64 - 0.5, 1.5], "attack")).and_then(|()| a.sees_block(hole, "air"));
        let r = r.and_then(|()| a.act("resume"));
        report.note("房主开着菜单也不停", t, r);

        let t = Instant::now();
        let r = a.act("command kick Bob 验收踢人").and_then(|()| b.told_lost(&["验收踢人"], PATIENCE));
        report.note("断线有提示", t, r);
        let gone = |a: &mut Client| a.until("Bob 不在了", [0; 3], PATIENCE, |v| v["others"].as_array().is_some_and(Vec::is_empty));
        let t = Instant::now();
        let r = gone(&mut a);
        report.note("看到别人离开", t, r);
        let t = Instant::now();
        let r = b.act("leave").and_then(|()| b.join(&address)).and_then(|()| b.act("exit")).and_then(|()| gone(&mut a)).and_then(|()| b.join(&address));
        report.note("重新连上", t, r);
        let t = Instant::now();
        let r = a.act("exit").and_then(|()| b.told_lost(&["server_shutdown"], PATIENCE));
        report.note("房主关闭世界有提示", t, r);
    }
    if report.wrong > 0 {
        a.process.print_tail("房主");
        b.process.print_tail("Bob");
    }
    Ok(report.wrong)
}

/// 客户端用的 jar 和 Java 的位置，给服务器也放一份。
fn copy_mods(dir: &Path) -> Check {
    let run = game_dir()?;
    let copy = |from: PathBuf, to: PathBuf| std::fs::copy(&from, to).map(drop).map_err(|e| format!("复制 {}：{e}", from.display()));
    for d in ["mods", "run"] {
        std::fs::create_dir_all(dir.join(d)).map_err(text)?;
    }
    for f in std::fs::read_dir(run.join("mods")).map_err(|e| format!("读 run/mods：{e}"))? {
        let f = f.map_err(text)?;
        copy(f.path(), dir.join("mods").join(f.file_name()))?;
    }
    // 没有这个文件时靠环境变量找
    let java = run.join("java-home.txt");
    if java.exists() { copy(java, dir.join("run/java-home.txt")) } else { Ok(()) }
}

fn online(round:&'static str) -> Result<u32, String> {
    let way = Way::of(round);
    let mods = way.mods;
    let mut report = Report { round, wrong: 0 };
    let dir = Dir(std::env::temp_dir().join(format!("rmc-test-net-acceptance-{}-{round}", std::process::id())));
    std::fs::create_dir_all(&dir.0).map_err(text)?;
    if mods {
        copy_mods(&dir.0)?;
    }
    // 先开着，和服务器一起等
    let (mut a, mut b) = (Client::start("Alice", mods)?, Client::start("Bob", mods)?);
    let mut server = Server::start(&dir.0, way, "")?;
    // 人还没进来就关：开局刷出来的棕熊会咬死人，后面全跟着败
    server.console("gamerule spawn_mobs false")?;
    for c in [&mut a, &mut b] {
        c.until("标题画面", [0; 3], START, |v| v["page"] == "minecraft:menu/title").inspect_err(|_| c.process.print_tail(c.name))?;
    }

    let t = Instant::now();
    let address = server.address.clone();
    let r = a.join(&address).and_then(|()| b.join(&address));
    let joined = report.note("两个人都进来", t, r);
    if joined {
        server.console("op Alice")?;
        server.console("op Bob")?;
        together(&mut report, &mut a, Some(&mut b), FLAT_FEET);

        riding(&mut report, &mut a, &mut b, &address);

        if mods {
            let t = Instant::now();
            let r = trapdoor(&mut a, &mut b);
            report.note("放和用 Java 模组的方块", t, r);
        }

        let t = Instant::now();
        let r = server.console("kick Bob 验收踢人").and_then(|()| b.told_lost(&["验收踢人"], PATIENCE));
        report.note("断线有提示", t, r);
        let t = Instant::now();
        let r = a.hears("Bob");
        report.note("看到别人离开", t, r);
        let t = Instant::now();
        let r = b.act("leave").and_then(|()| b.join(&address));
        report.note("重新连上", t, r);

        let t = Instant::now();
        let r = transferred(&mut server, &mut b, way, round);
        report.note("换到另一个服务器", t, r);

        let t = Instant::now();
        let r = server.console("stop").and_then(|()| [&mut a, &mut b].into_iter().try_for_each(|c| c.told_lost(&["server_shutdown"], PATIENCE)));
        report.note("服务器关闭有提示", t, r);

        let t = Instant::now();
        // 同一个世界接着开，再突然没掉
        let r = exited(&mut server.process).and_then(|()| {
            drop(server);
            let again = Server::start(&dir.0, way, "")?;
            for c in [&mut a, &mut b] {
                c.act("leave")?;
                c.join(&again.address)?;
            }
            drop(again);
            [&mut a, &mut b].into_iter().try_for_each(|c| c.told_lost(&["disconnect."], LOST))
        });
        report.note("服务器突然没了有提示", t, r);
    } else {
        server.process.print_tail("服务器");
    }
    if report.wrong > 0 {
        a.process.print_tail("Alice");
        b.process.print_tail("Bob");
    }
    Ok(report.wrong)
}

const STATE: &str = "state 0 0 0";

fn place(v: &Value) -> Option<[f64; 3]> {
    serde_json::from_value(v.clone()).ok()
}

/// 画面里编号是 `id` 的驯鹿在哪。
fn deer_at(v: &Value, id: u64) -> Option<[f64; 3]> {
    v["deer"].as_array()?.iter().find(|d| d["id"] == id).and_then(|d| place(&d["pos"]))
}

fn deer_count(v: &Value) -> usize {
    v["deer"].as_array().map_or(0, Vec::len)
}

/// 画面里的 `name`。
fn other<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    v["others"].as_array()?.iter().find(|o| o["name"] == name)
}

/// 水平方向差多远。
fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

/// 骑乘的几项（openspec 变更 acceptance-ride）。没有原版的马，用骑法一样的驯鹿（模组 `betteranimalsplus`）。
fn riding(report: &mut Report, a: &mut Client, b: &mut Client, address: &str) {
    let y = FLAT_FEET as f64;
    let (one, two) = ([80.5, y, 0.5], [86.5, y, 0.5]);
    let (mut first, mut second) = (0, 0);

    let t = Instant::now();
    let r = saddle_up(a, b, one, true).map(|id| first = id);
    if !report.note("骑上坐骑，别人看得到", t, r) {
        return;
    }
    for (item, keys) in [("骑着走不被拉回", "forward"), ("骑着按疾跑不被拉回", "forward+sprint"), ("骑着边走边跳不被拉回", "jump")] {
        let t = Instant::now();
        let r = ride(a, b, first, keys);
        report.note(item, t, r);
    }
    let t = Instant::now();
    let r = get_off(a, b, first);
    report.note("下坐骑，别人看得到", t, r);

    let t = Instant::now();
    let r = saddle_up(a, b, one, true).map(|id| first = id).and_then(|()| saddle_up(b, a, two, false).map(|id| second = id));
    let r = r.and_then(|()| {
        let (mine, theirs) = (first, second);
        a.until("自己和 Bob 各骑一只", [0; 3], PATIENCE, |v| v["ride"] == mine && on_back(v, "Bob", theirs))?;
        b.until("自己和 Alice 各骑一只", [0; 3], PATIENCE, |v| v["ride"] == theirs && on_back(v, "Alice", mine))?;
        ride(b, a, theirs, "forward")
    });
    if !report.note("两个人都骑着", t, r) {
        return;
    }

    let t = Instant::now();
    let left = b.ask(STATE, PATIENCE).map(|v| place(&v["pos"]).unwrap_or_default());
    let r = b.act("exit").and_then(|()| a.until("Bob 和他的坐骑都没了，自己还骑着", [0; 3], PATIENCE, |v| {
        other(v, "Bob").is_none() && deer_at(v, second).is_none() && deer_count(v) == 1 && v["ride"] == first && deer_at(v, first).is_some()
    }));
    report.note("骑着断线，坐骑跟着走", t, r);

    let t = Instant::now();
    let r = b.join(address).and_then(|()| left).and_then(|left| {
        b.until("重进时骑在自己的坐骑背上", [0; 3], PATIENCE, |v| v["ride"].is_u64() && place(&v["pos"]).is_some_and(|p| apart(p, left) < 1.0) && deer_count(v) == 2 && on_back(v, "Alice", first))?;
        // 放回来的是新的编号
        let theirs = b.ask(STATE, PATIENCE)?["ride"].as_u64().ok_or("又下来了")?;
        a.until("Bob 骑着回来了", [0; 3], PATIENCE, |v| on_back(v, "Bob", theirs) && deer_count(v) == 2 && v["ride"] == first)?;
        ride(b, a, theirs, "forward")?;
        get_off(b, a, theirs)?;
        get_off(a, b, first)
    });
    report.note("重进时还骑着", t, r);
}

/// `v` 的画面里 `name` 正在编号 `id` 的驯鹿背上。
fn on_back(v: &Value, name: &str, id: u64) -> bool {
    let at = other(v, name).filter(|o| o["ride"] == id).and_then(|o| place(&o["pos"]));
    at.zip(deer_at(v, id)).is_some_and(|(p, d)| apart(p, d) < 0.05 && p[1] > d[1])
}

/// `a` 在 `at` 叫出一只驯鹿，空手右键骑上去，`b` 看到了。返回它的编号。`alone` = 先清掉附近原有的，`b` 也站过来。
fn saddle_up(a: &mut Client, b: &mut Client, at: [f64; 3], alone: bool) -> Result<u64, String> {
    a.act("slot 8")?;
    a.until("空着手", [0; 3], PATIENCE, |v| v["held"].is_null())?;
    if alone {
        // 趁还在旧的那只旁边清掉它：走远了看不见，分不清是没了还是没看到
        a.act("command kill @e[type=betteranimalsplus:reindeer]")?;
        a.until("没有驯鹿", [0; 3], PATIENCE, |v| deer_count(v) == 0)?;
        b.stand([at[0] - 6.0, at[1], at[2]], "survival")?;
    }
    a.stand(at, "survival")?;
    let before: Vec<u64> = a.ask(STATE, PATIENCE)?["deer"].as_array().into_iter().flatten().filter_map(|d| d["id"].as_u64()).collect();
    a.act(&format!("command summon betteranimalsplus:reindeer {} {} {}", at[0], at[1], at[2] + 2.0))?;
    let fresh = |v: &Value| v["deer"].as_array().into_iter().flatten().filter_map(|d| d["id"].as_u64()).find(|id| !before.contains(id));
    a.until("叫出来的驯鹿", [0; 3], PATIENCE, |v| fresh(v).is_some())?;
    // 它自己会走动，点空了就走过去再点
    let end = Instant::now() + 2 * PATIENCE;
    loop {
        let v = a.ask(STATE, PATIENCE)?;
        let id = fresh(&v).ok_or("驯鹿不见了")?;
        if v["ride"] == id {
            let name = a.name;
            b.until(&format!("{name} 在驯鹿 {id} 背上"), [0; 3], PATIENCE, |v| on_back(v, name, id))?;
            return Ok(id);
        }
        if Instant::now() >= end {
            return Err(format!("{} 点了二十秒也没骑上，现在是 {v}", a.name));
        }
        let d = deer_at(&v, id).ok_or("驯鹿不见了")?;
        if place(&v["pos"]).is_none_or(|p| apart(p, d) > 2.5) {
            a.act(&format!("command tp {} {} {}", d[0], d[1], d[2] - 2.0))?;
        }
        a.click([d[0], d[1] + 1.0, d[2]], "use")?;
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `a` 骑着 `id` 往南走三秒，`keys` 是 `jump` 时蓄力跳三次：服务器一次也没拉回。`b` 每次看都看到人在坐骑背上，
/// 看到它一路在动，最后停在同一处。`b` 没骑着时先跟过来，走出视距就看不到了。
fn ride(a: &mut Client, b: &mut Client, id: u64, keys: &str) -> Check {
    let before = a.ask(STATE, PATIENCE)?;
    let from = deer_at(&before, id).ok_or("自己的画面里没有坐骑")?;
    let p = place(&before["pos"]).ok_or("没有位置")?;
    if b.ask(STATE, PATIENCE)?["ride"].is_null() {
        let name = a.name;
        b.stand([from[0] - 6.0, from[1].round(), from[2]], "survival")?;
        b.until(&format!("{name} 在坐骑背上"), [0; 3], PATIENCE, |v| on_back(v, name, id))?;
    }
    a.act(&format!("look {} {} {}", p[0], p[1] + 1.62, p[2] + 40.0))?;
    let jump = keys == "jump";
    // 松开空格才跳
    let presses = if jump { ["press forward+jump 12", "press forward 16"].repeat(3).into_iter().map(String::from).collect() } else { vec![format!("press {keys} 60")] };
    let (name, mut seen, mut high) = (a.name, Vec::<[f64; 3]>::new(), 0.0f64);
    for press in presses {
        a.process.write(&press)?;
        // 按着的时候看 `b` 的画面。一次按多久是定的，20 刻一秒
        let ticks: u64 = press.rsplit(' ').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let end = Instant::now() + Duration::from_millis(ticks * 50);
        let mut watch = || -> Check {
            while Instant::now() < end {
                let v = b.ask(STATE, PATIENCE)?;
                if !on_back(&v, name, id) {
                    return Err(format!("路上 {} 看到 {name} 不在坐骑背上：{v}", b.name));
                }
                let d = deer_at(&v, id).ok_or("看不到坐骑")?;
                high = high.max(d[1] - from[1]);
                seen.push(d);
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(())
        };
        let watched = watch();
        // 没看到的也先收走这句回话再报，不然后面的回话都错开一位
        a.answer(&press, PATIENCE)?;
        watched?;
    }
    // 停稳，也等得到迟来的拉回
    std::thread::sleep(Duration::from_secs(1));
    let after = a.ask(STATE, PATIENCE)?;
    let to = deer_at(&after, id).ok_or("自己的画面里没有坐骑")?;
    if to[2] - from[2] < 5.0 {
        return Err(format!("只走了 {:.2} 格", to[2] - from[2]));
    }
    if before["pulls"] != after["pulls"] || before["teleport"] != after["teleport"] {
        return Err(format!("路上被拉回过：坐骑 {} → {}，人 {} → {}", before["pulls"], after["pulls"], before["teleport"], after["teleport"]));
    }
    if after["ride"] != id {
        return Err(format!("走着走着下来了：{after}"));
    }
    seen.dedup();
    if seen.len() < 5 {
        return Err(format!("{} 只看到坐骑在 {} 个地方", b.name, seen.len()));
    }
    if jump && high < 0.5 {
        return Err(format!("{} 看到坐骑最高只离地 {high:.2} 格", b.name));
    }
    b.until(&format!("{name} 和坐骑停在 {to:?}"), [0; 3], PATIENCE, |v| on_back(v, name, id) && v["deer"].as_array().is_some_and(|l| l.iter().any(|d| d["id"] == id && near(&d["pos"], to))))
}

/// `a` 按潜行下来，`b` 看到坐骑还在、背上没有人。
fn get_off(a: &mut Client, b: &mut Client, id: u64) -> Check {
    a.act("press sneak 5")?;
    a.until("下来了", [0; 3], PATIENCE, |v| v["ride"].is_null())?;
    let name = a.name;
    b.until(&format!("{name} 从 {id} 上下来"), [0; 3], PATIENCE, |v| other(v, name).is_some_and(|o| o["ride"].is_null()) && deer_at(v, id).is_some())
}

/// `a` 放一个走兼容桥的活板门，`b` 空手打开它。
fn trapdoor(a: &mut Client, b: &mut Client) -> Check {
    const NAME: &str = "mcwtrpdoors:oak_barn_trapdoor";
    let (y, at) = (FLAT_FEET as f64, [32, FLAT_FEET, 2]);
    // 前面对着打的时候拿着枪：剩下的几发会把站好的人打退，枪没收好时右键也不是点方块。都收好了再站过去
    for c in [&mut *b, &mut *a] {
        c.act("slot 8")?;
        c.until("空着手", [0; 3], PATIENCE, |v| v["held"].is_null())?;
    }
    a.stand([30.5, y, 0.5], "creative")?;
    b.stand([32.5, y, 4.5], "creative")?;
    a.hold(3, NAME)?;
    // 点地面那一格的顶
    a.click([32.5, y, 2.5], "use")?;
    a.sees_block(at, NAME)?;
    b.sees_block(at, NAME)?;
    // 关着的贴着地
    b.click([32.5, y + 0.1, 2.5], "use")?;
    for c in [b, a] {
        c.until("活板门开着", at, PATIENCE, |v| v["block"] == NAME && v["open"] == "true")?;
    }
    Ok(())
}

/// `one` 把 `b` 转到一个收人的服务器，那边再把他转回来，`one` 不收；最后他自己连回来（openspec 变更 server-transfer）。
fn transferred(one: &mut Server, b: &mut Client, way: Way, round: &str) -> Check {
    let dir = Dir(std::env::temp_dir().join(format!("rmc-test-net-acceptance-{}-{round}-two", std::process::id())));
    std::fs::create_dir_all(&dir.0).map_err(text)?;
    if way.mods {
        copy_mods(&dir.0)?;
    }
    let mut two = Server::start(&dir.0, way, "accepts-transfers=true\n")?;
    let host_port = |s: &Server| s.address.rsplit('/').next().unwrap_or_default().replace(':', " ");
    one.console(&format!("transfer {} Bob", host_port(&two)))?;
    two.process.wait(PATIENCE, |l| l.contains("Bob加入了游戏").then_some(())).map_err(|e| format!("Bob 没进第二个服务器：{e}"))?;
    b.until("进了第二个服务器", [0; 3], PATIENCE, |v| v["link"] == "joined" && v["others"].as_array().is_some_and(Vec::is_empty))?;
    two.console(&format!("transfer {} Bob", host_port(one)))?;
    b.told_lost(&["transfers_disabled"], PATIENCE)?;
    b.act("leave")?;
    b.join(&one.address)
}

/// 等它自己退出，退出码是 0。
fn exited(p: &mut Process) -> Check {
    let end = Instant::now() + PATIENCE;
    loop {
        match p.child.try_wait().map_err(text)? {
            Some(s) if s.success() => return Ok(()),
            Some(s) => return Err(format!("服务器退出得不对：{s}")),
            None if Instant::now() >= end => return Err("服务器一直不退出".into()),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let rounds: Vec<&'static str> = match (args.next().as_deref(), args.next()) {
        (None, _) => vec!["solo", "lan", "quic", "ws", "quic-bad", "ws-bad", "mods", "mods-ws"],
        (Some("quic-bad"), None) => vec!["quic-bad"],
        (Some("ws-bad"), None) => vec!["ws-bad"],
        (Some("solo"), None) => vec!["solo"],
        (Some("lan"), None) => vec!["lan"],
        (Some("quic"), None) => vec!["quic"],
        (Some("mods"), None) => vec!["mods"],
        (Some("mods-ws"), None) => vec!["mods-ws"],
        (Some("ws"), None) => vec!["ws"],
        _ => {
            eprintln!("用法：net_acceptance [solo|lan|quic|ws|quic-bad|ws-bad|mods|mods-ws]");
            return ExitCode::from(2);
        }
    };
    let start = Instant::now();
    let mut wrong = 0;
    for r in rounds {
        let result = match r {
            "solo" => solo(),
            "lan" => lan(),
            _ => online(r),
        };
        wrong += match result {
            Ok(n) => n,
            Err(e) => {
                println!("{r} 走不下去：{e}");
                1
            }
        };
    }
    println!("总验收做完，{:.0} 秒，不对的 {wrong} 处", start.elapsed().as_secs_f64());
    if wrong == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
