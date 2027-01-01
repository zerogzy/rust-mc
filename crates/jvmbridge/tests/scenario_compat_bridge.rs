//! 场景测试：compat-bridge（openspec 变更 compat-bridge，specs/compat-bridge/spec.md，design.md D10）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的测试模组和别的 `scenario_compat_bridge_*` 不同。
//!
//! JVM 和全局注册表一个进程只能装一次，所以测试分两种写法：
//!
//! - 要自己的装法，或者断言"JVM 没有启动"的：用 [`in_child`] 在子进程里跑，临时目录由父进程建和删；
//! - 只要"测试模组装好了"的：调 [`shared`]，同一个进程里共用一份装好的世界。
//!
//! 没有 JDK 25 编的程序、找不到测试模组的 jar 时直接失败，不跳过。

use glam::{DVec3, IVec3};
use modjar::Jars;
use modtest::Game;
use sim::hooks::{Env, Hooks, ModDef};
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::place::{DOWN, E, N, S, UP, W};
use std::ffi::c_void;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use world::blocks::{Box6, DIR_NAMES, reg};
use world::log::Capture;
use world::{AIR, BlockId};

// ---------------- 临时目录和 jar ----------------

/// 测试模组的 modId，jar 的文件名是它加 `.jar`。
const TEST_MOD: &str = "rmc_test_java";

/// 系统临时目录下的 `rmc-test-bridge-<进程号>-<序号>`，drop 时删掉。里面的 jar 还被全局表打开着也删得掉，
/// 已经打开的照样能读（Rust 打开文件时允许别人删）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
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
fn subdir(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::create_dir_all(&p).expect("建子目录");
    p
}

/// 把 build.rs 编好的测试模组 `<name>.jar` 复制到模组目录 `mods`。
fn copy_test_jar(mods: &Path, name: &str) {
    let file = format!("{name}.jar");
    let from = Path::new(env!("RMC_TEST_MOD_DIR")).join(&file);
    std::fs::copy(&from, mods.join(&file)).unwrap_or_else(|e| panic!("复制不了测试模组 {}：{e}（编的时候要有 JDK 25）", from.display()));
}

/// 在 `mods` 里造一个只有样子的 jar：`neoforge.mods.toml`（末尾接上 `toml_tail`）、一个常量池里提到 `@Mod` 的假类、
/// 一个资源 `assets/<mod_id>/hello.txt`。假类跑不起来，只用在不该跑它的场景。
fn fake_jar(mods: &Path, file: &str, mod_id: &str, toml_tail: &str) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(mods.join(file)).expect("建假 jar"));
    let opt = zip::write::SimpleFileOptions::default();
    let toml = format!("modLoader=\"javafml\"\nlicense=\"x\"\n[[mods]]\nmodId=\"{mod_id}\"\nversion=\"1.0\"\n{toml_tail}");
    let entries: [(String, &[u8]); 3] = [
        ("META-INF/neoforge.mods.toml".into(), toml.as_bytes()),
        ("rmctest/Main.class".into(), b"\xCA\xFE\xBA\xBE\x01\x00\x1eLnet/neoforged/fml/common/Mod;"),
        (format!("assets/{mod_id}/hello.txt"), b"hello"),
    ];
    for (name, bytes) in entries {
        z.start_file(name, opt).unwrap();
        z.write_all(bytes).unwrap();
    }
    z.finish().unwrap();
}

// ---------------- 启动 ----------------

/// 默认选项：按仓库的 `run` 找 Java。
fn options() -> jvmbridge::Options {
    let run = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录").join("run");
    jvmbridge::Options { java_dir: run, ..Default::default() }
}

/// 启动的前两步：扫模组目录、桥挑 jar 并让它们注册。`ported` 是有 Rust 移植版的模组 id。
fn load(mods: &Path, ported: &[&str], o: &jvmbridge::Options) -> (Jars, Vec<&'static ModDef>) {
    let mut jars = Jars::scan(mods).expect("扫模组目录");
    let bridged = jvmbridge::load(&mut jars, ported, o);
    (jars, bridged)
}

/// 走完启动以后的样子。
struct Started {
    /// 桥装上的模组。
    bridged: Vec<&'static ModDef>,
    hooks: Arc<Hooks>,
    /// 启动时写的警告和错误。
    log: Vec<String>,
}

impl Started {
    /// 有没有一条日志同时含有 `parts` 的每一个。
    fn logged(&self, parts: &[&str]) -> bool {
        has_line(&self.log, parts)
    }
}

/// 完整的启动（design.md D2），一个 Rust 模组也不装：扫 `<dir>/mods` → 桥 → 检查 → 装 jar 表 → 建注册表并冻结。
/// 一个进程只能成功一次。
fn start(dir: &Path, o: &jvmbridge::Options) -> Result<Started, String> {
    let log = Capture::start();
    let (mut jars, bridged) = load(&dir.join("mods"), &[], o);
    let ids: Vec<&str> = bridged.iter().map(|m| m.id).collect();
    jars.check(&ids, &[]);
    modjar::install(jars)?;
    let env = Env { rules_dir: subdir(dir, "rules") };
    let hooks = modlist::start_with(Some(&[]), &bridged, &env)?;
    Ok(Started { bridged, hooks: Arc::new(hooks), log: log.lines() })
}

/// 共用的装好的世界：真的测试模组 [`TEST_MOD`] 由桥装上，注册表已冻结。同一个进程里第一次调时装，之后都是同一份。
/// 后面的需求（注册、形状、行为）的测试直接调它，再查 `world::blocks::reg()` 或用 `hooks` 建世界。
fn shared() -> &'static Started {
    static S: LazyLock<Started> = LazyLock::new(|| {
        let dir = TempDir::new();
        copy_test_jar(&subdir(&dir.0, "mods"), TEST_MOD);
        start(&dir.0, &options()).unwrap_or_else(|e| panic!("启动失败：{e}"))
    });
    &S
}

// ---------------- 断言 ----------------

