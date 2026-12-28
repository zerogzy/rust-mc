//! 读真实 jar 的测试：Mouse Tweaks 2.31（openspec 变更 launcher-support，任务 4.1，design.md D7）。
//! 兼容清单（能力 verified-content，需求「有测试才进清单」）里 Mouse Tweaks 这一项点名的就是这里的测试。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 只读，找不到时直接失败，不跳过；找的地方见 [`jar_path`]。
//!
//! - [`boot`] 走游戏启动的那条路（`modload::load`，带着 `--mods mousetweaks`，它默认不装）。模组目录是系统临时目录里的 `rmc-test-*`，只放这一个 jar：
//!   直接扫找到它的那个目录，会连别的 jar 一起装，还可能启动 JVM。全局的 jar 表和注册表一个进程只能装一次，所以几条测试共用。
//! - 这个 jar 没有 `assets/`，也就没有语言文件：设置界面的文字、配置文件的键都写死在类里。所以 design.md D7 的「语言文件读得到」
//!   在这里换成：移植版显示的文字、写出的键，都是 jar 里那两个类的字符串常量。

use modapi::Hooks;
use modapi::client::event::ClientBus;
use modapi::client::screen::{ScreenCtx, Screens, Widget, WidgetKind, WidgetText};
use modtest::modjar::{self, ModJar};
use modtest::{ConfigDir, RulesDir};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const JAR: &str = "MouseTweaks-neoforge-mc26.3-2.31.jar";
/// 移植时对照的版本。移植版不从 jar 读资源，没有地方声明它，只写在 `mousetweaks` 的文档里。
const VERSION: &str = "2.31";

/// 找 [`JAR`]：先看仓库的 `run/mods`，再看仓库旁边的 `jars/`、`rust-mc-wt/jars/`（design.md D6 的次序）。都没有就 panic。
fn jar_path() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let up = root.parent().expect("仓库的上一级目录");
    let places = [root.join("run").join("mods"), up.join("jars"), up.join("rust-mc-wt").join("jars")];
    places.iter().map(|d| d.join(JAR)).find(|p| p.is_file()).unwrap_or_else(|| {
        let dirs: Vec<String> = places.iter().map(|d| d.display().to_string()).collect();
        panic!("缺 Mouse Tweaks 的 jar {JAR}（不随程序分发），找过：{}", dirs.join("、"))
    })
}

/// 启动好的游戏：事件总线，和启动时写的警告、错误。
struct Boot {
    hooks: Hooks,
    log: Vec<String>,
}

/// 模组目录里只有 [`JAR`]，装上 `mousetweaks` 启动；一个进程只做一次。
fn boot() -> &'static Boot {
    static DONE: OnceLock<Result<Boot, String>> = OnceLock::new();
    let jar = jar_path();
    let r = DONE.get_or_init(|| {
        // 借 RulesDir 建两个临时目录：模组目录和规则目录
        let (mods, rules) = (RulesDir::new(), RulesDir::new());
        std::fs::copy(&jar, mods.path().join(JAR)).map_err(|e| format!("复制 {} 失败：{e}", jar.display()))?;
        // 模组的代码静态连在测试程序里，不从模组文件装（openspec 变更 mod-dll，design.md D5）
        modlist::link();
        let log = world::log::Capture::start();
        let hooks = modload::load(mods.path(), rules.path(), Some(&["mousetweaks"]), &modload::Java::default(), &[]).map_err(|e| format!("启动失败：{e}"))?;
        Ok(Boot { hooks, log: log.lines() })
    });
    r.as_ref().unwrap_or_else(|e| panic!("{e}"))
}

/// 启动以后全局 jar 表里的 Mouse Tweaks。
fn mousetweaks_jar() -> &'static ModJar {
    let b = boot();
    modjar::get().by_mod("mousetweaks").unwrap_or_else(|| panic!("启动以后 jar 表里应有 mousetweaks，启动时的日志：{:?}", b.log))
}

