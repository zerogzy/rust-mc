//! 场景测试：按模组目录装卸（openspec 变更 mods-folder-toggle、mod-dll，`mod-loading`「模组目录决定装哪些」「模组文件要和游戏同一次编译」
//! 「少了依赖时写明补什么」「测试时只装一部分模组」，`compat-bridge`「哪些 jar 走兼容桥」）。
//!
//! 装哪些由 `modload::pick` 定，它不碰注册表，多数场景直接调它。真的走完 `modload::load` 的在子进程里跑（注册表、jar 表
//! 一个进程只能装一次）。jar 都是在 `rmc-test-` 临时目录里现场拼的，只有 `neoforge.mods.toml`，要让桥看上的多一个带 `@Mod` 的类。
//! 模组文件也是现场拼的，只有说明书；模组的代码静态连在这个测试程序里（`modlist::link`）。真的 dll 装进真的程序，
//! 在 `crates/server/tests/scenario/dedicated_server.rs`。

use modapi::plugin::{ENGINE, MAGIC, STAMP};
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

/// 一个模组文件：前后有别的字节，中间是说明书。`links` 写法同 `RMC_MOD_LINKS`。
fn dll_of(engine: &str, id: &str, deps: &str, build: &str, links: &str) -> Vec<u8> {
    let mut stamp = format!("{MAGIC}id={id}\ndeps={deps}\nengine={engine}\nbuild={build}\nlinks={links}\n").into_bytes();
    stamp.resize(STAMP, 0);
    [b"MZ\x90\0\xff\xfe".as_slice(), &stamp, b"\xff\xfe more"].concat()
}

/// 和这份引擎同一次编译的模组文件，依赖照模组自己写的。
fn dll(id: &str) -> Vec<u8> {
    let def = modlist::ALL.iter().find(|m| m.id == id).unwrap_or_else(|| panic!("没有模组 {id}"));
    dll_of(ENGINE, id, &def.deps.join(","), "1", "")
}

fn picked_with_jars(dir: &Path, only: Option<&[&str]>) -> Result<(modjar::Jars, Vec<String>), String> {
    modlist::link();
    modload::pick(dir, only).map(|(jars, mods)| (jars, mods.iter().map(|m| m.id().to_owned()).collect()))
}

#[track_caller]
fn picked(dir: &Path, only: Option<&[&str]>) -> Vec<String> {
    picked_with_jars(dir, only).unwrap_or_else(|e| panic!("应挑得出来：{e}")).1
}

#[track_caller]
fn refused(dir: &Path, only: Option<&[&str]>) -> String {
    picked_with_jars(dir, only).err().expect("应报错")
}

// ---------------- 模组目录决定装哪些 ----------------