/// `lines` 里有没有一条同时含有 `parts` 的每一个。
fn has_line<S: AsRef<str>>(lines: &[S], parts: &[&str]) -> bool {
    lines.iter().any(|l| parts.iter().all(|p| l.as_ref().contains(p)))
}

/// 进程里有没有加载 `jvm.dll`。
fn jvm_dll_loaded() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }
    let name: Vec<u16> = "jvm.dll\0".encode_utf16().collect();
    // SAFETY：name 以 0 结尾，调用期间活着；这个函数只查，不加引用
    !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null()
}

fn assert_jvm_not_started() {
    assert!(!jvmbridge::started(), "JVM 不该启动");
    assert!(jvmbridge::vm_info().is_none(), "JVM 没启动时不该有运行参数");
    assert!(!jvm_dll_loaded(), "进程里不该加载 jvm.dll");
}

/// 注册表里没有命名空间 `ns` 的方块和物品。
fn assert_nothing_registered(ns: &str) {
    let r = world::blocks::reg();
    let blocks: Vec<_> = r.blocks.iter().map(|b| b.ident).filter(|i| i.namespace() == ns).collect();
    let items: Vec<_> = r.items.iter().map(|i| i.ident).filter(|i| i.namespace() == ns).collect();
    assert!(blocks.is_empty() && items.is_empty(), "{ns} 不该注册任何内容，有方块 {blocks:?}、物品 {items:?}");
}

// ---------------- 子进程 ----------------

/// 子进程里的环境变量：要跑的测试名；父进程建好的临时目录。
const CHILD: &str = "RMC_TEST_BRIDGE_CHILD";
const CHILD_DIR: &str = "RMC_TEST_BRIDGE_DIR";
/// 子进程最多跑多久。
const CHILD_LIMIT: Duration = Duration::from_secs(120);

/// 在子进程里跑 `body`，参数是一个空的临时目录。`test` 是调用它的测试函数的名字。
///
/// 父进程把自己这个测试程序再跑一遍、只跑 `test`，等它结束，退出码不是 0 或者超时就失败（报错里有子进程的输出），
/// 最后删掉临时目录，返回子进程 stderr 的各行（日志在里面，带 `警告：`、`错误：` 的级别）。子进程里跑完 `body` 返回 None。
fn in_child(test: &str, body: impl FnOnce(&Path)) -> Option<Vec<String>> {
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

/// 子进程的 stderr 里有一条级别是 `level`（`警告`、`错误`）、含有 `parts` 每一个的日志。在子进程里（None）什么也不查。
fn assert_level(stderr: Option<Vec<String>>, level: &str, parts: &[&str]) {
    let Some(lines) = stderr else { return };
    let head = format!("{level}：");
    let at: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix(&head)).collect();
    assert!(has_line(&at, parts), "应有一条{level}同时含 {parts:?}，子进程的 stderr：{lines:#?}");
}

// ---------------- 哪些 jar 走兼容桥 ----------------

// compat-bridge / 哪些 jar 走兼容桥 / 没移植过的 jar 由桥加载
#[test]
fn unported_jar_is_loaded_by_bridge() {
    in_child("unported_jar_is_loaded_by_bridge", |_| {
        let s = shared();
        assert!(s.bridged.iter().any(|m| m.id == TEST_MOD), "桥应装上 {TEST_MOD}，日志：{:#?}", s.log);
        assert!(jvmbridge::started(), "JVM 应启动了");
        let r = world::blocks::reg();
        assert!(r.find("rmc_test_java:plain").is_some(), "注册表里应有 rmc_test_java:plain，日志：{:#?}", s.log);
        let res = modjar::get().read(TEST_MOD, "assets/rmc_test_java/blockstates/plain.json");
        assert!(res.is_some_and(|b| !b.is_empty()), "应读得到 jar 里 plain 的 blockstates");
    });
}

// compat-bridge / 哪些 jar 走兼容桥 / 有移植版的只读资源
#[test]
fn ported_jar_is_resources_only() {
    in_child("ported_jar_is_resources_only", |dir| {
        let mods = subdir(dir, "mods");
        fake_jar(&mods, "rmc_test_java.jar", TEST_MOD, "");
        let (mut jars, bridged) = load(&mods, &[TEST_MOD], &options());
        assert!(bridged.is_empty(), "有移植版的不该由桥装");
        assert_jvm_not_started();
        jars.check(&[TEST_MOD], &[]);
        let res = jars.read(TEST_MOD, "assets/rmc_test_java/hello.txt");
        assert_eq!(res.as_deref(), Some(&b"hello"[..]), "有移植版的 jar 应照样读资源");
    });
}

// compat-bridge / 哪些 jar 走兼容桥 / 带 Mixin 的跳过
#[test]
fn mixin_jar_is_skipped() {
    // 文件名和 modId 里不带 Mixin 字样，免得断言日志时碰巧对上
    let err = in_child("mixin_jar_is_skipped", |dir| {
        fake_jar(&subdir(dir, "mods"), "rmc_test_mx.jar", "rmc_test_mx", "[[mixins]]\nconfig=\"a.json\"\n");
        let s = start(dir, &options()).unwrap_or_else(|e| panic!("应照常启动：{e}"));
        assert!(s.logged(&["rmc_test_mx.jar", "Mixin"]), "应有一条含文件名和 Mixin 的警告：{:#?}", s.log);
        assert!(s.bridged.is_empty(), "带 Mixin 的不该由桥装");
        assert_nothing_registered("rmc_test_mx");
        assert_jvm_not_started();
    });
    assert_level(err, "警告", &["rmc_test_mx.jar", "Mixin"]);
}

// compat-bridge / 哪些 jar 走兼容桥 / 没有要跑的 jar 不启动 JVM
#[test]
fn no_jar_no_jvm() {
    in_child("no_jar_no_jvm", |dir| {
        let (jars, bridged) = load(&subdir(dir, "mods"), &[], &options());
        assert!(jars.jars.is_empty() && bridged.is_empty(), "空目录里不该有模组");
        assert_jvm_not_started();
    });
}

