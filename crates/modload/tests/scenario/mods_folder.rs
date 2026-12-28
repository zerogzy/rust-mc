//! 场景测试：按模组目录装卸（openspec 变更 mods-folder-toggle，`mod-loading`「模组目录决定装哪些」「少了依赖时写明补什么」
//! 「测试时只装一部分模组」，`compat-bridge`「哪些 jar 走兼容桥」）。
//!
//! 装哪些由 `modload::pick` 定，它不碰注册表，多数场景直接调它。真的走完 `modload::load` 的在子进程里跑（注册表、jar 表
//! 一个进程只能装一次）。jar 都是在 `rmc-test-` 临时目录里现场拼的，只有 `neoforge.mods.toml`，要让桥看上的多一个带 `@Mod` 的类。

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use world::log::Capture;

/// `rmc-test-<进程号>-<序号>-modsfolder`，丢掉时删。
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-modsfolder", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(name), bytes).unwrap_or_else(|e| panic!("写 {name}：{e}"));
    }

    fn remove(&self, name: &str) {
        std::fs::remove_file(self.0.join(name)).unwrap_or_else(|e| panic!("删 {name}：{e}"));
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 一个 jar：`neoforge.mods.toml` 里依次写着 `ids`，另加 `more` 里的条目。
fn jar(ids: &[&str], more: &[(&str, &[u8])]) -> Vec<u8> {
    let toml: String = ids.iter().map(|id| format!("[[mods]]\nmodId=\"{id}\"\nversion=\"0.0.1\"\n")).collect();
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [("META-INF/neoforge.mods.toml", toml.as_bytes())].iter().chain(more) {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip").into_inner()
}

/// 桥会看上的类：常量池里有 `@Mod`。
const MOD_CLASS: (&str, &[u8]) = ("rmctest/Main.class", b"\xca\xfe\xba\xbeLnet/neoforged/fml/common/Mod;");

#[track_caller]
fn picked(dir: &Path, only: Option<&[&str]>) -> Vec<&'static str> {
    modload::pick(dir, only).unwrap_or_else(|e| panic!("应挑得出来：{e}")).1
}

#[track_caller]
fn refused(dir: &Path, only: Option<&[&str]>) -> String {
    modload::pick(dir, only).err().expect("少了依赖应报错")
}

// ---------------- 模组目录决定装哪些 ----------------

// mod-loading / 模组目录决定装哪些 / 放了原 jar
#[test]
fn 放了原_jar_就装_拿走就没有() {
    let t = Temp::new();
    t.write("FarmersDelight-9.9.9.jar", &jar(&["farmersdelight"], &[]));
    assert_eq!(picked(&t.0, None), ["farmersdelight"]);
    t.remove("FarmersDelight-9.9.9.jar");
    assert_eq!(picked(&t.0, None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 放了开关文件
#[test]
fn 放了开关文件就装_删掉就没有() {
    let t = Temp::new();
    t.write("Trees.RMCMOD", b"");
    assert_eq!(picked(&t.0, None), ["trees"], "文件名不分大小写");
    t.remove("Trees.RMCMOD");
    t.write("trees.rmcmod", b"whatever");
    assert_eq!(picked(&t.0, None), ["trees"], "内容不看");
    t.remove("trees.rmcmod");
    assert_eq!(picked(&t.0, None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 名字和 jar 不同
#[test]
fn 名字和_jar_不同的也认得() {
    let t = Temp::new();
    t.write("a.jar", &jar(&["cc_sable_control"], &[]));
    let (jars, ids) = modload::pick(&t.0, None).expect("应挑得出来");
    assert_eq!(ids, ["cc_system_devices"]);
    assert!(jars.by_mod("cc_system_devices").is_some(), "jar 应归到移植版名下，桥才不会去跑它");
}

/// 对照表写错了就等于没有。
#[test]
fn 对照表里的移植版都在列表里() {
    for (_, port) in modlist::JAR_IDS {
        assert!(modlist::ALL.iter().any(|m| m.id == *port), "{port}");
    }
    for id in modlist::NO_JAR {
        assert!(modlist::ALL.iter().any(|m| m.id == *id), "{id}");
    }
}

// mod-loading / 模组目录决定装哪些 / 一个 jar 几个模组
#[test]
fn 一个_jar_里的每个模组都算() {
    let t = Temp::new();
    t.write("two.jar", &jar(&["rmc_test_first", "curios"], &[]));
    let inner = jar(&["jei"], &[]);
    t.write("outer.jar", &jar(&["rmc_test_outer"], &[("META-INF/jarjar/jei.jar", &inner)]));
    assert_eq!(picked(&t.0, None), ["curios", "jei"]);
}

// mod-loading / 模组目录决定装哪些 / 空目录
#[test]
fn 空目录是原版() {
    let t = Temp::new();
    assert_eq!(picked(&t.0, None), [""; 0]);
    assert_eq!(picked(&t.0.join("没有这个目录"), None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 开关文件写错了
#[test]
fn 写错的开关文件只警告() {
    let t = Temp::new();
    t.write("nothing_here.rmcmod", b"");
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), [""; 0]);
    assert!(log.has("nothing_here.rmcmod"), "{:#?}", log.lines());
}

// ---------------- --mods ----------------

// mod-loading / 测试时只装一部分模组 / 目录里有别的
#[test]
fn 给了_mods_就不看目录() {
    let t = Temp::new();
    t.write("fd.jar", &jar(&["farmersdelight"], &[]));
    t.write("trees.rmcmod", b"");
    assert_eq!(picked(&t.0, None), ["trees", "farmersdelight"], "前提：不给时两个都装");
    assert_eq!(picked(&t.0, Some(&["incontrol"])), ["incontrol"]);
}

// ---------------- 少了依赖时写明补什么 ----------------

// mod-loading / 少了依赖时写明补什么 / 目录里少一个
#[test]
fn 目录里少了依赖() {
    let t = Temp::new();
    t.write("corn.jar", &jar(&["corn_delight"], &[]));
    let e = refused(&t.0, None);
    for want in ["corn_delight", "farmersdelight", "farmersdelight.rmcmod", &t.0.display().to_string()] {
        assert!(e.contains(want), "报错里要有 {want}：{e}");
    }
    // 照它说的补上就能装
    t.write("farmersdelight.rmcmod", b"");
    assert_eq!(picked(&t.0, None), ["farmersdelight", "corn_delight"]);

    // 本项目自己的没有 jar，不叫人去找
    let t = Temp::new();
    t.write("real_earth.rmcmod", b"");
    let e = refused(&t.0, None);
    assert!(e.contains("real_earth") && e.contains("trees.rmcmod") && !e.contains("jar"), "{e}");
}

// mod-loading / 少了依赖时写明补什么 / 命令行少一个
#[test]
fn 命令行少了依赖() {
    let e = refused(&Temp::new().0, Some(&["real_earth"]));
    assert!(e.contains("real_earth") && e.contains("trees") && e.contains("--mods") && !e.contains("rmcmod"), "{e}");
}

// ---------------- 走完整个启动 ----------------

/// 子进程认这个环境变量。
const CHILD: &str = "RMC_TEST_MODS_FOLDER";

/// 在子进程里跑 `body`，要它通过。
#[track_caller]
fn in_child(test: &str, body: impl FnOnce()) {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        return body();
    }
    let module = module_path!().split_once("::").expect("在模块里").1;
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试程序"))
        .args([format!("{module}::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .output()
        .expect("跑不起子进程");
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    // 名字写错时一个测试也不跑，退出码也是 0
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}

/// 装好 `dir` 里的模组。Java 只在一个空目录里找：桥一旦去跑 jar，日志里就有一条找不到 Java 25 的错误。
fn load(dir: &Path) -> (sim::hooks::Hooks, Capture) {
    let log = Capture::start();
    let java = modload::Java { java_dir: dir.join("java"), homes: Some(vec![dir.join("java")]), ..Default::default() };
    let hooks = modload::load(dir, &dir.join("rules"), None, &java, &[]).unwrap_or_else(|e| panic!("应启动成功：{e}"));
    (hooks, log)
}

// compat-bridge / 哪些 jar 走兼容桥 / 不带参数时用移植版
#[test]
fn 有移植版的_jar_不走桥() {
    in_child("有移植版的_jar_不走桥", || {
        let t = Temp::new();
        t.write("fd.jar", &jar(&["farmersdelight"], &[MOD_CLASS]));
        t.write("cc.jar", &jar(&["cc_sable_control"], &[MOD_CLASS]));
        t.write("two.jar", &jar(&["rmc_test_first", "curios"], &[MOD_CLASS]));
        let (hooks, log) = load(&t.0);
        assert_eq!(hooks.mod_ids(), ["curios", "farmersdelight", "cc_system_devices"]);
        assert!(world::blocks::reg().find("farmersdelight:cooking_pot").is_some(), "应有厨锅");
        assert!(!log.has("Java 25") && !jvmbridge::started(), "桥不该去跑这些 jar：{:#?}", log.lines());
    });
}

/// 上一条的对照：同样的 jar 换成没有移植版的 modId，桥是会去跑的。
#[test]
fn 没有移植版的_jar_走桥() {
    in_child("没有移植版的_jar_走桥", || {
        let t = Temp::new();
        t.write("no_port.jar", &jar(&["rmc_test_no_port"], &[MOD_CLASS]));
        let (hooks, log) = load(&t.0);
        assert!(hooks.mod_ids().is_empty());
        assert!(world::blocks::reg().find("farmersdelight:cooking_pot").is_none(), "没放农夫乐事");
        assert!(log.has("no_port.jar") && log.has("Java 25"), "{:#?}", log.lines());
    });
}

// vanilla-extra / 开关 / 默认不装、放开关文件
#[test]
fn 原版扩展模组默认不装_放了开关文件才装() {
    let t = Temp::new();
    assert_eq!(picked(&t.0, None), [""; 0]);
    t.write("vanilla_extra.rmcmod", b"");
    assert_eq!(picked(&t.0, None), ["vanilla_extra"]);
}
