//! 场景测试：mod-loading 的「游戏装载的模组列表」（openspec 变更 mod-event-bus，specs/mod-loading/spec.md；
//! 变更 mod-registry 的 specs/mod-loading/spec.md 加了"列表里有窗户"）和「测试时只装一部分模组」（变更 mod-registry，任务 10.2）。
//!
//! 其余 mod-loading 场景在 `crates/sim/tests/scenario_mod_loading.rs`。
//!
//! 「测试时只装一部分模组」调 `modlist::start`（客户端 `--mods` 参数最后走到的就是它）。`start` 会装全局注册表，
//! 一个进程只能装一次，所以这两个测试用 [`in_child`] 把自己在同一个测试二进制的子进程里重跑一遍，
//! 子进程里才真正调 `start`；父进程只看子进程的退出码。

use modapi::{BlockBroken, BlockDrops, BreakBlock, Env, Hooks, LeftClickBlock, LevelLoad, LevelSave, LevelUnload, MobDrops, MobSpawn, PlaceBlock, PlayerTick, UseItem, UseItemOn};
use modtest::RulesDir;

// ---------------- 辅助 ----------------

/// 子进程里的环境变量：值是要跑的那个测试的名字。
const CHILD: &str = "RMC_TEST_MODLIST_CHILD";

/// 本文件的测试 `test` 在测试程序里的全名。
fn full_name(test: &str) -> String {
    format!("mod_loading::{test}")
}