// compat-bridge / 哪些 jar 走兼容桥 / 关掉 Java 模组
#[test]
fn no_java_flag() {
    let err = in_child("no_java_flag", |dir| {
        fake_jar(&subdir(dir, "mods"), "rmc_test_java.jar", TEST_MOD, "");
        let o = jvmbridge::Options { no_java: true, ..options() };
        let s = start(dir, &o).unwrap_or_else(|e| panic!("应照常启动：{e}"));
        assert_jvm_not_started();
        assert!(world::blocks::reg().find("rmc_test_java:plain").is_none(), "不该有 rmc_test_java:plain");
        assert_nothing_registered(TEST_MOD);
        assert!(s.logged(&["rmc_test_java.jar"]), "应有一条含文件名的警告：{:#?}", s.log);
    });
    assert_level(err, "警告", &["rmc_test_java.jar"]);
}

// ---------------- Java 运行时和 JVM 参数 ----------------

// compat-bridge / Java 运行时和 JVM 参数 / 找不到 Java 25
#[test]
fn java_not_found() {
    let err = in_child("java_not_found", |dir| {
        fake_jar(&subdir(dir, "mods"), "rmc_test_java.jar", TEST_MOD, "");
        // 一个是空目录，一个不存在
        let homes = vec![subdir(dir, "home-empty"), dir.join("home-missing")];
        let o = jvmbridge::Options { homes: Some(homes.clone()), ..options() };
        let s = start(dir, &o).unwrap_or_else(|e| panic!("找不到 Java 也应照常启动：{e}"));
        // 需求正文：写明要 Java 25 和找过的位置
        let (a, b) = (homes[0].display().to_string(), homes[1].display().to_string());
        assert!(s.logged(&["Java 25", "rmc_test_java.jar", &a, &b]), "应有一条含 Java 25、文件名和找过的位置的错误：{:#?}", s.log);
        assert!(s.bridged.is_empty(), "没有 Java 时桥不该装上模组");
        assert_nothing_registered(TEST_MOD);
        assert_jvm_not_started();
    });
    assert_level(err, "错误", &["Java 25", "rmc_test_java.jar"]);
}

// compat-bridge / Java 运行时和 JVM 参数 / 版本太旧的不用
#[test]
fn old_java_is_refused() {
    let err = in_child("old_java_is_refused", |dir| {
        let mods = subdir(dir, "mods");
        fake_jar(&mods, "rmc_test_java.jar", TEST_MOD, "");
        let home = subdir(dir, "home-old");
        std::fs::write(home.join("release"), "IMPLEMENTOR=\"x\"\nJAVA_VERSION=\"17.0.9\"\n").unwrap();
        // 放一个假的 jvm.dll，不用它的原因就只能是版本
        std::fs::write(subdir(&home, "bin/server").join("jvm.dll"), b"x").unwrap();
        let o = jvmbridge::Options { homes: Some(vec![home.clone()]), ..options() };
        let log = Capture::start();
        let (jars, bridged) = load(&mods, &[], &o);
        // 临时目录的名字里有进程号，可能碰巧有 17，先去掉
        let path = home.display().to_string();
        let lines: Vec<String> = log.lines().iter().map(|l| l.replace(&path, "")).collect();
        assert!(has_line(&lines, &["Java 25", "rmc_test_java.jar", "17"]), "应有一条写明版本是 17 的错误：{lines:#?}");
        assert!(bridged.is_empty() && jars.by_mod(TEST_MOD).is_none(), "应当作没找到 Java，跳过这个 jar");
        assert_jvm_not_started();
    });
    assert_level(err, "错误", &["Java 25", "rmc_test_java.jar"]);
}

// compat-bridge / Java 运行时和 JVM 参数 / 参数是收紧过的
#[test]
fn jvm_args_are_tight() {
    in_child("jvm_args_are_tight", |dir| {
        let mods = subdir(dir, "mods");
        copy_test_jar(&mods, TEST_MOD);
        let log = Capture::start();
        load(&mods, &[], &options());
        assert!(jvmbridge::started(), "JVM 应启动了：{:#?}", log.lines());
        // 顺便确认查 jvm.dll 的办法有效，"没有加载"的断言才算数
        assert!(jvm_dll_loaded(), "JVM 启动后应查得到 jvm.dll");
        let i = jvmbridge::vm_info().expect("JVM 启动后应有运行参数");
        assert!(i.max_memory > 0 && i.max_memory <= 64 << 20, "堆上限应不超过 64 MB，是 {} 字节", i.max_memory);
        let mut gc = i.collectors.clone();
        gc.sort();
        assert_eq!(gc, ["Copy", "MarkSweepCompact"], "应只用串行垃圾回收");
        assert!(i.args.iter().any(|a| a == "-XX:TieredStopAtLevel=1"), "应只用 C1 编译，参数是 {:?}", i.args);
    });
}

// game-directory / 兼容桥的 Java 跟着游戏目录 / 游戏目录里写了 Java（openspec 变更 launcher-support）
#[test]
fn java_is_found_in_the_game_dir() {
    // 要改环境变量，所以在子进程里：那里只跑这一个测试
    in_child("java_is_found_in_the_game_dir", |dir| {
        let (game, j) = (subdir(dir, "game"), dir.join("J"));
        std::fs::write(game.join("java-home.txt"), format!("{}\n", j.display())).unwrap();
        let found = || -> Vec<PathBuf> { jvmbridge::java_home::places(&game).into_iter().map(|p| p.dir).collect() };

        // SAFETY: 子进程里只有这个测试，没有别的线程在读写环境变量
        unsafe {
            std::env::remove_var("RMC_JAVA_HOME");
            std::env::remove_var("JAVA_HOME");
        }
        assert_eq!(found(), [j.clone(), game.join("jre")], "先是 java-home.txt 里写的，再是游戏目录里的 jre");

        // 需求正文：四处的先后次序
        let (first, last) = (dir.join("R"), dir.join("H"));
        // SAFETY: 同上
        unsafe {
            std::env::set_var("RMC_JAVA_HOME", &first);
            std::env::set_var("JAVA_HOME", &last);
        }
        assert_eq!(found(), [first, j, game.join("jre"), last]);
    });
}

