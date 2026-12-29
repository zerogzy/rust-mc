//! 联机总验收（openspec 变更 net-acceptance）：起一个专用服务器进程、两个客户端进程，QUIC 和 WebSocket 各走一遍，
//! 逐项核对。单人先走一遍同样的操作，证明检查本身是好的。
//!
//! `mods`（QUIC）、`mods-ws`（WebSocket）两轮三个进程都装着 `run/mods/` 里的 jar，别的几轮都不装。
//! 每一轮的每个进程都另外装上默认不装的枪和驯鹿（[`installed`]）。
//!
//! `lan` 一轮没有服务器进程：一个客户端把单人世界对局域网开放，另一个连进来。
//!
//! `account` 一轮的服务器带着账号服务器、要验证账号，账号用命令行传给客户端（[`account`]）。
//!
//! `quic-bad`、`ws-bad` 两轮中间隔着一个中继，有延迟、会丢包（[`BAD`]）。
//!
//! 用法：`net_acceptance [solo|lan|account|quic|ws|quic-bad|ws-bad|mods|mods-ws]`，不写就都走。旁边要有同一次编的 `server`、`client`：
//! `cargo build --release -p server -p client`。
//! CI 编的也行（`tools/ci/fetch-exe.ps1` 取下来）：编译时的源码目录本机没有，用环境变量 `RMC_GAME_DIR` 指着 worktree 的 `run`，
//! 客户端用它当游戏目录，模组 jar 也从那里复制。
//!
//! `net_acceptance long|long-ws [分钟]`：三个人待二十分钟以上（[`long`]），要点名才跑。
//!
//! 还没做到的项写在 [`PENDING`] 里，标着由哪个变更补上：它们不过不算失败，过了反而算，提醒把那一行删掉。

use std::cell::Cell;
use std::fmt::Display;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use account::{Api, Secret};
use net::netsim::{Conditions, TcpRelay, UdpRelay};
use protocol::Uuid;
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
    /// 说过的，不算 `@@` 的回答；出错时给人看最后几行。
    said: Arc<Mutex<Vec<String>>>,
}

impl Process {
    fn start(mut command: Command) -> Result<Process, String> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{command:?} 起不来：{e}"))?;
        let input = child.stdin.take().expect("要了管道");
        let (tx, lines) = channel();
        let said: Arc<Mutex<Vec<String>>> = Arc::default();
        let outs: [Box<dyn std::io::Read + Send>; 2] = [Box::new(child.stdout.take().expect("要了管道")), Box::new(child.stderr.take().expect("要了管道"))];
        for out in outs {
            let (tx, said) = (tx.clone(), said.clone());
            std::thread::spawn(move || {
                let mut out = BufReader::new(out);
                let mut line = Vec::new();
                while matches!(out.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    let s = String::from_utf8_lossy(&line).trim_end().to_string();
                    line.clear();
                    if !s.starts_with("@@") {
                        said.lock().expect("没有线程会带着锁出错").push(s.clone());
                    }
                    let _ = tx.send(s);
                }
            });
        }
        Ok(Process { child, input, lines, said })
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
        let said = self.said.lock().expect("没有线程会带着锁出错");
        for l in &said[said.len().saturating_sub(15)..] {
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
    /// 带着的账号服务器的网址。
    accounts: Option<String>,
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
        // 开端口之前说的
        let said = process.said.lock().expect("没有线程会带着锁出错").clone();
        let accounts = said.iter().find_map(|l| Some(l.split_once("带着账号服务器，网页在 ")?.1.trim().to_string()));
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
        Ok(Server { process, address: format!("{}://{at}", if ws { "ws" } else { "quic" }), accounts, _relay: relay })
    }

    fn console(&mut self, line: &str) -> Check {
        self.process.write(line)
    }
}

/// `--mods` 写什么（模组都默认不装）：照 jar 移植的，加上枪和驯鹿：两项开枪的、骑乘的几项要用。
fn installed() -> String {
    [modload::PORTS, &["pointblank", "betteranimalsplus"]].concat().join(",")
}

struct Client {
    process: Process,
    name: &'static str,
}

impl Client {
    /// `mods` = 装 `run/mods/` 里的 Java 模组。
    fn start(name: &'static str, mods: bool) -> Result<Client, String> {
        Client::launch(name, mods, &game_dir()?, &[])
    }

