//! 兼容桥第二步的场景测试共用的辅助（compat-bridge-2 design.md D11）：临时目录、子进程、装好的世界、测试模组说的话。
//!
//! JVM 和全局注册表一个进程只能装一次：要自己的装法、要看整个启动过程的用 [`in_child`]；别的用 [`shared`]，
//! 一个测试程序里只能共用一种装法。
#![allow(dead_code)]

pub mod table;

use modjar::Jars;
use modtest::Game;
use sim::hooks::{Env, Hooks, ModDef};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use world::log::Capture;

/// 系统临时目录下的 `rmc-test-bridge-<进程号>-<序号>`，drop 时删掉。里面的 jar 还被全局表打开着也删得掉，
/// 已经打开的照样能读（Rust 打开文件时允许别人删）。
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-bridge-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 在 `dir` 下建子目录 `name`。
pub fn subdir(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::create_dir_all(&p).expect("建子目录");
    p
}

/// 把 build.rs 编好的测试模组 `<name>.jar` 复制到模组目录 `mods`。
pub fn copy_test_jar(mods: &Path, name: &str) {
    let file = format!("{name}.jar");
    let from = Path::new(env!("RMC_TEST_MOD_DIR")).join(&file);
    std::fs::copy(&from, mods.join(&file)).unwrap_or_else(|e| panic!("复制不了测试模组 {}：{e}（编的时候要有 JDK 25）", from.display()));
}

/// 默认选项：按仓库的 `run` 找 Java。
pub fn options() -> jvmbridge::Options {
    let run = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").join("run");
    jvmbridge::Options { java_dir: run, ..Default::default() }
}

/// 走完启动以后的样子。
pub struct Started {
    /// 桥装上的模组。
    pub bridged: Vec<&'static ModDef>,
    pub hooks: Arc<Hooks>,
    /// 启动和加载配置时写的警告和错误。
    pub log: Vec<String>,
}

/// 完整的启动，一个 Rust 模组也不装：扫 `<dir>/mods` → 桥 → 建注册表并冻结 → 从 `<dir>/config` 加载配置（随后触发启动阶段的事件）。
/// 一个进程只能成功一次。
pub fn start(dir: &Path) -> Started {
    launch(dir, &[], &options())
}

/// 同 [`start`]，另外装上 `rust` 这几个 Rust 模组。
pub fn start_with(dir: &Path, rust: &[&str]) -> Started {
    launch(dir, rust, &options())
}

/// 同 [`start`]，桥的选项另给。
pub fn start_opts(dir: &Path, o: &jvmbridge::Options) -> Started {
    launch(dir, &[], o)
}

fn launch(dir: &Path, rust: &[&str], o: &jvmbridge::Options) -> Started {
    let log = Capture::start();
    let mut jars = Jars::scan(&dir.join("mods")).expect("扫模组目录");
    let bridged = jvmbridge::load(&mut jars, &[], o);
    let ids: Vec<&str> = rust.iter().copied().chain(bridged.iter().map(|m| m.id)).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装 jar 表");
    let hooks = modlist::start_with(Some(rust), &bridged, &Env { rules_dir: subdir(dir, "rules") }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    hooks.load_configs(&subdir(dir, "config")).unwrap_or_else(|e| panic!("加载配置失败：{e}"));
    Started { bridged, hooks: Arc::new(hooks), log: log.lines() }
}

/// 共用的装好的世界：测试模组 `name` 由桥装上。同一个测试程序里每次都要给同一个名字。
/// 返回的锁拿着的时候别的测试不会触发事件，[`said`] 只看得到自己这边的。
pub fn shared(name: &'static str) -> (&'static Started, MutexGuard<'static, ()>) {
    static LOCK: Mutex<()> = Mutex::new(());
    static S: OnceLock<(&str, Started)> = OnceLock::new();
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s = S.get_or_init(|| {
        let dir = TempDir::new();
        copy_test_jar(&subdir(&dir.0, "mods"), name);
        (name, start(&dir.0))
    });
    assert_eq!(s.0, name, "一个测试程序只能共用一种装法");
    (&s.1, guard)
}

/// 用 [`shared`] 的世界开一局。
pub fn game(s: &Started) -> Game {
    Game::with_hooks(s.hooks.clone(), 1)
}

/// 测试模组用 `EventsMod.say` 说的话（日志里 `@@ ` 后面的），按先后。
pub fn said(lines: &[String]) -> Vec<String> {
    lines.iter().filter_map(|l| l.split_once("] @@ ").map(|(_, s)| s.to_string())).collect()
}

/// `lines` 里同时含有 `parts` 每一个的有几条。
pub fn count_lines(lines: &[String], parts: &[&str]) -> usize {
    lines.iter().filter(|l| parts.iter().all(|p| l.contains(p))).count()
}

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名；父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_CHILD";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_DIR";
/// 子进程最多跑多久。
const CHILD_LIMIT: Duration = Duration::from_secs(120);

/// 拿着它跑子进程的测试同一时间只有一个：每个走桥的子进程是一个 JVM，几个测试一起跑太占内存。
/// `jar_compat_bridge_furniture`、`jar_compat_bridge_waddles` 同在一个程序里，用这同一把。
pub static TURN: Mutex<()> = Mutex::new(());

/// 在子进程里跑 `body`，参数是一个空的临时目录。`test` 是调用它的测试函数在测试程序里的全名：
/// 合在一个程序里的带模块名（`compat_bridge_mob_render::…`），单独成一个程序的就是函数名。
///
/// 父进程把自己这个测试程序再跑一遍、只跑 `test`，等它结束，退出码不是 0 或者超时就失败（报错里有子进程的输出），
/// 最后删掉临时目录，返回子进程 stderr 的各行（日志在里面，带 `警告：`、`错误：` 的级别）。子进程里跑完 `body` 返回 None。
pub fn in_child(test: &str, body: impl FnOnce(&Path)) -> Option<Vec<String>> {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        body(Path::new(&std::env::var_os(CHILD_DIR).expect("父进程应给临时目录")));
        return None;
    }
    let dir = TempDir::new();
    let mut child = Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args(["--exact", test, "--nocapture"])
        .env(CHILD, test)
        .env(CHILD_DIR, &dir.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("跑不起子进程");
    // 边跑边读，管道满了子进程会卡住
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let end = Instant::now() + CHILD_LIMIT;
    let status = loop {
        if let Some(s) = child.try_wait().expect("等子进程") {
            break Some(s);
        }
        if Instant::now() >= end {
            // 只结束自己启动的这一个
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    let text = format!("---- 子进程 stdout ----\n{out}\n---- 子进程 stderr ----\n{err}");
    let Some(status) = status else { panic!("{test} 的子进程超过 {} 秒没结束，已结束它\n{text}", CHILD_LIMIT.as_secs()) };
    assert_eq!(status.code(), Some(0), "{test} 在子进程里失败了\n{text}");
    // 名字写错时一个测试也不跑，退出码也是 0
    assert!(out.contains("1 passed"), "子进程里没有跑到 {test}\n{text}");
    Some(err.lines().map(str::to_string).collect())
}

/// 另开线程读到底。
fn drain(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = r.read_to_end(&mut b);
        String::from_utf8_lossy(&b).into_owned()
    })
}