// ---------------- 建局和操作 ----------------
//
// 测试世界 y < 64 是石头，玩家站在 (0.5, 64, 0.5)；方块都放在 [`P`] 附近，不碰到玩家。

/// 放测试方块的格子，下面是石头。
const P: IVec3 = IVec3::new(5, 64, 5);

/// 用共用的装好的世界建一局。
fn game() -> Game {
    Game::with_hooks(shared().hooks.clone(), 1)
}

/// 方块 `name` 的默认状态。先装好再取注册表：反过来全局注册表会自动装成没有模组的。
fn state(name: &str) -> BlockId {
    shared();
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}，启动日志：{:#?}", shared().log))
}

/// 手里拿 `n` 个 `name`。
fn hold(name: &str, n: u8) -> Slot {
    shared();
    Some(Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}，启动日志：{:#?}", shared().log)))
}

/// `p` 这一格的属性 `prop`。
fn prop(g: &Game, p: IVec3, prop: &str) -> Option<&'static str> {
    reg().get(g.world.block(p), prop)
}

/// `p` 这一格是不是方块 `name`（不管状态）。
fn is_block(g: &Game, p: IVec3, name: &str) -> bool {
    reg().same_block(g.world.block(p), state(name))
}

/// `p` 这一格完整的样子，报错用。
fn show(g: &Game, p: IVec3) -> String {
    reg().full_id(g.world.block(p))
}

/// 把 `name` 放到 `p`（点下面那格的顶面），确认真的放下了。
fn put(g: &mut Game, name: &str, p: IVec3) {
    let r = g.place(state(name), p - IVec3::Y);
    assert_eq!(r.map(|r| r.0), Some(p), "{name} 应放到 {p}");
    assert!(is_block(g, p, name), "{p} 应是 {name}，是 {}", show(g, p));
}

/// 右键 `p` 的 `face` 面正中（按整格算），手里的东西用 `g.held`、`g.offhand`。先清掉以前的事件。
fn click(g: &mut Game, p: IVec3, face: usize) {
    g.lv.events.clear();
    let point = p.as_dvec3() + DVec3::splat(0.5) + sim::place::vec(face).as_dvec3() * 0.5;
    let fired = g.right_click(p, face, point);
    assert!(!fired.cancelled, "没有模组取消右键");
}

/// 声音的名字，去掉 `minecraft:`（不写命名空间就是它）。
fn plain_sound(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// 到现在为止的声音的名字。
fn sound_names(g: &Game) -> Vec<String> {
    g.sounds().iter().map(|s| plain_sound(&s.0).to_string()).collect()
}

/// `p` 周围 5×5×5 格的状态。
fn around(g: &Game, p: IVec3) -> Vec<BlockId> {
    let r = -2..=2;
    r.clone().flat_map(|x| r.clone().flat_map(move |y| (-2..=2).map(move |z| IVec3::new(x, y, z)))).map(|d| g.world.block(p + d)).collect()
}

/// 盒子盖住的区域：一格切成 16×16×16 小格，每个小格的中心在不在里面。盒子怎么拆不影响结果。
fn covered(boxes: &[Box6]) -> Vec<bool> {
    let c = |i: usize| (i as f32 + 0.5) / 16.0;
    (0..4096)
        .map(|i| {
            let q = [c(i % 16), c(i / 16 % 16), c(i / 256)];
            boxes.iter().any(|b| (0..3).all(|k| b[k] < q[k] && q[k] < b[k + 3]))
        })
        .collect()
}

/// 方块 `name` 的全部状态。
fn states(name: &str) -> std::ops::Range<BlockId> {
    state(name);
    let b = reg().find(name).unwrap();
    b.base..b.base + b.count
}

// ---------------- Java 模组注册内容 ----------------

// compat-bridge / Java 模组注册内容 / 方块和属性
#[test]
fn block_and_properties() {
    let base = state("rmc_test_java:lamp");
    let r = reg();
    let b = r.block(base);
    assert_eq!(b.ident.as_str(), "rmc_test_java:lamp");
    assert_eq!(b.count, 8, "应有 8 个状态");
    let mut props: Vec<_> = b
        .props
        .iter()
        .map(|p| {
            let mut v = p.values.clone();
            v.sort();
            (p.name, v)
        })
        .collect();
    props.sort();
    assert_eq!(props, [("facing", vec!["east", "north", "south", "west"]), ("lit", vec!["false", "true"])]);
    assert_eq!((r.get(base, "facing"), r.get(base, "lit")), (Some("north"), Some("false")), "默认状态应是 facing=north,lit=false");
    assert_eq!((b.hardness, b.resistance), (2.5, 6.0), "硬度、抗爆");
    assert!(b.needs_tool, "应要对的工具");
    // plain 没写 requiresCorrectToolForDrops
    assert!(!r.block(state("rmc_test_java:plain")).needs_tool, "plain 不该要对的工具");
}

// compat-bridge / Java 模组注册内容 / 物品和分页
#[test]
fn items_and_tab() {
    let mut g = game();
    let r = reg();
    for name in ["rmc_test_java:lamp", "rmc_test_java:plain", "rmc_test_java:tool"] {
        let id = r.item(name).unwrap_or_else(|| panic!("应有物品 {name}"));
        assert_eq!(r.item_ident(id).unwrap().as_str(), name);
    }
    let tool = r.item("rmc_test_java:tool").unwrap();
    assert_eq!(sim::item::max_stack(tool), 16, "tool 最多叠 16 个");
    assert!(r.as_block(tool).is_none(), "tool 不是方块");

    g.held = hold("rmc_test_java:lamp", 1);
    click(&mut g, P - IVec3::Y, UP);
    assert!(is_block(&g, P, "rmc_test_java:lamp"), "拿着 lamp 物品放下去应是 lamp，是 {}", show(&g, P));

    let tab = r.mod_tabs.iter().find(|t| t.id.as_str() == "rmc_test_java:tab").expect("应有分页 rmc_test_java:tab");
    let list: Vec<&str> = r.tabs[tab.index].iter().map(|&i| r.items[i as usize].ident.as_str()).collect();
    assert_eq!(list, ["rmc_test_java:tool", "rmc_test_java:plain", "rmc_test_java:lamp"], "分页里的物品和顺序");
}

// compat-bridge / Java 模组注册内容 / 复制原版方块的属性
#[test]
fn copies_vanilla_properties() {
    let (trap, plain) = (state("rmc_test_java:trap"), state("rmc_test_java:plain"));
    let r = reg();
    let (trap, plain, oak) = (r.block(trap), r.block(plain), r.find("minecraft:oak_trapdoor").expect("原版 oak_trapdoor"));
    // 和没复制的方块不一样，下面的相同才说明是复制来的
    assert_ne!(plain.hardness, oak.hardness);
    assert_ne!(plain_sound(plain.sounds[0]), plain_sound(oak.sounds[0]));
    assert_eq!(trap.hardness, oak.hardness, "硬度");
    assert_eq!(trap.resistance, oak.resistance, "抗爆");
    assert_eq!(plain_sound(trap.sounds[0]), plain_sound(oak.sounds[0]), "破坏声音");
}

// compat-bridge / Java 模组注册内容 / 一个模组出错不影响别的
#[test]
fn throwing_mod_does_not_affect_others() {
    const THROWS: &str = "rmc_test_throws";
    let err = in_child("throwing_mod_does_not_affect_others", |dir| {
        let mods = subdir(dir, "mods");
        copy_test_jar(&mods, TEST_MOD);
        copy_test_jar(&mods, THROWS);
        let s = start(dir, &options()).unwrap_or_else(|e| panic!("一个模组出错也应启动成功：{e}"));
        assert!(s.logged(&["rmc_test_throws.jar", "IllegalStateException"]), "应有一条含文件名和异常类名的错误：{:#?}", s.log);
        assert!(reg().find("rmc_test_throws:never").is_none(), "出错的模组登记过的方块也不该注册");
        assert_nothing_registered(THROWS);
        assert!(reg().find("rmc_test_java:plain").is_some(), "别的模组应照常注册，日志：{:#?}", s.log);
        assert_eq!(s.bridged.iter().map(|m| m.id).collect::<Vec<_>>(), [TEST_MOD], "桥装上的模组");
    });
    assert_level(err, "错误", &["rmc_test_throws.jar", "IllegalStateException"]);
}

// ---------------- 形状在注册时算好 ----------------

// compat-bridge / 形状在注册时算好 / 每个状态的形状
#[test]
fn shape_of_every_state() {
    let on = covered(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0]]);
    // Block.box(0,0,0,16,2,16) 和 Block.box(6,2,6,10,10,10)
    let off = covered(&[[0.0, 0.0, 0.0, 1.0, 0.125, 1.0], [0.375, 0.125, 0.375, 0.625, 0.625, 0.625]]);
    assert_ne!(on, off);
    let ids = states("rmc_test_java:lamp");
    let r = reg();
    let mut seen = [0, 0];
    for id in ids {
        let lit = r.is(id, "lit", "true");
        seen[lit as usize] += 1;
        let want = if lit { &on } else { &off };
        assert!(covered(r.outline(id)) == *want, "{} 的轮廓不对：{:?}", r.full_id(id), r.outline(id));
        // 没重写 getCollisionShape，26.3 的默认实现返回 getShape
        assert!(covered(r.collision(id)) == *want, "{} 的碰撞不对：{:?}", r.full_id(id), r.collision(id));
    }
    assert_eq!(seen, [4, 4], "lit 是 false、true 的状态各 4 个");
}