    /// `game` = 游戏目录，`more` = 另加的参数。
    fn launch(name: &'static str, mods: bool, game: &Path, more: &[String]) -> Result<Client, String> {
        let mut command = Command::new(beside("client")?);
        command.args(["--mods", &installed()]);
        if !mods {
            command.arg("--no-java");
        }
        command.args(["--offscreen","--size", "640x360", "--view", "4", "--lod", "0", "--preset", "上次", "--ui-test"]);
        command.arg(format!("accept:{name}"));
        command.arg("--game-dir").arg(game).args(more);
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
        self.act("command give @s pointblank:ammo556 64")?;
        self.act("command give @s pointblank:ammo556 64")?;
        // 这一格可能还拿着上一项用剩的同一种枪：先等它没了，不然线路慢时看到的「拿着枪、有弹」是旧的，新的空枪后到
        self.act("slot 2")?;
        self.act("command item replace entity @s hotbar.2 with air")?;
        self.until("旧枪没了", [0; 3], PATIENCE, |v| v["held"].is_null())?;
        self.hold(2, "pointblank:m249")?;
        // 刚拿出来、正在换的时候按键不算，所以按到做成为止
        self.repeat("tap key.pointblack.reload", "装上弹", |v| v["components"].as_str().is_some_and(|c| c.contains("|:")))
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

// ---------------- 启动器传来的账号（openspec 变更 launcher-account） ----------------

/// 以前的客户端留下的账号文件：谁的都不是，也不该有人动它。
const OLD_ACCOUNT: &str = r#"{"server":"http://127.0.0.1:9/","accessToken":"rmc-test-old","username":"old@example.com"}"#;

/// 游戏目录里只有预设和以前留下的 `account.json`。
fn old_game_dir(dir: &Path) -> Check {
    std::fs::create_dir_all(dir.join("presets")).map_err(text)?;
    let preset = Path::new("presets").join("上次.json");
    std::fs::copy(game_dir()?.join(&preset), dir.join(&preset)).map_err(|e| format!("复制预设：{e}"))?;
    std::fs::write(dir.join("account.json"), OLD_ACCOUNT).map_err(text)
}

/// 服务器带着账号服务器、要验证账号，两个人里一个是中文名字。扮启动器登录，把账号用命令行传给客户端。
fn account() -> Result<u32, String> {
    let mut report = Report { round: "account", wrong: 0 };
    let dir = Dir(std::env::temp_dir().join(format!("rmc-test-net-acceptance-{}-account", std::process::id())));
    let (home, game) = (dir.0.join("server"), dir.0.join("game"));
    std::fs::create_dir_all(home.join("accounts")).map_err(text)?;
    // 默认听固定的 8180，会和别的程序撞
    std::fs::write(home.join("accounts/config.json"), r#"{"bind": "127.0.0.1:0"}"#).map_err(text)?;
    old_game_dir(&game)?;
    let mut server = Server::start(&home, Way::of("account"), "online-mode=true\nrmc-account-server=embedded\n")?;
    let site = server.accounts.clone().ok_or("服务器没说账号服务器的网址")?;
    let api = Api::discover(&site).map_err(|e| format!("账号服务器连不上：{e}"))?.0;
    // 默认照名字算，和离线身份一样，看不出是哪来的
    server.console("account option ygg_uuid_algorithm v4")?;
    let mut sign_up = |mail: &str, name: &str| -> Result<(Uuid, String, Secret), String> {
        server.console(&format!("account register {mail} {name}"))?;
        let password = server.process.wait(PATIENCE, |l| l.split_once("密码：").map(|p| Secret::new(p.1.trim())))?;
        let session = api.authenticate(mail, &password, None).map_err(|e| format!("{name} 登录不了：{e}"))?;
        let role = session.selected.ok_or_else(|| format!("{name} 没有选好角色"))?;
        let token = session.access_token.expose().to_string();
        Ok((role.id, token, password))
    };
    let (alice, alice_token, _) = sign_up("alice@example.com", "Alice")?;
    let (dave, dave_token, dave_password) = sign_up("dave@example.com", "小明")?;
    if alice == Uuid::offline_player("Alice") {
        return Err("Alice 的 UUID 是照名字算的，分不出是不是账号的".into());
    }

    // 视图里报的名字故意和账号的不一样：有账号时以账号的为准
    let launch = |view: &'static str, account: Option<(&str, Uuid, &str)>| {
        let more = account.map(|(name, id, token)| {
            ["--username", name, "--uuid", &id.to_string(), "--accessToken", token, "--yggdrasilRoot", api.root()].map(str::to_string).to_vec()
        });
        Client::launch(view, false, &game, &more.unwrap_or_default())
    };
    let mut a = launch("ViewA", Some(("Alice", alice, &alice_token)))?;
    let mut b = launch("ViewB", Some(("小明", dave, &dave_token)))?;
    let mut c = launch("Carol", None)?;
    for p in [&mut a, &mut b, &mut c] {
        p.until("标题画面", [0; 3], START, |v| v["page"] == "minecraft:menu/title").inspect_err(|_| p.process.print_tail(p.name))?;
    }

    let address = server.address.clone();
    let t = Instant::now();
    let r = a.join(&address).and_then(|()| b.join(&address)).and_then(|()| {
        server.console("list uuids")?;
        let both = [("Alice", alice), ("小明", dave)].map(|(name, id)| (name, id.to_string()));
        server.process.wait(PATIENCE, |l| both.iter().all(|(name, id)| l.contains(name) && l.contains(id)).then_some(())).map_err(|e| format!("在线名单不对：{e}"))
    });
    report.note("两个有账号的都进来，名字和 UUID 是账号的", t, r);

    let turned_away = |p: &mut Client, address: &str, why: &str| {
        p.act(&format!("join {address}"))?;
        p.told_lost(&[why], PATIENCE)
    };
    let t = Instant::now();
    let r = turned_away(&mut c, &address, "disconnect.loginFailedInfo");
    report.note("没有账号的进不来", t, r);

    // 房主有账号，对局域网开放：来客也要有
    let t = Instant::now();
    let mut h = launch("solo", Some(("Alice", alice, &alice_token)))?;
    h.until("进世界", [0; 3], START, |v| v["in_world"] == true).inspect_err(|_| h.process.print_tail("房主"))?;
    let r = h.act("command publish true").and_then(|()| h.until("开放的端口", [0; 3], PATIENCE, |v| v["port"].is_u64()));
    let r = r.and_then(|()| h.ask("state 0 0 0", PATIENCE)).and_then(|v| {
        let lan = format!("quic://127.0.0.1:{}", v["port"]);
        c.act("leave")?;
        turned_away(&mut c, &lan, "disconnect.loginFailedInfo")?;
        b.act("exit")?;
        b.join(&lan)?;
        h.hears("小明")
    });
    let r = r.and_then(|()| h.act("command list uuids")).and_then(|()| [alice, dave].into_iter().try_for_each(|id| h.hears(&id.to_string())));
    let r = r.and_then(|()| h.act("exit")).and_then(|()| b.told_lost(&["server_shutdown"], PATIENCE));
    if !report.note("对局域网开放时来客也要有账号", t, r) {
        h.process.print_tail("房主");
    }
    drop(h);

    let t = Instant::now();
    // 换个地方全部退出，小明手里的令牌就失效了
    let r = b.act("leave").and_then(|()| api.signout("dave@example.com", &dave_password).map_err(text));
    let r = r.and_then(|()| turned_away(&mut b, &address, "disconnect.loginFailedInfo.invalidSession"));
    report.note("令牌失效的进不来", t, r);

    let t = Instant::now();
    let now = std::fs::read_to_string(game.join("account.json")).map_err(text);
    let r = now.and_then(|s| if s == OLD_ACCOUNT { Ok(()) } else { Err("内容变了".into()) });
    report.note("以前的 account.json 没动", t, r);

    let t = Instant::now();
    let printed = |p: &Client, token: &str| p.process.said.lock().expect("没有线程会带着锁出错").iter().any(|l| l.contains(token));
    let leaked = printed(&a, &alice_token) || printed(&b, &dave_token);
    report.note("客户端没有打印令牌", t, if leaked { Err("输出里有令牌".into()) } else { Ok(()) });

    if report.wrong > 0 {
        server.process.print_tail("服务器");
        for p in [&a, &b, &c] {
            p.process.print_tail(p.name);
        }
    }
    Ok(report.wrong)
}

// ---------------- 长时间在线（openspec 变更 net-acceptance-long） ----------------

/// 至少在线多少分钟才算验收。
const LONG: u64 = 20;
/// 三个人各站在哪。
const SPOTS: [[f64; 3]; 3] = [[0.5, FLAT_FEET as f64, 0.5], [0.5, FLAT_FEET as f64, 3.5], [4.5, FLAT_FEET as f64, 0.5]];
/// 三个人够得到的一格，和一个箱子。
const BUILD: [i32; 3] = [2, FLAT_FEET, 2];
const CHEST: [i32; 3] = [-2, FLAT_FEET, 2];
/// 走远的人不在时改的一格。
const LEFT: [i32; 3] = [3, FLAT_FEET, 3];
/// 一直关在笼子里的牛，和放动物、掉东西的地方。
const COW: [f64; 3] = [-9.5, FLAT_FEET as f64, 10.5];
const PASTURE: [i32; 3] = [16, FLAT_FEET, 10];
/// 走到这么远：视距 4 个区块以外再多 300 格还有余。
const FAR: f64 = 400.0;
/// 离这么近的实体才比：再远的刚好在跟踪距离边上。
const CLOSE: f64 = 24.0;
/// 画面比服务器晚几刻，动物又在走：差这么多以内算同一个。
const SLACK: f64 = 2.5;
/// 一个客户端手里最多几列区块、几个实体。视距 4 是 9×9 列，边上留的和卸得慢的算进去也到不了这么多。
const MAX_COLUMNS: u64 = 200;
const MAX_ENTITIES: usize = 120;
/// 服务器的内存，后半段最多涨这么多。
const MAX_GROWTH: f64 = 64.0;

/// 反复做的一项：做了几次、没过几次、头一次没过是什么时候、为什么。
struct Tally {
    item: &'static str,
    began: Instant,
    done: u32,
    bad: u32,
    first: String,
}

impl Tally {
    fn new(item: &'static str) -> Tally {
        Tally { item, began: Instant::now(), done: 0, bad: 0, first: String::new() }
    }

    fn add(&mut self, r: Check) {
        self.done += 1;
        if let Err(e) = r {
            self.bad += 1;
            if self.bad == 1 {
                self.first = format!("第 {:.0} 秒：{e}", self.began.elapsed().as_secs_f64());
            }
        }
    }

    fn finish(self, report: &mut Report) {
        println!("{} {}做了 {} 次", report.round, self.item, self.done);
        let r = match (self.done, self.bad) {
            (0, _) => Err("一次都没做".into()),
            (_, 0) => Ok(()),
            (n, bad) => Err(format!("{n} 次里 {bad} 次不对，头一次在{}", self.first)),
        };
        report.note(self.item, self.began, r);
    }
}

/// 进程的私有内存，MB。
#[cfg(windows)]
fn memory(p: &Child) -> Result<f64, String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
    // SAFETY: 全是整数字段，零是合法值。
    let mut mem: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    mem.cb = size;
    // SAFETY: 句柄是自己起的子进程的，还没丢掉；指针指向上面的局部变量，大小如实给了；EX 版本的前半和普通版本布局相同。
    let ok = unsafe { K32GetProcessMemoryInfo(p.as_raw_handle(), (&raw mut mem).cast::<PROCESS_MEMORY_COUNTERS>(), size) };
    if ok == 0 { Err(format!("问不到服务器的内存：{}", std::io::Error::last_os_error())) } else { Ok(mem.PrivateUsage as f64 / 1048576.0) }
}

#[cfg(not(windows))]
fn memory(p: &Child) -> Result<f64, String> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", p.id())).map_err(text)?;
    let kb = status.lines().find_map(|l| l.strip_prefix("RssAnon:")?.trim().strip_suffix("kB")?.trim().parse::<f64>().ok());
    kb.map(|k| k / 1024.0).ok_or_else(|| "问不到服务器的内存".into())
}