/// 类 `yalter/mousetweaks/<name>` 的常量池里有没有字符串 `s`（只用于 ASCII）：标记 1、两个字节的长度、内容。
fn has_constant(name: &str, s: &str) -> bool {
    let path = format!("yalter/mousetweaks/{name}.class");
    let class = mousetweaks_jar().read(&path).unwrap_or_else(|| panic!("jar 里应有 {path}"));
    let mut want = vec![1, (s.len() >> 8) as u8, s.len() as u8];
    want.extend_from_slice(s.as_bytes());
    class.windows(want.len()).any(|w| w == want)
}

// verified-content / 有测试才进清单（design.md D7：认得出、版本对得上、没有因为 Mixin 被拿掉）
#[test]
fn jar_is_recognized_and_kept() {
    let b = boot();
    let j = mousetweaks_jar();
    assert_eq!(j.file_name, JAR);
    assert_eq!(j.version, VERSION, "jar 的版本应是移植时对照的");
    // 带 Mixin 的 jar 没有移植版就会被兼容桥拿掉，这个留得下来是因为有移植版
    assert!(j.list("").iter().any(|n| !n.contains('/') && n.ends_with(".mixins.json")), "前提：jar 带 Mixin 配置");
    let about: Vec<&String> = b.log.iter().filter(|l| l.contains(JAR)).collect();
    assert!(about.is_empty(), "启动时不应有关于这个 jar 的警告：{about:?}");
    assert!(j.list("assets/").is_empty(), "前提：jar 里没有 assets/；有了就该补上读语言文件的测试");
}

// verified-content / 有测试才进清单：配置文件的键和设置界面的文字都是这个 jar 里有的
#[test]
fn config_keys_and_screen_texts_are_in_jar() {
    let b = boot();
    // 设置界面打开时会重读配置文件，所以这个目录要留到最后
    let dir = ConfigDir::new();
    b.hooks.load_configs(dir.path()).expect("加载配置应成功");
    let keys: Vec<String> = dir.lines("MouseTweaks.cfg").iter().map(|l| l.split('=').next().unwrap_or(l).to_string()).collect();
    assert_eq!(keys.len(), 8, "MouseTweaks.cfg 应有 8 项，实际：{keys:?}");
    let unknown: Vec<&String> = keys.iter().filter(|k| !has_constant("Config", k)).collect();
    assert!(unknown.is_empty(), "jar 的 Config 里没有这些键：{unknown:?}");

    let config = ClientBus::of(&b.hooks).configs().iter().find(|c| c.mod_id == "mousetweaks").expect("mousetweaks 应登记了设置界面");
    let mut widgets: Vec<Widget> = Vec::new();
    let mut font_width = |s: &str| s.len() as i32 * 6;
    let mut screen = (config.factory)();
    let screens = Screens::default();
    screen.init(&mut ScreenCtx { width: 427, height: 240, widgets: &mut widgets, font_width: &mut font_width, screens: &screens, inventory_key: None, clipboard: &mut || None });
    // 按语言键显示的（开、关、完成）是原版的文字，不在这个 jar 里
    let mut texts: Vec<&str> = Vec::new();
    for w in &widgets {
        let values: &[WidgetText] = if let WidgetKind::Cycle { values, .. } = &w.kind { values } else { &[] };
        texts.extend(std::iter::once(&w.message).chain(values).filter_map(|t| if let WidgetText::Literal(s) = t { Some(s.as_str()) } else { None }));
    }
    // 标题、8 个设置，加上三个多选的 2 + 4 + 2 个值
    assert_eq!(texts.len(), 17, "设置界面上写死的文字：{texts:?}");
    let unknown: Vec<&&str> = texts.iter().filter(|t| !has_constant("ConfigScreen", t)).collect();
    assert!(unknown.is_empty(), "jar 的 ConfigScreen 里没有这些文字：{unknown:?}");
}