// compat-bridge / 形状在注册时算好 / 查形状不进 JVM
#[test]
fn shape_queries_stay_out_of_jvm() {
    in_child("shape_queries_stay_out_of_jvm", |_| {
        let mut g = game();
        put(&mut g, "rmc_test_java:lamp", P);
        let r = reg();
        let ids: Vec<BlockId> = r.blocks.iter().filter(|b| b.ident.namespace() == TEST_MOD).flat_map(|b| b.base..b.base + b.count).collect();
        assert!(ids.len() >= 8, "测试模组至少有 lamp 的 8 个状态");

        let before = jvmbridge::upcalls();
        let mut boxes = 0;
        for i in 0..1000 {
            let id = ids[i % ids.len()];
            boxes += r.collision(id).len() + r.outline(id).len();
        }
        assert!(boxes > 0, "查到的形状不该全是空的");
        // 从正上方往下看，应打在 lamp 中间那个盒子的顶上（10/16 高），说明射线用的是它的形状
        let hit = sim::collide::pick_block(&g.world, P.as_dvec3() + DVec3::new(0.5, 3.0, 0.5), DVec3::NEG_Y, 5.0).expect("射线应打中");
        assert_eq!(hit.pos, P, "射线应打中 lamp");
        assert!((hit.point.y - (P.y as f64 + 0.625)).abs() < 1e-4, "应打在 10/16 高处，是 {}", hit.point.y);
        assert_eq!(jvmbridge::upcalls(), before, "查形状不该进 JVM");

        // 会进 JVM 的操作计数要变，上面的"没有增加"才算数
        click(&mut g, P, UP);
        assert!(jvmbridge::upcalls() > before, "右键 lamp 应进 JVM");
    });
}

// ---------------- 方块行为回调到 Java ----------------

// compat-bridge / 方块行为回调到 Java / 放置时的状态
#[test]
fn placement_state() {
    // 场景是朝南；north 正好也是默认值，另外三个方向一起查，才知道不是没调到 Java
    for (yaw, look, facing) in [(0.0, "南", "north"), (90.0, "西", "east"), (180.0, "北", "south"), (270.0, "东", "west")] {
        let mut g = game();
        g.player.y_rot = yaw;
        g.held = hold("rmc_test_java:lamp", 1);
        click(&mut g, P - IVec3::Y, UP);
        assert!(is_block(&g, P, "rmc_test_java:lamp"), "应放下 lamp，是 {}", show(&g, P));
        assert_eq!(prop(&g, P, "facing"), Some(facing), "玩家朝{look}放");
    }
}