/// 在子进程里跑 `body`：父进程把同一个测试二进制当子进程再跑一遍，只跑 `test` 这一个测试（`--exact`），
/// 等它结束，输出照样打出来，退出码不是 0 就失败；子进程里（环境变量 [`CHILD`] 等于 `test`）直接跑 `body`。
/// 测试程序里的测试名是 `mod_loading::<函数名>`（[`full_name`]）。
fn in_child(test: &str, body: impl FnOnce()) {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        body();
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([full_name(test).as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    print!("{}", text(&out.stdout));
    eprint!("{}", text(&out.stderr));
    let ran = text(&out.stdout).contains("1 passed") || text(&out.stdout).contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
}

/// 每种事件的处理器个数，按固定顺序。
fn counts(h: &Hooks) -> Vec<(&'static str, usize)> {
    vec![
        ("BreakBlock", h.count::<BreakBlock>()),
        ("BlockDrops", h.count::<BlockDrops>()),
        ("BlockBroken", h.count::<BlockBroken>()),
        ("PlaceBlock", h.count::<PlaceBlock>()),
        ("LeftClickBlock", h.count::<LeftClickBlock>()),
        ("UseItemOn", h.count::<UseItemOn>()),
        ("UseItem", h.count::<UseItem>()),
        ("MobSpawn", h.count::<MobSpawn>()),
        ("MobDrops", h.count::<MobDrops>()),
        ("PlayerTick", h.count::<PlayerTick>()),
        ("LevelLoad", h.count::<LevelLoad>()),
        ("LevelSave", h.count::<LevelSave>()),
        ("LevelUnload", h.count::<LevelUnload>()),
    ]
}

fn total(c: &[(&'static str, usize)]) -> usize {
    c.iter().map(|(_, n)| n).sum()
}

// ---------------- 游戏装载的模组列表 ----------------

// mod-loading / 游戏装载的模组列表 / 列表里有 InControl
#[test]
fn list_has_incontrol() {
    let n = modlist::ALL.iter().filter(|m| m.id == "incontrol").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 incontrol 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
}

// mod-loading / 游戏装载的模组列表 / 列表里有窗户
#[test]
fn list_has_mcwwindows() {
    let n = modlist::ALL.iter().filter(|m| m.id == "mcwwindows").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 mcwwindows 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
}

// carryon / Carry On 在模组列表里 / 列表里有 Carry On（openspec 变更 mod-client-render）
#[test]
fn list_has_carryon() {
    let n = modlist::ALL.iter().filter(|m| m.id == "carryon").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 carryon 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
}

// mod-loading / 游戏装载的模组列表 / 游戏的列表能通过检查
#[test]
fn game_list_passes_check() {
    let d = RulesDir::new();
    let r = modapi::build(modlist::ALL, &modapi::Env { rules_dir: d.path().to_path_buf() });
    assert!(r.is_ok(), "游戏的模组列表应通过启动检查：{:?}", r.err());
}

// appleskin / AppleSkin 在模组列表里 / 列表里有 AppleSkin
#[test]
fn list_has_appleskin() {
    let n = modlist::ALL.iter().filter(|m| m.id == "appleskin").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 appleskin 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
    let d = RulesDir::new();
    let r = modapi::build(modlist::ALL, &modapi::Env { rules_dir: d.path().to_path_buf() });
    assert!(r.is_ok(), "带 AppleSkin 的整份模组列表应能建事件总线、通过启动检查：{:?}", r.err());
}

// mousetweaks / Mouse Tweaks 在模组列表里 / 列表里有 Mouse Tweaks
#[test]
fn list_has_mousetweaks() {
    let n = modlist::ALL.iter().filter(|m| m.id == "mousetweaks").count();
    assert_eq!(n, 1, "游戏的模组列表里应有且只有一个 id 为 mousetweaks 的模组，列表是 {:?}", modlist::ALL.iter().map(|m| m.id).collect::<Vec<_>>());
    let d = RulesDir::new();
    let r = modapi::build(modlist::ALL, &modapi::Env { rules_dir: d.path().to_path_buf() });
    assert!(r.is_ok(), "带 Mouse Tweaks 的整份模组列表应能建事件总线、通过启动检查：{:?}", r.err());
}

// ---------------- 测试时只装一部分模组 ----------------

// mod-loading / 测试时只装一部分模组 / 只装 InControl
//
// "事件总线里有 InControl 的处理器"的判断：`Hooks` 没有按模组查处理器的公共方法，只有 `count::<E>()`。
// 所以拿两份对照（都用 `modapi::build`，不装全局注册表）：只有框架遗留处理器的空列表，和只有 InControl 的列表。
// `start` 建出的事件总线每种事件的处理器个数要和"只有 InControl"的一样，而且总数比空列表多（InControl 的处理器确实在里面）。
#[test]
fn 只装_incontrol() {
    in_child("只装_incontrol", || {
        // InControl 只给写了规则的事件订阅（规则文件为空就不订阅），先写一条有效的挖方块规则，
        // 让它确实订阅了挖方块事件；三份对照用同一个规则目录。规则写法照 mods/incontrol/tests/scenario/incontrol_rules.rs。
        let rules = RulesDir::new();
        rules.write("breakevents.json", r#"[{"random": 1, "result": "deny"}]"#);
        let env = Env { rules_dir: rules.path().to_path_buf() };
        let hooks = modlist::start(Some(&["incontrol"]), &env).unwrap_or_else(|e| panic!("带 --mods incontrol 应能启动：{e}"));

        assert!(modapi::reg().find("mcwwindows:oak_window").is_none(), "只装 InControl 时注册表里不应查得到 mcwwindows:oak_window");

        let got = counts(&hooks);
        let none = counts(&modapi::build(&[], &env).expect("空模组列表应能建事件总线"));
        let only = counts(&modapi::build(&[&incontrol::MOD], &env).expect("只有 InControl 的模组列表应能建事件总线"));
        assert!(total(&only) > total(&none), "对照本身不成立：只有 InControl 的事件总线应比空列表多出处理器（{only:?} 对 {none:?}）");
        assert!(total(&got) > total(&none), "事件总线里应有 InControl 的处理器：处理器总数应多于不装模组时，实际 {got:?}，不装模组时 {none:?}");
        assert_eq!(got, only, "只装 InControl 时每种事件的处理器个数应和只有 InControl 的模组列表一样");
    });
}

// mod-loading / 测试时只装一部分模组 / 不认识的 id
#[test]
fn 不认识的_id() {
    in_child("不认识的_id", || {
        let rules = RulesDir::new();
        let env = Env { rules_dir: rules.path().to_path_buf() };
        match modlist::start(Some(&["incontrol", "nothing_here"]), &env) {
            Ok(_) => panic!("带 --mods incontrol,nothing_here 应启动失败"),
            Err(e) => assert!(e.contains("nothing_here"), "报错信息里应含有 nothing_here，实际是：{e}"),
        }
    });
}

// mod-loading / 测试时只装一部分模组 / 从底层搬出来的默认不装
#[test]
fn 从底层搬出来的默认不装() {
    let ids = |only: Option<&[&str]>| modlist::selected(only).expect("选模组应成功").iter().map(|m| m.id).collect::<Vec<_>>();
    let default = ids(None);
    assert!(default.contains(&"incontrol"), "默认的模组里应有 incontrol，有 {default:?}");
    for id in ["passablefoliage", "real_earth", "betterdays", "polymorph", "realcamera", "parcool", "diorama", "trees"] {
        assert!(!default.contains(&id), "默认不应装 {id}，有 {default:?}");
    }
    assert_eq!(ids(Some(&["passablefoliage"])), ["passablefoliage"], "--mods 写上它就应装上");
    for id in modlist::OPTIONAL {
        assert!(modlist::ALL.iter().any(|m| m.id == *id), "OPTIONAL 里的 {id} 不在模组列表里");
    }
}

// trees / 默认不装，真实地球带着它 / 只写真实地球
#[test]
fn 真实地球要带着树木() {
    let rules = RulesDir::new();
    let env = Env { rules_dir: rules.path().to_path_buf() };
    let build = |ids: &[&str]| modapi::build_all(&modlist::selected(Some(ids)).expect("名单里有"), &env).map(|_| ());
    let e = build(&["real_earth"]).expect_err("没装 trees 时应启动失败");
    assert!(e.contains("real_earth") && e.contains("trees"), "报错里应有两个模组的 id：{e}");
    build(&["trees", "real_earth"]).expect("两个都写上应能启动");
}

// earth-mod / 真实地球是模组 / 默认不装
#[test]
fn 默认的世界预设里没有真实地球() {
    let rules = RulesDir::new();
    let mods = modlist::selected(None).expect("游戏的模组列表");
    let built = modapi::build_all(&mods, &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("默认的模组应通过启动检查：{e}"));
    let presets: Vec<&str> = built.generators.presets().iter().map(|p| p.id.as_str()).collect();
    assert_eq!(presets, ["minecraft:normal", "minecraft:flat"], "默认的世界预设");
}

// ---------------- waddles：模组和资源（openspec 变更 mod-entities，specs/waddles/spec.md） ----------------
//
// 这两个测试都调 `modlist::start` 装全局注册表，所以和上面一样在子进程里跑。都不读真实 jar（CI 上跑）。

/// 和 [`in_child`] 一样在子进程里跑 `body`，父进程里多返回子进程的 stderr（子进程里返回 None）。
/// 用来查日志：`world::log::warn` 同时写 stderr（一行 `警告：<内容>`），本 crate 没有 `world` 依赖，
/// 拿不到 `world::log::Capture`，就由父进程读子进程的 stderr。
fn in_child_stderr(test: &str, body: impl FnOnce()) -> Option<String> {
    if std::env::var(CHILD).as_deref() == Ok(test) {
        body();
        return None;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([full_name(test).as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, test)
        .output()
        .expect("跑不起子进程");
    let text = |b: &[u8]| String::from_utf8_lossy(b).to_string();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    let ran = stdout.contains("1 passed") || stdout.contains("1 failed");
    assert!(ran, "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里失败了（输出见上）");
    Some(stderr)
}

// waddles / 模组和资源 / 在模组列表里
#[test]
fn waddles_在模组列表里() {
    in_child("waddles_在模组列表里", || {
        let rules = RulesDir::new();
        let env = Env { rules_dir: rules.path().to_path_buf() };
        modlist::start(None, &env).unwrap_or_else(|e| panic!("用游戏的模组列表应能启动：{e}"));
        let ids: Vec<&str> = modlist::ALL.iter().map(|m| m.id).collect();
        assert!(ids.contains(&"waddles"), "游戏的模组列表里应有 waddles，列表是 {ids:?}");
        assert!(modapi::Kind::named("waddles:adelie_penguin").is_some(), "启动后按名字 waddles:adelie_penguin 应查得到生物种类");
    });
}

// waddles / 模组和资源 / jar 不在
//
// 照客户端启动流程（`crates/client/src/hooks.rs` 的 `load`）走一遍：扫模组目录 → `check` 拿掉没移植的 jar → 装进全局 →
// `modlist::start` → 对声明了从 jar 读资源的模组 `warn_wanted`。模组目录用一个空的临时目录（`RulesDir` 建的
// `rmc-test-` 目录，drop 时删掉），里面没有任何 jar。
#[test]
fn waddles_jar_不在() {
    let stderr = in_child_stderr("waddles_jar_不在", || {
        let rules = RulesDir::new();
        let mods_dir = RulesDir::new();
        let env = Env { rules_dir: rules.path().to_path_buf() };
        let ids: Vec<&str> = modlist::selected(None).expect("游戏的模组列表").iter().map(|m| m.id).collect();
        let mut jars = modtest::modjar::Jars::scan(mods_dir.path()).unwrap_or_else(|e| panic!("扫空的模组目录不应出错：{e}"));
        assert!(jars.jars.is_empty(), "空的模组目录里不应扫出 jar");
        jars.check(&ids, &[]);
        modtest::modjar::install(jars).unwrap_or_else(|e| panic!("装 jar 表：{e}"));
        let hooks = modlist::start(None, &env).unwrap_or_else(|e| panic!("没有 Waddles 的 jar 时用游戏的模组列表也应能启动：{e}"));
        modtest::modjar::get().warn_wanted(hooks.jar_resources());
        assert!(modapi::Kind::named("waddles:adelie_penguin").is_some(), "没有 jar 时 waddles:adelie_penguin 也应照样注册");
    });
    // 父进程：子进程的日志里应有一条含 waddles 的警告。启动时 Waddles 还会写别的含 waddles 的警告（例如引擎换算不了的 AI 目标），
    // 所以要求这一条同时含 jar，确实是"jar 不在"的那条
    if let Some(stderr) = stderr {
        let warned: Vec<&str> = stderr.lines().filter(|l| l.starts_with("警告：") && l.contains("waddles") && l.contains("jar")).collect();
        assert!(!warned.is_empty(), "没有 Waddles 的 jar 时日志里应有一条含 waddles 的警告，子进程 stderr 是：\n{stderr}");
    }
}