// mod-loading / 模组目录决定装哪些 / 放了模组文件
#[test]
fn 放了模组文件就装_删掉就没有() {
    let t = Temp::new();
    t.write("farmersdelight.dll", &dll("farmersdelight"));
    t.write("随便什么名字.DLL", &dll("trees"));
    assert_eq!(picked(&t.0, None), ["trees", "farmersdelight"], "按文件里写的 id 认，不看文件名");
    t.remove("farmersdelight.dll");
    assert_eq!(picked(&t.0, None), ["trees"]);
    t.remove("随便什么名字.DLL");
    assert_eq!(picked(&t.0, None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 只有原 jar
#[test]
fn 只有原_jar_不装移植版() {
    let t = Temp::new();
    t.write("FarmersDelight-9.9.9.jar", &jar(&["farmersdelight"], &[]));
    assert_eq!(picked(&t.0, None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 同一个模组两个文件
#[test]
fn 同一个模组两个文件只装一个() {
    let t = Temp::new();
    t.write("a.dll", &dll("trees"));
    t.write("b.dll", &dll("trees"));
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), ["trees"]);
    assert!(log.has("b.dll") && log.has("trees"), "{:#?}", log.lines());
}

// mod-loading / 模组目录决定装哪些 / 还写在引擎里的：jar 和开关文件
#[test]
fn 还写在引擎里的看_jar_和开关文件() {
    let t = Temp::new();
    t.write("ie.jar", &jar(&["immersiveengineering"], &[]));
    t.write("Mekanism.RMCMOD", b"whatever");
    assert_eq!(picked(&t.0, None), ["immersiveengineering", "mekanism"], "开关文件的名字不分大小写，内容不看");
    t.remove("ie.jar");
    assert_eq!(picked(&t.0, None), ["mekanism"]);
    t.remove("Mekanism.RMCMOD");
    assert_eq!(picked(&t.0, None), [""; 0]);
}

// mod-loading / 模组目录决定装哪些 / 名字和 jar 不同
#[test]
fn 名字和_jar_不同的也认得() {
    let t = Temp::new();
    t.write("a.jar", &jar(&["cc_sable_control"], &[]));
    t.write("cc_system_devices.dll", &dll("cc_system_devices"));
    let (jars, ids) = picked_with_jars(&t.0, None).expect("应挑得出来");
    assert_eq!(ids, ["cc_system_devices"]);
    assert!(jars.by_mod("cc_system_devices").is_some(), "jar 应归到移植版名下，桥才不会去跑它");
}

/// 对照表写错了就等于没有；游戏里的先后和测试用的列表要一样。
#[test]
fn 游戏认得的模组和列表一样() {
    for (_, port) in modload::JAR_IDS {
        assert!(modlist::ALL.iter().any(|m| m.id == *port), "{port}");
    }
    assert_eq!(modload::KNOWN, modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
}

// mod-loading / 模组目录决定装哪些 / 一个 jar 几个模组
#[test]
fn 一个_jar_里的每个模组都算() {
    let t = Temp::new();
    t.write("two.jar", &jar(&["rmc_test_first", "mekanism"], &[]));
    let inner = jar(&["immersiveengineering"], &[]);
    t.write("outer.jar", &jar(&["rmc_test_outer"], &[("META-INF/jarjar/ie.jar", &inner)]));
    assert_eq!(picked(&t.0, None), ["immersiveengineering", "mekanism"]);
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
    t.write("trees.rmcmod", b"");
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), [""; 0]);
    assert!(log.has("nothing_here.rmcmod"), "{:#?}", log.lines());
    assert!(log.lines().iter().any(|l| l.contains("trees.rmcmod") && l.contains("trees.dll")), "要说清楚换成放哪个文件：{:#?}", log.lines());
}

// ---------------- 模组文件要和游戏同一次编译 ----------------

// mod-loading / 模组文件要和游戏同一次编译 / 别的版本的
#[test]
fn 别的版本的模组文件不装() {
    let t = Temp::new();
    t.write("trees.dll", &dll_of("0000000000000000", "trees", "", "1", ""));
    t.write("jei.dll", &dll("jei"));
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), ["jei"], "别的照装");
    assert!(log.has("trees.dll") && log.has("同一次编译"), "{:#?}", log.lines());
}

// mod-loading / 模组文件要和游戏同一次编译 / 不是模组文件
#[test]
fn 不是模组文件的_dll_不装() {
    let t = Temp::new();
    t.write("whatever.dll", b"MZ not a mod");
    t.write("cut.dll", &dll("trees")[..100]);
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), [""; 0]);
    assert!(log.has("whatever.dll") && log.has("cut.dll"), "{:#?}", log.lines());
}

// mod-loading / 模组文件要和游戏同一次编译 / 连着的模组文件是别的版本的
#[test]
fn 连着的模组文件要是同一次编译的() {
    let t = Temp::new();
    t.write("farmersdelight.dll", &dll_of(ENGINE, "farmersdelight", "", "new", ""));
    t.write("corn_delight.dll", &dll_of(ENGINE, "corn_delight", "farmersdelight", "1", "farmersdelight:old"));
    let log = Capture::start();
    assert_eq!(picked(&t.0, None), ["farmersdelight"]);
    assert!(log.has("corn_delight.dll") && log.has("farmersdelight.dll"), "{:#?}", log.lines());
    t.write("corn_delight.dll", &dll_of(ENGINE, "corn_delight", "farmersdelight", "1", "farmersdelight:new"));
    assert_eq!(picked(&t.0, None), ["farmersdelight", "corn_delight"], "一样的就装");
}

// ---------------- --mods ----------------

// mod-loading / 测试时只装一部分模组 / 目录里有别的
#[test]
fn 给了_mods_就不看目录() {
    let t = Temp::new();
    t.write("mekanism.rmcmod", b"");
    t.write("trees.dll", &dll("trees"));
    assert_eq!(picked(&t.0, None), ["mekanism", "trees"], "前提：不给时两个都装");
    assert_eq!(picked(&t.0, Some(&["incontrol"])), ["incontrol"]);
    assert_eq!(picked(&t.0, Some(&["immersiveengineering"])), ["immersiveengineering"], "还写在引擎里的不用文件");
}

// mod-loading / 测试时只装一部分模组 / 不在游戏列表里的模组文件
#[test]
fn 不在列表里的模组文件也能点名() {
    let t = Temp::new();
    t.write("other.dll", &dll_of(ENGINE, "rmc_test_other", "", "1", ""));
    assert_eq!(picked(&t.0, Some(&["rmc_test_other"])), ["rmc_test_other"]);
    let e = refused(&t.0, Some(&["rmc_test_nowhere"]));
    assert!(e.contains("rmc_test_nowhere"), "{e}");
}