// compat-bridge / 方块行为回调到 Java / 右键
#[test]
fn right_click_lamp() {
    let mut g = game();
    put(&mut g, "rmc_test_java:lamp", P);
    assert_eq!(prop(&g, P, "lit"), Some("false"));
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "lit"), Some("true"), "右键后应点亮");
    assert_eq!(sound_names(&g), ["block.lever.click"], "应有一个声音事件");

    // 主手空、副手拿石头：主手那一下算已处理，就轮不到副手放石头
    g.offhand = hold("stone", 1);
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "lit"), Some("false"), "再右键应换回来");
    assert_eq!(g.world.block(P + IVec3::Y), AIR, "右键已处理，副手的石头不该放下去");
    assert_eq!(g.offhand, hold("stone", 1));
}

// compat-bridge / 方块行为回调到 Java / 形状更新和连动
#[test]
fn column_connects() {
    let mut g = game();
    let at = [P, P + IVec3::Y, P + IVec3::Y * 2];
    for p in at {
        put(&mut g, "rmc_test_java:column", p);
    }
    assert_eq!(at.map(|p| prop(&g, p, "part")), [Some("bottom"), Some("middle"), Some("top")], "从下到上");
    assert!(g.dig(at[1]), "应挖得掉中间一个");
    assert_eq!(g.world.block(at[1]), AIR);
    assert_eq!([at[0], at[2]].map(|p| prop(&g, p, "part")), [Some("single"); 2], "拆掉中间一个后");
}

// compat-bridge / 方块行为回调到 Java / 计划刻
#[test]
fn scheduled_tick() {
    let mut g = game();
    put(&mut g, "rmc_test_java:timer", P);
    g.tick(4);
    assert!(is_block(&g, P, "rmc_test_java:timer"), "第 4 刻应还是 timer，是 {}", show(&g, P));
    g.tick(1);
    assert!(is_block(&g, P, "rmc_test_java:plain"), "第 5 刻应是 plain，是 {}", show(&g, P));
}

// compat-bridge / 方块行为回调到 Java / 工具磨损
#[test]
fn tool_wears() {
    let mut g = game();
    assert_eq!(g.player.mode, sim::player::GameMode::Survival, "要在生存模式");
    put(&mut g, "rmc_test_java:carved", P);
    assert_eq!(prop(&g, P, "carved"), Some("false"));
    g.held = hold("iron_pickaxe", 1);
    assert_eq!(g.held.clone().unwrap().damage, 0, "镐是新的");
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "carved"), Some("true"), "拿镐右键应换状态");
    let pick = g.held.expect("镐还在手里");
    assert_eq!((pick.name(), pick.damage), ("iron_pickaxe", 1), "镐的耐久应少 1");
    g.held = None;
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "carved"), Some("true"), "空手右键状态不该变");
}

// compat-bridge / 方块行为回调到 Java / 没重写的不进 JVM
#[test]
fn plain_stays_out_of_jvm() {
    in_child("plain_stays_out_of_jvm", |_| {
        let mut g = game();
        let before = jvmbridge::upcalls();
        g.held = hold("rmc_test_java:plain", 1);
        click(&mut g, P - IVec3::Y, UP);
        assert!(is_block(&g, P, "rmc_test_java:plain"), "应放下 plain，是 {}", show(&g, P));
        g.held = None;
        // 副手的石头放下去了，说明右键真的问过 plain、它没有处理
        g.offhand = hold("stone", 1);
        click(&mut g, P, UP);
        assert!(is_block(&g, P + IVec3::Y, "stone"), "plain 不处理右键，副手的石头应放在上面");
        g.offhand = None;
        assert!(g.dig(P), "应挖得掉 plain");
        assert_eq!(g.world.block(P), AIR);
        assert_eq!(jvmbridge::upcalls(), before, "放下、右键、拆掉 plain 都不该进 JVM");

        // 同样的操作换成 lamp 计数要变，上面的"没有增加"才算数
        put(&mut g, "rmc_test_java:lamp", P);
        let placed = jvmbridge::upcalls();
        assert!(placed > before, "放 lamp 应进 JVM");
        click(&mut g, P, N);
        assert!(jvmbridge::upcalls() > placed, "右键 lamp 应进 JVM");
    });
}

/// 日志里 `probe` 的 `method` 各次的坐标（测试模组写成 `probe <方法名> x,y,z`）。
fn probed(log: &Capture, method: &str) -> Vec<IVec3> {
    let head = format!("probe {method} ");
    let lines = log.lines();
    let at = lines.iter().filter_map(|l| l.split_once(head.as_str()));
    at.map(|(_, xyz)| {
        let v: Vec<i32> = xyz.trim().split(',').map(|n| n.parse().unwrap_or_else(|_| panic!("坐标读不懂：{xyz}"))).collect();
        IVec3::new(v[0], v[1], v[2])
    })
    .collect()
}

// compat-bridge / 方块行为回调到 Java
// 需求正文：setPlacedBy、neighborChanged、affectNeighborsAfterRemoval 在对应时机调到 Java
#[test]
fn placed_neighbor_and_removal_callbacks() {
    in_child("placed_neighbor_and_removal_callbacks", |_| {
        let mut g = game();
        let log = Capture::start();
        put(&mut g, "rmc_test_java:probe", P);
        assert_eq!(probed(&log, "setPlacedBy"), [P], "放下时调一次，日志：{:#?}", log.lines());
        assert!(probed(&log, "affectNeighborsAfterRemoval").is_empty(), "还没拆");

        // 每一步换一个新的收集器，只看这一步写的
        let log = Capture::start();
        put(&mut g, "stone", P + IVec3::X);
        let at = probed(&log, "neighborChanged");
        assert!(!at.is_empty() && at.iter().all(|p| *p == P), "旁边放方块时应调到，坐标是 probe 自己的：{at:?}");
        assert!(probed(&log, "setPlacedBy").is_empty(), "放的不是 probe");

        let log = Capture::start();
        assert!(g.dig(P), "应挖得掉 probe");
        assert_eq!(g.world.block(P), AIR);
        assert_eq!(probed(&log, "affectNeighborsAfterRemoval"), [P], "拆掉时调一次，日志：{:#?}", log.lines());
    });
}