impl Server {
    /// 在控制台执行一条命令，拿回它打印的几行。后面跟一条不存在的命令，看到它的回话就是前面的说完了。
    fn answers(&mut self, line: &str, serial: &mut u32) -> Result<Vec<String>, String> {
        *serial += 1;
        let mark = format!("rmcmark{serial}");
        self.console(line)?;
        self.console(&mark)?;
        let lines = std::cell::RefCell::new(Vec::new());
        self.process
            .wait(PATIENCE, |l| {
                if l.contains(&mark) {
                    return Some(());
                }
                lines.borrow_mut().push(l.to_string());
                None
            })
            .map_err(|e| format!("服务器 {line}：{e}"))?;
        Ok(lines.into_inner())
    }

    /// 条件成不成立。成立时才执行后面的 `data get`，它的回话带着 `[I;`。
    fn is(&mut self, condition: &str, serial: &mut u32) -> Result<bool, String> {
        Ok(self.answers(&format!("execute if {condition} run data get entity Alice UUID"), serial)?.iter().any(|l| l.contains("[I;")))
    }

    fn check(&mut self, what: &str, condition: &str, want: bool, serial: &mut u32) -> Check {
        let end = Instant::now() + PATIENCE;
        while self.is(condition, serial)? != want {
            if Instant::now() >= end {
                return Err(format!("服务器里{what}不对：{condition} 应当{}", if want { "成立" } else { "不成立" }));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Ok(())
    }

    /// 选中的实体各在哪。
    fn places(&mut self, who: &str, serial: &mut u32) -> Result<Vec<[f64; 3]>, String> {
        Ok(self.answers(&format!("execute {who} run data get entity @s Pos"), serial)?.iter().filter_map(|l| doubles(l)).collect())
    }
}

/// 一行里的 `[1.0d, 2.0d, 3.0d]`。
fn doubles(line: &str) -> Option<[f64; 3]> {
    let (_, rest) = line.rsplit_once('[')?;
    let v: Vec<f64> = rest.split(']').next()?.split(',').map(|n| n.trim().strip_suffix('d')?.parse().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}

fn points(v: &Value) -> Vec<[f64; 3]> {
    v.as_array().into_iter().flatten().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect()
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// `some` 里的每一个在 `all` 里都有自己的一个，差得不远。返回找不到的。
fn unmatched(some: &[[f64; 3]], all: &[[f64; 3]]) -> Vec<[f64; 3]> {
    let mut left = all.to_vec();
    let mut lost = Vec::new();
    for &p in some {
        match (0..left.len()).min_by(|&i, &j| distance(left[i], p).total_cmp(&distance(left[j], p))) {
            Some(i) if distance(left[i], p) <= SLACK => _ = left.swap_remove(i),
            _ => lost.push(p),
        }
    }
    lost
}

/// `c` 的画面和服务器一样：自己和别人站在哪，近处有哪些实体，一个不多一个不少；手里的东西不超过上限。
/// 返回看到几个实体、有几列区块。
fn same_view(server: &mut Server, c: &mut Client, names: &[&str], serial: &mut u32) -> Result<(usize, u64), String> {
    let end = Instant::now() + PATIENCE;
    loop {
        let near = server.places(&format!("at {} as @e[type=!player,distance=..{CLOSE}]", c.name), serial)?;
        let wide = server.places(&format!("at {} as @e[type=!player,distance=..{}]", c.name, CLOSE + 2.0 * SLACK), serial)?;
        let mut people = Vec::new();
        for n in names {
            let at = server.places(&format!("as {n}"), serial)?;
            people.push((*n, *at.first().ok_or_else(|| format!("服务器里没有 {n}"))?));
        }
        let v = c.ask("state 0 0 0", PATIENCE)?;
        let me: [f64; 3] = serde_json::from_value(v["pos"].clone()).map_err(text)?;
        let seen: Vec<[f64; 3]> = [points(&v["mobs"]), points(&v["drops"])].concat();
        let columns = v["columns"].as_u64().unwrap_or(u64::MAX);
        if seen.len() > MAX_ENTITIES || columns > MAX_COLUMNS {
            return Err(format!("{} 手里有 {} 个实体、{columns} 列区块，太多了", c.name, seen.len()));
        }
        let missing = unmatched(&near, &seen);
        let close: Vec<_> = seen.iter().copied().filter(|p| distance(*p, me) < CLOSE).collect();
        let ghosts = unmatched(&close, &wide);
        // 别人：名字一个不多一个不少，各在自己的地方
        let others: Vec<(String, [f64; 3])> =
            v["others"].as_array().into_iter().flatten().filter_map(|o| Some((o["name"].as_str().unwrap_or("没有名字的").to_string(), serde_json::from_value(o["pos"].clone()).ok()?))).collect();
        let wrong: Vec<_> = people.iter().filter(|(n, at)| if *n == c.name { distance(me, *at) > SLACK } else { others.iter().filter(|o| o.0 == *n && distance(o.1, *at) <= SLACK).count() != 1 }).collect();
        if missing.is_empty() && ghosts.is_empty() && wrong.is_empty() && others.len() + 1 == names.len() {
            return Ok((seen.len(), columns));
        }
        if Instant::now() >= end {
            return Err(format!("{} 的画面和服务器不一样：少了 {missing:?}，多了 {ghosts:?}，人不对 {wrong:?}，他看到的人 {others:?}", c.name));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// 第 `n` 拍：一个人说话，一个人放一格，另一个人挖掉，每次三个人都看得到，服务器也是。
fn beat(server: &mut Server, people: &mut [Client], n: usize, serial: &mut u32) -> [Check; 2] {
    let (one, two) = (n % people.len(), (n + 1) % people.len());
    let words = format!("第{n}拍");
    let said = people[one].act(&format!("chat {words}")).and_then(|()| people.iter_mut().try_for_each(|c| c.hears(&format!("> {words}"))));
    let [x, y, z] = BUILD;
    let mut both = |people: &mut [Client], name: &str| -> Check {
        people.iter_mut().try_for_each(|c| c.sees_block(BUILD, name))?;
        server.check("的方块", &format!("block {x} {y} {z} {name}"), true, serial)
    };
    let mut build = || -> Check {
        people[one].act("slot 0")?;
        people[one].until("手里的石头", [0; 3], PATIENCE, |v| v["held"] == "stone")?;
        people[one].click([x as f64 + 0.5, y as f64, z as f64 + 0.5], "tap use")?;
        both(people, "stone")?;
        people[two].click([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], "tap attack")?;
        both(people, "air")
    };
    let built = build();
    [said, built.map_err(|e| format!("{e}；周围不是空的：{:?}", around(server, serial)))]
}

/// 放和挖的那一格周围，服务器里不是空气的有哪些。
fn around(server: &mut Server, serial: &mut u32) -> Vec<[i32; 3]> {
    let [x, y, z] = BUILD;
    let cells = (0..2).flat_map(|dy| (-1..=1).flat_map(move |dx| (-1..=1).map(move |dz| [x + dx, y + dy, z + dz])));
    cells.filter(|[x, y, z]| !server.is(&format!("block {x} {y} {z} air"), serial).unwrap_or(false)).collect()
}

/// 第 `n` 次开箱子（从 1 数起）：头两个人一起开着，一个放一颗钻石进去，箱子里正好有 `n` 颗。
fn chest(server: &mut Server, people: &mut [Client], n: u32, serial: &mut u32) -> Check {
    let [x, y, z] = CHEST;
    let at = [x as f64 + 0.5, y as f64 + 0.4, z as f64 + 0.5];
    let mut r = people[0].hold(1, "diamond 1");
    for c in &mut people[..2] {
        r = r.and_then(|()| c.click(at, "use")).and_then(|()| c.sees_in_box(None));
    }
    let r = r.and_then(|()| people[0].act("store 1")).and_then(|()| people[..2].iter_mut().try_for_each(|c| c.sees_in_box(Some("diamond"))));
    // 没做成也关上，不耽误后面
    people[..2].iter_mut().for_each(|c| _ = c.act("close"));
    r?;
    server.check("箱子里的钻石", &format!("items block {x} {y} {z} container.* diamond[count={n}]"), true, serial)
}

/// 换一批动物和掉落物：旧的清掉一些，新的放出来。
fn stir(server: &mut Server, n: u32) -> Check {
    let [x, y, z] = PASTURE;
    server.console("kill @e[type=pig,limit=2,sort=random]")?;
    for i in 0..3 {
        server.console(&format!("summon pig {} {y} {}", x + i, z - 2 * i))?;
    }
    // 打碎一格，掉一个东西在地上
    server.console(&format!("setblock {} {y} {} stone", -10 - (n % 4) as i32, -8))?;
    server.console(&format!("setblock {} {y} {} air destroy", -10 - (n % 4) as i32, -8))
}

/// `b` 走到 [`FAR`]，`a` 趁他不在放一格，`b` 走回来。
fn far_and_back(server: &mut Server, a: &mut Client, b: &mut Client, serial: &mut u32) -> Check {
    let home = [LEFT[0], LEFT[1], LEFT[2]];
    let start = [12.5, FLAT_FEET as f64, 0.5];
    b.stand(start, "creative")?;
    let cow = |v: &Value| points(&v["cows"]).iter().any(|p| distance(*p, COW) < 3.0);
    let sees = |v: &Value, who: &str| v["others"].as_array().is_some_and(|l| l.iter().any(|o| o["name"] == who));
    b.until("关着的牛", home, PATIENCE, cow)?;
    let before = b.ask("state 0 0 0", PATIENCE)?["teleport"].clone();
    stride(b, 1.0)?;
    b.until("看不到出生点了", home, PATIENCE, |v| v["here"] == false && !cow(v) && v["others"].as_array().is_some_and(Vec::is_empty))?;
    let gone = b.name;
    a.until("走远的人不见了", home, PATIENCE, |v| !sees(v, gone))?;
    let chunk = format!("loaded {} {FLAT_FEET} {}", start[0] as i32, FAR as i32);
    server.check("走远的人脚下的区块", &chunk, true, serial)?;

    let [x, y, z] = LEFT;
    a.act("slot 0")?;
    a.click([x as f64 + 0.5, y as f64, z as f64 + 0.5], "tap use")?;
    a.sees_block(LEFT, "stone")?;

    stride(b, -1.0)?;
    b.until("回来以后的区块和改过的那一格", home, PATIENCE, |v| v["here"] == true && v["block"] == "stone")?;
    let who = a.name;
    b.until("回来以后的人和牛", home, PATIENCE, |v| sees(v, who) && cow(v))?;
    a.until("回来的人", home, PATIENCE, |v| sees(v, gone))?;
    let after = b.ask("state 0 0 0", PATIENCE)?["teleport"].clone();
    if before != after {
        return Err(format!("路上被服务器挪过：传送编号 {before} → {after}"));
    }
    server.check("走过的远处", &chunk, false, serial)?;
    a.click([x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5], "attack")?;
    b.sees_block(LEFT, "air")
}

/// 朝南（`way` 是 1）走到 [`FAR`]，或者朝北走回来。
fn stride(c: &mut Client, way: f64) -> Check {
    let mut last = f64::NAN;
    // 疾跑一趟大约一分半
    let end = Instant::now() + Duration::from_secs(240);
    loop {
        let v = c.ask("state 0 0 0", PATIENCE)?;
        let p: [f64; 3] = serde_json::from_value(v["pos"].clone()).map_err(text)?;
        if v["columns"].as_u64().is_none_or(|n| n > MAX_COLUMNS) {
            return Err(format!("{} 走到 {p:?} 时手里有 {} 列区块", c.name, v["columns"]));
        }
        if way > 0.0 && p[2] >= FAR || way < 0.0 && p[2] <= 2.0 {
            return Ok(());
        }
        if Instant::now() >= end || (p[2] - last).abs() < 1.0 {
            return Err(format!("{} 走不动了，停在 {p:?}", c.name));
        }
        last = p[2];
        // 稳住方向；回来快到了走慢一点，别冲过头
        c.act(&format!("look {} {} {}", 12.5, p[1] + 1.62, p[2] + way * 40.0))?;
        let ticks = if way < 0.0 && p[2] < 40.0 { 10 } else { 80 };
        c.act(&format!("press forward+sprint {ticks}"))?;
    }
}

/// `c` 退回标题，再连进来。
fn rejoin(server: &mut Server, people: &mut [Client], address: &str, serial: &mut u32) -> Check {
    let (rest, c) = people.split_at_mut(2);
    let c = &mut c[0];
    let at = [6.5, FLAT_FEET as f64, 5.5];
    c.stand(at, "creative")?;
    c.act("command item replace entity @s hotbar.5 with diamond 7")?;
    c.act("command item replace entity @s inventory.3 with bread 11")?;
    let bag = |v: &Value| v["inv"].as_array().is_some_and(|l| [serde_json::json!([5, "diamond", 7]), serde_json::json!([12, "bread", 11])].iter().all(|w| l.contains(w)));
    c.until("背包里的钻石和面包", [0; 3], PATIENCE, bag)?;
    let before = c.ask("state 0 0 0", PATIENCE)?;
    c.act("exit")?;
    let name = c.name;
    for o in rest.iter_mut() {
        o.until(&format!("{name} 不在了"), [0; 3], PATIENCE, |v| v["others"].as_array().is_some_and(|l| l.len() == 1 && l[0]["name"] != name))?;
    }
    // 原版从服务器退出回到多人游戏列表
    c.until("多人游戏列表", [0; 3], PATIENCE, |v| v["page"] == "minecraft:menu/join_multiplayer")?;
    c.join(address)?;
    c.until("和退出前一样的位置、模式、背包", [0; 3], PATIENCE, |v| near(&v["pos"], at) && v["mode"] == before["mode"] && v["inv"] == before["inv"])?;
    for c in people.iter_mut() {
        same_view(server, c, &["Alice", "Bob", "Carol"], serial)?;
    }
    people[2].stand(SPOTS[2], "creative")
}

/// 一个服务器、三个客户端，待 `minutes` 分钟，再加退出再进来和后面两分钟。
fn long(round: &'static str, minutes: u64) -> Result<u32, String> {
    let way = Way::of(round);
    let mut report = Report { round, wrong: 0 };
    let dir = Dir(std::env::temp_dir().join(format!("rmc-test-net-acceptance-{}-{round}", std::process::id())));
    std::fs::create_dir_all(&dir.0).map_err(text)?;
    let mut people = [Client::start("Alice", false)?, Client::start("Bob", false)?, Client::start("Carol", false)?];
    // 一进来就是创造模式：野狼不咬人
    let mut server = Server::start(&dir.0, way, "gamemode=creative\n")?;
    let address = server.address.clone();
    for c in &mut people {
        c.until("标题画面", [0; 3], START, |v| v["page"] == "minecraft:menu/title").inspect_err(|_| c.process.print_tail(c.name))?;
    }
    let names = ["Alice", "Bob", "Carol"];
    let t = Instant::now();
    let r = people.iter_mut().try_for_each(|c| c.join(&address)).and_then(|()| settle(&mut server, &mut people));
    if report.note("三个人都进来", t, r) {
        long_play(&mut report, &mut server, &mut people, &names, &address, minutes);
        let t = Instant::now();
        let r = server.console("stop").and_then(|()| people.iter_mut().try_for_each(|c| c.told_lost(&["server_shutdown"], PATIENCE))).and_then(|()| exited(&mut server.process));
        report.note("服务器正常关闭", t, r);
    }
    if report.wrong > 0 {
        server.process.print_tail("服务器");
        people.iter().for_each(|c| c.process.print_tail(c.name));
    }
    if minutes < LONG {
        println!("{round} 只跑了 {minutes} 分钟，不满 {LONG} 分钟，不算验收");
    }
    Ok(report.wrong)
}

/// 搭好场地，三个人站好。围一圈玻璃，动物走不进来挡着手。
fn settle(server: &mut Server, people: &mut [Client]) -> Check {
    let y = FLAT_FEET;
    for name in ["Alice", "Bob", "Carol"] {
        server.console(&format!("op {name}"))?;
    }
    server.console(&format!("fill -4 {} -3 8 {} 8 glass hollow", y - 1, y + 4))?;
    server.console(&format!("setblock {} {} {} chest", CHEST[0], CHEST[1], CHEST[2]))?;
    let cow = COW.map(|v| v.floor() as i32);
    server.console(&format!("fill {} {} {} {} {} {} glass hollow", cow[0] - 1, y - 1, cow[2] - 1, cow[0] + 1, y + 2, cow[2] + 1))?;
    server.console(&format!("summon cow {} {} {}", COW[0], COW[1], COW[2]))?;
    for (c, at) in people.iter_mut().zip(SPOTS) {
        c.stand(at, "creative")?;
        c.hold(0, "stone")?;
        c.sees_block(CHEST, "chest")?;
    }
    Ok(())
}

fn long_play(report: &mut Report, server: &mut Server, people: &mut [Client; 3], names: &[&str], address: &str, minutes: u64) {
    let round = report.round;
    let (mut talk, mut build, mut boxes, mut views) = (Tally::new("说话都听得到"), Tally::new("放和挖都看得到"), Tally::new("箱子里的东西对"), Tally::new("画面和服务器一样"));
    let mut serial = 0;
    let (start, whole) = (Instant::now(), Duration::from_secs(minutes * 60));
    // （第几秒，MB）
    let mut mem: Vec<(f64, f64)> = Vec::new();
    let (mut peak, mut n, mut minute) = ((0, 0), 0, 0);
    let (mut walked, mut back) = (false, None);
    // 退出再进来以后再玩两分钟
    while back.is_none_or(|t: Instant| t.elapsed() < Duration::from_secs(120)) {
        let beat_start = Instant::now();
        let [said, built] = beat(server, people, n, &mut serial);
        talk.add(said);
        build.add(built);
        n += 1;
        if start.elapsed().as_secs() / 60 >= minute {
            minute = start.elapsed().as_secs() / 60 + 1;
            boxes.add(chest(server, people, boxes.done + 1, &mut serial));
            let r = stir(server, boxes.done);
            for c in people.iter_mut() {
                let r = r.clone().and_then(|()| same_view(server, c, names, &mut serial));
                if let Ok((e, k)) = r {
                    peak = (peak.0.max(e), peak.1.max(k));
                }
                views.add(r.map(drop));
            }
            match memory(&server.process.child) {
                Ok(m) => mem.push((start.elapsed().as_secs_f64(), m)),
                Err(e) => println!("{round} {e}"),
            }
        }
        if !walked && start.elapsed() > whole / 3 {
            walked = true;
            let t = Instant::now();
            let [a, b, _] = people;
            let r = far_and_back(server, a, b, &mut serial);
            // 没走成也站回来
            let r = r.and(b.stand(SPOTS[1], "creative"));
            report.note("走远再回来", t, r);
        }
        if back.is_none() && start.elapsed() >= whole {
            let t = Instant::now();
            let r = rejoin(server, people, address, &mut serial);
            report.note("退出再进来", t, r);
            back = Some(Instant::now());
        }
        // 进程没了就不用再等
        if !matches!(server.process.child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_secs(5).saturating_sub(beat_start.elapsed()));
    }
    println!("{round} 在线 {:.1} 分钟；一个客户端最多看到 {} 个实体、有 {} 列区块", start.elapsed().as_secs_f64() / 60.0, peak.0, peak.1);
    [talk, build, boxes, views].into_iter().for_each(|t| t.finish(report));
    report.note("服务器的内存不一直涨", start, steady(round, &mem));
}

/// 最后四分之一的平均不比第二个四分之一高出太多。头四分之一还在加载，不算。
fn steady(round: &str, mem: &[(f64, f64)]) -> Check {
    let k = mem.len() / 4;
    if k == 0 {
        return Err(format!("只量了 {} 次内存，看不出来", mem.len()));
    }
    let say = |i: usize| format!("第 {:.0} 秒 {:.0} MB", mem[i].0, mem[i].1);
    println!("{round} 服务器的内存：开头{}，中间{}，结尾{}", say(0), say(mem.len() / 2), say(mem.len() - 1));
    let mean = |m: &[(f64, f64)]| m.iter().map(|x| x.1).sum::<f64>() / m.len() as f64;
    let grown = mean(&mem[mem.len() - k..]) - mean(&mem[k..2 * k]);
    if grown > MAX_GROWTH { Err(format!("后半段涨了 {grown:.0} MB")) } else { Ok(()) }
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
    let mut args = std::env::args().skip(1).peekable();
    if let Some(round) = args.next_if(|a| a == "long" || a == "long-ws") {
        let minutes = args.next().map_or(Ok(LONG), |m| m.parse::<u64>());
        let (Ok(minutes @ 1..), None) = (minutes, args.next()) else {
            eprintln!("用法：net_acceptance long|long-ws [分钟]");
            return ExitCode::from(2);
        };
        let r = long(if round == "long" { "long" } else { "long-ws" }, minutes).inspect_err(|e| println!("{round} 走不下去：{e}"));
        println!("总验收做完，不对的 {} 处", r.as_ref().copied().unwrap_or(1));
        return if r == Ok(0) { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let rounds: Vec<&'static str> = match (args.next().as_deref(), args.next()) {
        (None, _) => vec!["solo", "lan", "account", "quic", "ws", "quic-bad", "ws-bad", "mods", "mods-ws"],
        (Some("account"), None) => vec!["account"],
        (Some("quic-bad"), None) => vec!["quic-bad"],
        (Some("ws-bad"), None) => vec!["ws-bad"],
        (Some("solo"), None) => vec!["solo"],
        (Some("lan"), None) => vec!["lan"],
        (Some("quic"), None) => vec!["quic"],
        (Some("mods"), None) => vec!["mods"],
        (Some("mods-ws"), None) => vec!["mods-ws"],
        (Some("ws"), None) => vec!["ws"],
        _ => {
            eprintln!("用法：net_acceptance [solo|lan|account|quic|ws|quic-bad|ws-bad|mods|mods-ws]，或者 net_acceptance long|long-ws [分钟]");
            return ExitCode::from(2);
        }
    };
    let start = Instant::now();
    let mut wrong = 0;
    for r in rounds {
        let result = match r {
            "solo" => solo(),
            "lan" => lan(),
            "account" => account(),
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