// mod-loading / 模组文件要和游戏同一次编译 / 连着的模组文件是别的版本的（带 `--mods` 时不启动）
#[test]
fn 点名的模组文件也要是同一次编译的() {
    let t = Temp::new();
    t.write("base.dll", &dll_of(ENGINE, "rmc_test_base", "", "new", ""));
    t.write("top.dll", &dll_of(ENGINE, "rmc_test_top", "rmc_test_base", "1", "rmc_test_base:old"));
    let e = refused(&t.0, Some(&["rmc_test_top", "rmc_test_base"]));
    assert!(e.contains("rmc_test_top") && e.contains("rmc_test_base") && e.contains("同一次编译"), "{e}");
    t.write("top.dll", &dll_of(ENGINE, "rmc_test_top", "rmc_test_base", "1", "rmc_test_base:new"));
    assert_eq!(picked(&t.0, Some(&["rmc_test_top", "rmc_test_base"])), ["rmc_test_base", "rmc_test_top"]);
}

// ---------------- 少了依赖时写明补什么 ----------------

// mod-loading / 少了依赖时写明补什么 / 目录里少一个
#[test]
fn 目录里少了依赖() {
    let t = Temp::new();
    t.write("corn_delight.dll", &dll("corn_delight"));
    let e = refused(&t.0, None);
    for want in ["corn_delight", "farmersdelight.dll", &t.0.display().to_string()] {
        assert!(e.contains(want), "报错里要有 {want}：{e}");
    }
    // 照它说的补上就能装
    t.write("farmersdelight.dll", &dll("farmersdelight"));
    assert_eq!(picked(&t.0, None), ["farmersdelight", "corn_delight"]);

    // 还写在引擎里的是 jar 或者开关文件
    let t = Temp::new();
    t.write("immersivepetroleum.rmcmod", b"");
    let e = refused(&t.0, None);
    assert!(e.contains("immersivepetroleum") && e.contains("immersiveengineering.rmcmod") && e.contains("jar"), "{e}");
}

// mod-loading / 少了依赖时写明补什么 / 命令行少一个
#[test]
fn 命令行少了依赖() {
    let e = refused(&Temp::new().0, Some(&["real_earth"]));
    assert!(e.contains("real_earth") && e.contains("trees") && e.contains("--mods") && !e.contains(".dll"), "{e}");
}

/// 依赖排在前面，不看谁先谁后；互相依赖的报错，不死循环。
#[test]
fn 依赖排在前面() {
    let t = Temp::new();
    t.write("a.dll", &dll_of(ENGINE, "rmc_test_a", "rmc_test_b", "1", ""));
    t.write("b.dll", &dll_of(ENGINE, "rmc_test_b", "", "1", ""));
    assert_eq!(picked(&t.0, None), ["rmc_test_b", "rmc_test_a"]);
    t.write("b.dll", &dll_of(ENGINE, "rmc_test_b", "rmc_test_a", "1", ""));
    let e = refused(&t.0, None);
    assert!(e.contains("rmc_test_a") && e.contains("rmc_test_b"), "{e}");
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
    modlist::link();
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
        for id in ["farmersdelight", "cc_system_devices", "curios"] {
            t.write(&format!("{id}.dll"), &dll(id));
        }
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

// compat-bridge / 哪些 jar 走兼容桥 / 没放模组文件的走桥
#[test]
fn 没放模组文件的_jar_走桥() {
    in_child("没放模组文件的_jar_走桥", || {
        let t = Temp::new();
        t.write("fd.jar", &jar(&["farmersdelight"], &[MOD_CLASS]));
        let (hooks, log) = load(&t.0);
        assert!(hooks.mod_ids().is_empty());
        assert!(log.has("fd.jar") && log.has("Java 25"), "桥应去跑它：{:#?}", log.lines());
        // 这里没有 Java，桥跑不了：不装，写明放哪个文件
        assert!(log.lines().iter().any(|l| l.contains("fd.jar") && l.contains("farmersdelight.dll")), "{:#?}", log.lines());
        assert!(world::blocks::reg().find("farmersdelight:cooking_pot").is_none(), "没装");
    });
}

// mod-entity-brain / 活动和作息 / 作息在装好模组时就读了，不等到第一只村民的那一刻
#[test]
fn 装好模组时作息已经读了() {
    in_child("装好模组时作息已经读了", || {
        let jar = assets::find_jar(None).expect("这个测试要官方 26.3 jar");
        modjar::set_official(Some(jar));
        let t = Temp::new();
        t.write("vanilla_extra.dll", &dll("vanilla_extra"));
        load(&t.0);
        use sim::mob::brain_ai::{Schedule, VILLAGER_ACTIVITY};
        assert!(Schedule::named(VILLAGER_ACTIVITY).is_some(), "装完模组、还没进世界，作息应已读好");
    });
}

// vanilla-extra / 开关 / 默认不装、放模组文件
#[test]
fn 原版扩展模组默认不装_放了模组文件才装() {
    let t = Temp::new();
    assert_eq!(picked(&t.0, None), [""; 0]);
    t.write("vanilla_extra.dll", &dll("vanilla_extra"));
    assert_eq!(picked(&t.0, None), ["vanilla_extra"]);
}