// compat-bridge / 方块行为回调到 Java
// 需求正文：randomTick 在对应时机调到 Java
#[test]
fn random_tick_callback() {
    in_child("random_tick_callback", |_| {
        let mut g = game();
        // x、z 在 16..32，y 在 64..80，离玩家一个区块
        let section = IVec3::new(1, 4, 1);
        g.fill_section(section, state("rmc_test_java:probe"));
        let log = Capture::start();
        // 每刻在区段里随机挑 3 格，整个区段都是 probe，挑哪格都中：漏不掉，不靠概率
        g.tick(5);
        let at = probed(&log, "randomTick");
        assert!(!at.is_empty(), "随机刻应调到 Java，日志：{:#?}", log.lines());
        assert!(at.iter().all(|p| *p >> 4 == section), "坐标应在填满的区段里：{at:?}");
        // 15 次全挑中同一格的可能是 4096 的 -14 次方
        assert!(at.iter().any(|p| *p != at[0]), "坐标应是各次挑中的那一格：{at:?}");
    });
}

// ---------------- 继承原版方块类 ----------------

// compat-bridge / 继承原版方块类 / 直接用原版类
#[test]
fn vanilla_trapdoor_class() {
    for face in [N, S, W, E] {
        let mut g = game();
        g.world.set(P, state("stone"));
        g.held = hold("rmc_test_java:trap", 1);
        let side = sim::place::vec(face);
        // 侧面的上半部分
        let point = P.as_dvec3() + DVec3::new(0.5, 0.75, 0.5) + side.as_dvec3() * 0.5;
        g.right_click(P, face, point);
        let at = P + side;
        assert!(is_block(&g, at, "rmc_test_java:trap"), "应放下 trap，是 {}", show(&g, at));
        assert_eq!((prop(&g, at, "half"), prop(&g, at, "facing"), prop(&g, at, "open")), (Some("top"), Some(DIR_NAMES[face]), Some("false")));
        g.held = None;
        click(&mut g, at, DOWN);
        assert_eq!(prop(&g, at, "open"), Some("true"), "空手右键应打开");
        assert_eq!(sound_names(&g), ["block.wooden_trapdoor.open"]);
    }
}

// compat-bridge / 继承原版方块类 / 直接用原版类
// 场景的最后一句：每个状态的轮廓和原版 oak_trapdoor 相同
#[test]
fn vanilla_trapdoor_outlines() {
    let trap = state("rmc_test_java:trap");
    let r = reg();
    let oak = states("minecraft:oak_trapdoor");
    assert_eq!(states("rmc_test_java:trap").len(), oak.len(), "状态数应和原版相同");
    for o in oak {
        let t = r.copy_props(o, trap);
        for p in &r.block(o).props {
            assert_eq!(r.get(t, p.name), r.get(o, p.name), "trap 应有属性 {} 和同样的取值", p.name);
        }
        assert!(covered(r.outline(t)) == covered(r.outline(o)), "{} 的轮廓 {:?} 应和 {} 的 {:?} 相同", r.full_id(t), r.outline(t), r.full_id(o), r.outline(o));
    }
}

// compat-bridge / 继承原版方块类 / 手打不开的
#[test]
fn iron_trapdoor_needs_redstone() {
    let mut g = game();
    put(&mut g, "rmc_test_java:trap_iron", P);
    assert_eq!(prop(&g, P, "open"), Some("false"));
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "open"), Some("false"), "空手打不开");
    put(&mut g, "redstone_block", P + IVec3::X);
    assert_eq!(prop(&g, P, "open"), Some("true"), "旁边放红石块后应打开");
}

// compat-bridge / 继承原版方块类 / 重写以后调 super
#[test]
fn override_calls_super() {
    in_child("override_calls_super", |_| {
        let mut g = game();
        put(&mut g, "rmc_test_java:trap_counted", P);
        assert_eq!(prop(&g, P, "open"), Some("false"));
        let log = Capture::start();
        // 测试模组每次右键把计数写成一条警告
        let counts = || log.lines().into_iter().filter_map(|l| l.split_once("trap_counted 计数 ").map(|x| x.1.trim().to_string())).collect::<Vec<_>>();
        click(&mut g, P, UP);
        assert_eq!(prop(&g, P, "open"), Some("true"), "第一次应打开，日志：{:#?}", log.lines());
        assert_eq!(counts(), ["1"]);
        click(&mut g, P, UP);
        assert_eq!(prop(&g, P, "open"), Some("false"), "第二次应关上，日志：{:#?}", log.lines());
        assert_eq!(counts(), ["1", "2"], "右键两次计数应是 2");
    });
}

// compat-bridge / 继承原版方块类 / 台阶叠成双层
#[test]
fn slabs_stack() {
    let mut g = game();
    g.held = hold("rmc_test_java:slab", 2);
    click(&mut g, P - IVec3::Y, UP);
    assert!(is_block(&g, P, "rmc_test_java:slab"), "应放下 slab，是 {}", show(&g, P));
    assert_eq!(prop(&g, P, "type"), Some("bottom"));
    // 下半台阶的顶面在半格高
    g.right_click(P, UP, P.as_dvec3() + DVec3::new(0.5, 0.5, 0.5));
    assert!(is_block(&g, P, "rmc_test_java:slab"), "还应是 slab，是 {}", show(&g, P));
    assert_eq!(prop(&g, P, "type"), Some("double"));
    assert_eq!(g.world.block(P + IVec3::Y), AIR, "不该放到上面一格");
}

// ---------------- 回调出错不影响游戏 ----------------

