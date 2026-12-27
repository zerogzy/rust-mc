//! 场景测试：服务器程序装 `mods` 目录里的模组 jar（openspec 变更 server-mods，`specs/dedicated-server/spec.md`，「装模组 jar」）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 服务器是真的程序，客户端是把这个测试程序再起一次：模组要在碰方块表之前装，这个进程里别的测试已经碰过了。
//! 模组 jar 由测试现编，用兼容桥的测试模组的源码（`crates/jvmbridge/testmod/rmc_test_java`），它没有移植版。
//! 只用回环地址，端口由系统分配。
//!
//! 要 JDK 25，找法和兼容桥的 `build.rs` 一样；没有时直接失败，不跳过（同 `crates/jvmbridge/tests/`）。

use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::login::ClientboundLogin;
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, HANDSHAKE_VERSION, Protocols};
use world::blocks::reg;

#[path = "../../../jvmbridge/src/java_home.rs"]
#[allow(dead_code)]
mod java_home;

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求；两个进程各要启动一个 JVM。
const LONG: Duration = Duration::from_secs(60);

/// 测试模组的 modId，它的方块和物品也在这个命名空间里。
const MOD: &str = "rmc_test_java";

// ---------------------------------------------------------------- 临时目录

/// 丢掉时删掉（断言失败也算）。要比用它的进程先建，这样进程先结束。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-server-mods-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
        TempDir(path)
    }

    /// 服务器或者客户端的目录：`run/java-home.txt` 写着去哪找 Java；`with_jar` = `mods` 里放着测试模组的 jar，
    /// 不放的连 `mods` 目录也没有。
    fn side(with_jar: bool) -> TempDir {
        let dir = TempDir::new();
        dir.write("run/java-home.txt", JDK.to_str().expect("JDK 的路径是 UTF-8").as_bytes());
        if with_jar {
            dir.write(&format!("mods/{MOD}.jar"), &JAR);
        }
        dir
    }

    fn server(with_jar: bool) -> TempDir {
        let dir = TempDir::side(with_jar);
        let text = "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nwhite-list=false\nlevel-type=minecraft:flat\nview-distance=2\n";
        dir.write("server.properties", text.as_bytes());
        dir
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().expect("在目录里")).expect("建不了目录");
        std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("写不了 {}：{e}", path.display()));
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        // 刚结束的进程可能还占着文件一小会儿
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

// ---------------------------------------------------------------- 模组 jar

const JAVAC: &str = if cfg!(windows) { "bin/javac.exe" } else { "bin/javac" };

/// 有 `javac` 的 Java 25，也用它跑。
static JDK: LazyLock<PathBuf> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    java_home::find(&java_home::places(&root.join("run")), JAVAC).unwrap_or_else(|why| panic!("这个测试要 JDK 25 编模组。找过：{why}"))
});

/// 测试模组的 jar，做法照 `crates/jvmbridge/build.rs`：编译时要的原版和 NeoForge 的类用桥自己的那一份源码，不放进 jar。
static JAR: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let bridge = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("crates 目录").join("jvmbridge");
    let source = bridge.join("testmod").join(MOD);
    let classes = TempDir::new();
    let java: Vec<PathBuf> = files(&source.join("src")).into_iter().filter(|p| p.extension().is_some_and(|x| x == "java")).collect();
    assert!(!java.is_empty(), "{} 里没有源码", source.display());
    let out = Command::new(JDK.join(JAVAC))
        .args(["--release", "25", "-encoding", "UTF-8", "-proc:none", "-parameters", "-nowarn", "-implicit:none", "-sourcepath"])
        .arg(bridge.join("java"))
        .arg("-d")
        .arg(&classes.0)
        .args(&java)
        .output()
        .expect("跑不了 javac");
    assert!(out.status.success(), "javac 编测试模组失败：\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));

    let mut jar = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for dir in [&classes.0, &source.join("res")] {
        for file in files(dir) {
            let name = file.strip_prefix(dir).expect("在目录里").to_string_lossy().replace('\\', "/");
            // 同 build.rs：`gone` 包里的类编的时候要有、jar 里不要
            if name.contains("/gone/") {
                continue;
            }
            jar.start_file(name, zip::write::SimpleFileOptions::default()).expect("写 jar");
            jar.write_all(&std::fs::read(&file).expect("读得了刚编的文件")).expect("写 jar");
        }
    }
    jar.finish().expect("写 jar").into_inner()
});