// compat-bridge / 回调出错不影响游戏 / 右键时抛异常
#[test]
fn exception_in_right_click() {
    let err = in_child("exception_in_right_click", |_| {
        let mut g = game();
        put(&mut g, "rmc_test_java:broken", P);
        let log = Capture::start();
        let errors = || log.lines().into_iter().filter(|l| l.contains("rmc_test_java:broken") && l.contains("RuntimeException")).collect::<Vec<_>>();
        let before = around(&g, P);
        for i in 1..=3 {
            click(&mut g, P, UP);
            assert!(around(&g, P) == before, "第 {i} 次右键后世界不该变");
            // 第一次就该写，说明右键真的走到了 Java
            assert_eq!(errors().len(), 1, "第 {i} 次右键后应只有 1 条错误：{:#?}", log.lines());
        }
        // 需求正文：错误里还要有方法名
        assert!(errors()[0].contains("useWithoutItem"), "错误里应有方法名：{:?}", errors());

        // 没有处理：主手空、副手拿石头，每次都轮到副手把石头放下去
        for face in [UP, N, E] {
            g.offhand = hold("stone", 1);
            click(&mut g, P, face);
            assert!(is_block(&g, P + sim::place::vec(face), "stone"), "broken 不该算处理了右键，副手的石头应放下去");
            assert!(is_block(&g, P, "rmc_test_java:broken"));
        }
        assert_eq!(errors().len(), 1, "同一个方块的同一个方法只写一次：{:#?}", log.lines());

        // 游戏继续，别的方块照常
        g.offhand = None;
        let q = P + IVec3::new(0, 0, 4);
        put(&mut g, "rmc_test_java:lamp", q);
        click(&mut g, q, UP);
        assert_eq!(prop(&g, q, "lit"), Some("true"), "出错以后别的方块应照常右键");
    });
    assert_level(err, "错误", &["rmc_test_java:broken", "useWithoutItem", "RuntimeException"]);
}

// compat-bridge / 回调出错不影响游戏
// 需求正文：找不到类也按没重写这个方法处理，写一条含方块 id、方法名、异常类名的错误，只写一次
#[test]
fn missing_class_in_right_click() {
    const PARTS: [&str; 3] = ["rmc_test_java:missing", "useWithoutItem", "NoClassDefFoundError"];
    let err = in_child("missing_class_in_right_click", |_| {
        let mut g = game();
        put(&mut g, "rmc_test_java:missing", P);
        let log = Capture::start();
        // 只按方块 id 数：第二次换了异常类名再写一条也算多写
        let errors = || log.lines().into_iter().filter(|l| l.contains(PARTS[0])).collect::<Vec<_>>();
        let before = around(&g, P);
        for i in 1..=3 {
            click(&mut g, P, UP);
            assert!(around(&g, P) == before, "第 {i} 次右键后世界不该变");
            assert_eq!(errors().len(), 1, "第 {i} 次右键后应只有 1 条错误：{:#?}", log.lines());
        }
        assert!(has_line(&errors(), &PARTS), "错误里应有方块 id、方法名、异常类名：{:?}", errors());

        // 按没重写处理：轮到副手把石头放下去
        g.offhand = hold("stone", 1);
        click(&mut g, P, UP);
        assert!(is_block(&g, P + IVec3::Y, "stone"), "missing 不该算处理了右键，副手的石头应放下去");
        assert_eq!(errors().len(), 1, "只写一次：{:#?}", log.lines());
    });
    assert_level(err, "错误", &PARTS);
}

// ---------------- Java 写的自测 ----------------

/// 编 `tools/链接检查/` 里的 `files`（第一个是主类，`with_bridge` 时带上编好的桥），跑起来，退出码要是 0。
/// 源文件复制成临时目录再用：原来的目录名有中文，系统编码不是中文时 java 的命令行认不得。
fn java_self_test(files: &[&str], with_bridge: bool, args: &[&Path]) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let home = jvmbridge::java_home::find(&jvmbridge::java_home::places(&root.join("run")), "bin/javac.exe").unwrap_or_else(|e| panic!("要 JDK 25，找过：{e}"));
    let dir = TempDir::new();
    let run = |exe: &str, args: &[&std::ffi::OsStr]| {
        let out = Command::new(home.join("bin").join(exe)).args(["-J-Dstdout.encoding=UTF-8", "-J-Dstderr.encoding=UTF-8"].iter().filter(|_| exe == "javac.exe")).args(args).stdin(Stdio::null()).output();
        let out = out.unwrap_or_else(|e| panic!("跑不起 {exe}：{e}"));
        let (o, e) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert_eq!(out.status.code(), Some(0), "{exe} {files:?} 失败\n{o}\n{e}");
    };
    let bridge = Path::new(env!("OUT_DIR")).join("bridge.zip");
    let mut cp = dir.0.clone().into_os_string();
    if with_bridge {
        cp.push(";");
        cp.push(&bridge);
    }
    let mut compile: Vec<std::ffi::OsString> = vec!["-encoding".into(), "UTF-8".into(), "-cp".into(), cp.clone(), "-d".into(), dir.0.clone().into()];
    for f in files {
        let to = dir.0.join(f);
        std::fs::copy(root.join("tools/链接检查").join(f), &to).unwrap_or_else(|e| panic!("复制不了 {f}：{e}"));
        compile.push(to.into());
    }
    run("javac.exe", &compile.iter().map(|s| s.as_os_str()).collect::<Vec<_>>());
    let main = files[0].trim_end_matches(".java");
    let mut java: Vec<&std::ffi::OsStr> = ["-Dstdout.encoding=UTF-8", "-Dstderr.encoding=UTF-8", "-cp"].map(|s| s.as_ref()).to_vec();
    java.extend([cp.as_os_str(), main.as_ref()]);
    java.extend(args.iter().map(|p| p.as_os_str()));
    run("java.exe", &java);
}

// compat-bridge / 链接检查 / 缺了会报
#[test]
fn link_check_reports_missing() {
    java_self_test(&["LinkCheckTest.java", "LinkCheck.java"], false, &[]);
}

// 桥里的形状运算和逐个小格子算的一样
#[test]
fn java_shapes_self_test() {
    java_self_test(&["ShapesTest.java"], true, &[]);
}

// 桥里的原版方块类和原版 26.3 的数据一样：属性、默认值、每个状态的形状、碰撞、挡光、支撑面
#[test]
fn java_block_shapes_self_test() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().join("crates/world/data/blocks.bin");
    java_self_test(&["BlockShapesTest.java"], true, &[&data]);
}