/// 目录下的全部文件。
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("列不了 {}：{e}", dir.display())) {
        let path = e.expect("列目录").path();
        if path.is_dir() { out.extend(files(&path)) } else { out.push(path) }
    }
    out.sort();
    out
}

// ---------------------------------------------------------------- 进程

/// 自己起的一个进程和它说过的话（标准输出和标准错误），丢掉时结束它。
struct Process {
    child: Child,
    lines: Receiver<String>,
    seen: Vec<String>,
}

impl Process {
    fn start(command: &mut Command) -> Process {
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("进程起不来");
        let (tx, lines) = channel();
        let pipes: [Box<dyn Read + Send>; 2] = [Box::new(child.stdout.take().unwrap()), Box::new(child.stderr.take().unwrap())];
        for pipe in pipes {
            let tx = tx.clone();
            // 一直读到关，管道不会堵住那个进程
            std::thread::spawn(move || {
                for line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
                    let _ = tx.send(String::from_utf8_lossy(&line).trim_end().to_string());
                }
            });
        }
        Process { child, lines, seen: Vec::new() }
    }

    /// 服务器程序，返回它和它听的 QUIC 地址。
    fn server(dir: &TempDir) -> (Process, SocketAddr) {
        let mut p = Process::start(Command::new(env!("CARGO_BIN_EXE_server")).arg(&dir.0));
        let end = Instant::now() + LONG;
        loop {
            let Ok(line) = p.lines.recv_timeout(end.saturating_duration_since(Instant::now())) else {
                panic!("服务器的日志里没有 QUIC 的地址：{:#?}", p.seen)
            };
            p.seen.push(line.clone());
            if let Some((_, rest)) = line.split_once("QUIC 听 ") {
                let text = rest.split('，').next().unwrap();
                return (p, text.trim().parse().unwrap_or_else(|e| panic!("地址读不懂：{line}：{e}")));
            }
        }
    }

    /// 等它自己退出。
    fn wait_exit(&mut self) -> ExitStatus {
        // 装模组、连接、进游戏各有各的时限，这里比它们加起来长，让它先说出原因
        let end = Instant::now() + LONG * 4;
        loop {
            match self.lines.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(line) => self.seen.push(line),
                Err(RecvTimeoutError::Disconnected) => return self.child.wait().expect("等进程"),
                Err(RecvTimeoutError::Timeout) => panic!("进程一直没有退出：{:#?}", self.seen),
            }
        }
    }

    /// 到现在说过的话。
    fn said(&mut self) -> &[String] {
        self.seen.extend(self.lines.try_iter());
        &self.seen
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // 已经退出的话什么也不做
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 客户端那个进程里的环境变量：连哪里；它的目录。
const CHILD: &str = "RMC_TEST_SERVER_MODS_CLIENT";
const CHILD_DIR: &str = "RMC_TEST_SERVER_MODS_DIR";

/// 在客户端那个进程里：连哪里，目录在哪。
fn child() -> Option<(SocketAddr, PathBuf)> {
    let addr = std::env::var(CHILD).ok()?.parse().expect("父进程给的地址");
    Some((addr, std::env::var_os(CHILD_DIR).expect("父进程应给目录").into()))
}

/// 起服务器，再把测试 `test` 在客户端的进程里跑一遍，要它通过。客户端总装着 jar。
#[track_caller]
fn play(test: &str, server: &TempDir) {
    let client = TempDir::side(true);
    let (mut process, addr) = Process::server(server);
    let module = module_path!().split_once("::").expect("在模块里").1;
    let mut command = Command::new(std::env::current_exe().expect("找不到测试程序"));
    command.args([format!("{module}::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"]).env(CHILD, addr.to_string()).env(CHILD_DIR, &client.0);
    let mut child = Process::start(&mut command);
    let status = child.wait_exit();
    // 名字写错时一个测试也不跑，退出码也是 0
    let passed = status.success() && child.seen.iter().any(|l| l.contains("1 passed"));
    assert!(passed, "客户端那个进程：{:#?}\n服务器：{:#?}", child.seen, process.said());
    assert!(process.child.try_wait().expect("看进程").is_none(), "服务器自己退出了：{:#?}", process.said());
}

// ---------------------------------------------------------------- 客户端

/// 装好 `dir` 里的模组，连上去，直到进了游戏（Ok）或者断开（Err，原因）。先断言本机的方块表里有测试模组的方块。
fn enter(dir: &Path, addr: SocketAddr) -> Result<(), Component> {
    let java = modload::Java { java_dir: dir.join("run"), ..Default::default() };
    let hooks = Arc::new(modload::load(&dir.join("mods"), &dir.join("rules"), None, &java, &[]).expect("模组装得上"));
    let blocks = reg().blocks.iter().filter(|b| b.ident.namespace() == MOD).count();
    assert!(blocks > 0, "前提：客户端的方块表里有 {MOD} 的方块（没有的话，上面的日志说了桥为什么没装上它）");

    let net = Net::new(NetConfig::default()).expect("网络起不来");
    let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: String::new() };
    let mut config = ClientConfig::new(HANDSHAKE_VERSION);
    config.quic_timeout = LONG;
    let mut pending = net.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
    // 比客户端自己的时限多留一点，让它先报出原因
    let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
    let connection = result.unwrap_or_else(|e| panic!("连不上：{e}"));
    let mut client = ClientConnection::new(connection, Protocols::game(server::payloads::client_registry(&hooks, |_, _| {}).expect("模组消息登记得上")).expect("协议建得起来"), ClientOptions::new("Alice"));

    let end = Instant::now() + LONG;
    let (mut registries, mut login, mut reason) = (None, false, None);
    loop {
        client.tick(&mut ());
        client.process(&mut (), |_, e| match e {
            ClientEvent::Joined { registries: r, .. } => registries = Some(r),
            ClientEvent::Packet(p) => login |= p.get::<ClientboundLogin>().is_some(),
            ClientEvent::Bundle(all) => login |= all.iter().any(|p| p.get::<ClientboundLogin>().is_some()),
            ClientEvent::Disconnected { reason: r, .. } => reason = Some(r),
            ClientEvent::Reconfiguring => {}
        });
        if let Some(why) = reason {
            return Err(why);
        }
        // 真的客户端在这里比两边的表，不一样就断开（`multiplayer/connect.rs` 的 `Connector::poll`）
        if let Some(r) = registries.take()
            && let Err(why) = protocol::content::check(&r)
        {
            client.disconnect(why.clone());
            return Err(why);
        }
        if login {
            return Ok(());
        }
        assert!(Instant::now() < end, "进不了游戏，也没有断开");
        std::thread::sleep(Duration::from_millis(1));
    }
}

// ---------------------------------------------------------------- 装模组 jar

// dedicated-server / 装模组 jar / jar 里的方块两端都有
#[test]
fn jar_里的方块两端都有() {
    if let Some((addr, dir)) = child() {
        if let Err(why) = enter(&dir, addr) {
            panic!("两边装着同一个 jar，应当进得去：{why}");
        }
        return;
    }
    let server = TempDir::server(true);
    play("jar_里的方块两端都有", &server);
}

// dedicated-server / 装模组 jar / 服务器没有客户端的 jar
#[test]
fn 服务器没有客户端的_jar() {
    if let Some((addr, dir)) = child() {
        let why = enter(&dir, addr).expect_err("服务器没有这个 jar，不该进得去").to_string();
        assert!(why.contains(MOD), "断开的原因里要有 {MOD}：{why}");
        return;
    }
    let server = TempDir::server(false);
    assert!(!server.0.join("mods").exists(), "前提：服务器没有 mods 目录");
    play("服务器没有客户端的_jar", &server);
}
