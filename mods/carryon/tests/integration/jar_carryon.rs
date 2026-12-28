//! 读真实 jar 的测试：Carry On 2.12.4（openspec 变更 launcher-support，任务 4.1，design.md D7）。
//! 兼容清单（能力 verified-content，需求「有测试才进清单」）里 Carry On 这一项点名的就是这里的测试。
//!
//! 只在本机跑（`tools/ci/test.ps1` 的本机清单）。jar 只读，找不到时直接失败，不跳过；找的地方见 [`jar_path`]。
//!
//! - [`boot`] 走游戏启动的那条路（`modload::load`，默认的模组列表）。模组目录是系统临时目录里的 `rmc-test-*`，只放这一个 jar：
//!   直接扫找到它的那个目录，会连别的 jar 一起装，还可能启动 JVM。全局的 jar 表和注册表一个进程只能装一次，所以几条测试共用。
//! - 期望的文字、配置项都是 jar 里的原样内容。原版 jar（翻译表的底）用 `assets::find_jar(None)` 找本机的，找不到同样失败。

use carryon::client::CARRY_KEY;
use modapi::Hooks;
use modapi::client::ClientContent;
use modapi::serde_json;
use modtest::modjar::{self, ModJar};
use modtest::{ConfigDir, RulesDir};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const JAR: &str = "carryon-neoforge-26.3-2.12.4.jar";
const VERSION: &str = "2.12.4";

/// 找 [`JAR`]：先看仓库的 `run/mods`，再看仓库旁边的 `jars/`、`rust-mc-wt/jars/`（design.md D6 的次序）。都没有就 panic。
fn jar_path() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    let up = root.parent().expect("仓库的上一级目录");
    let places = [root.join("run").join("mods"), up.join("jars"), up.join("rust-mc-wt").join("jars")];
    places.iter().map(|d| d.join(JAR)).find(|p| p.is_file()).unwrap_or_else(|| {
        let dirs: Vec<String> = places.iter().map(|d| d.display().to_string()).collect();
        panic!("缺 Carry On 的 jar {JAR}（不随程序分发），找过：{}", dirs.join("、"))
    })
}

/// 启动好的游戏：事件总线，和启动时写的警告、错误。
struct Boot {
    hooks: Hooks,
    log: Vec<String>,
}

/// 模组目录里只有 [`JAR`]，照 `--mods carryon` 启动（默认不装）；一个进程只做一次。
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
        let hooks = modload::load(mods.path(), rules.path(), Some(&["carryon"]), &modload::Java::default(), &[]).map_err(|e| format!("启动失败：{e}"))?;
        Ok(Boot { hooks, log: log.lines() })
    });
    r.as_ref().unwrap_or_else(|e| panic!("{e}"))
}

/// 启动以后全局 jar 表里的 Carry On。
fn carryon_jar() -> &'static ModJar {
    let b = boot();
    modjar::get().by_mod("carryon").unwrap_or_else(|| panic!("启动以后 jar 表里应有 carryon，启动时的日志：{:?}", b.log))
}

/// 类文件的常量池里有没有字符串 `s`（只用于 ASCII）：标记 1、两个字节的长度、内容。
fn has_constant(class: &[u8], s: &str) -> bool {
    let mut want = vec![1, (s.len() >> 8) as u8, s.len() as u8];
    want.extend_from_slice(s.as_bytes());
    class.windows(want.len()).any(|w| w == want)
}

// verified-content / 有测试才进清单（design.md D7：认得出、版本对得上、没有因为 Mixin 被拿掉）
#[test]
fn jar_is_recognized_and_kept() {
    let b = boot();
    let j = carryon_jar();
    assert_eq!(j.file_name, JAR);
    assert_eq!(j.version, VERSION, "jar 的版本");
    let declared = b.hooks.jar_resources().iter().find(|r| r.0 == "carryon").expect("carryon 应声明从 jar 读资源").1;
    assert_eq!(declared, j.version, "移植时对照的版本应和 jar 的一样");
    // 带 Mixin 的 jar 没有移植版就会被兼容桥拿掉，这个留得下来是因为有移植版
    assert!(j.list("").iter().any(|n| !n.contains('/') && n.ends_with(".mixins.json")), "前提：jar 带 Mixin 配置");
    let about: Vec<&String> = b.log.iter().filter(|l| l.contains(JAR)).collect();
    assert!(about.is_empty(), "启动时不应有关于这个 jar 的警告：{about:?}");
}

// verified-content / 有测试才进清单（design.md D7：语言文件读得到）
#[test]
fn key_names_come_from_jar_lang() {
    let j = carryon_jar();
    let vanilla = assets::find_jar(None).expect("找不到本机的原版 26.3 客户端 jar（assets::find_jar），翻译表的底在里面");
    let game = assets::Jar::open(&vanilla).unwrap_or_else(|e| panic!("打不开原版 jar：{e}")).with_mods(modjar::get());

    // 按键设置里显示的两处文字：按键的名字、分类的标题
    let key = ClientContent::of(&boot().hooks).keys().iter().find(|k| k.name() == CARRY_KEY).unwrap_or_else(|| panic!("应注册了按键 {CARRY_KEY}"));
    let title = key.category_title_key();
    for (code, name, category) in [("en_us", "Carry", "Carry On"), ("zh_cn", "抱起", "搬运")] {
        let table = assets::resource::lang(&game, code);
        assert_eq!(table.get(key.name()).map(String::as_str), Some(name), "语言 {code} 时按键 {CARRY_KEY} 的名字");
        assert_eq!(table.get(&title).map(String::as_str), Some(category), "语言 {code} 时按键分类 {title} 的标题");
    }

    // jar 带的每种语言，每一条都在那种语言的翻译表里
    let files = j.list("assets/carryon/lang/");
    assert_eq!(files.len(), 16, "前提：jar 里有 16 个语言文件，实际：{files:?}");
    for f in &files {
        let code = f.rsplit('/').next().and_then(|n| n.strip_suffix(".json")).unwrap_or_else(|| panic!("{f} 应是 json"));
        let bytes = j.read(f).unwrap_or_else(|| panic!("{f} 应读得出来"));
        let want: HashMap<String, String> = serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{f} 不是有效的 json：{e}"));
        assert!(!want.is_empty(), "{f} 是空的");
        let table = assets::resource::lang(&game, code);
        for (k, v) in &want {
            assert_eq!(table.get(k), Some(v), "语言 {code} 的 {k}");
        }
    }
}

// verified-content / 有测试才进清单：移植版写出来的配置文件，分类和配置项都是这个 jar 里有的
#[test]
fn config_names_are_in_jar() {
    let b = boot();
    let j = carryon_jar();
    let classes: Vec<Vec<u8>> = j
        .list("tschipp/carryon/common/config/CarryConfig")
        .iter()
        .filter(|n| n.ends_with(".class"))
        .map(|n| j.read(n).unwrap_or_else(|| panic!("{n} 应读得出来")))
        .collect();
    assert!(!classes.is_empty(), "jar 里应有 CarryConfig 的类");

    let dir = ConfigDir::new();
    b.hooks.load_configs(dir.path()).expect("加载配置应成功");
    let mut names = BTreeSet::new();
    for file in ["carryon-client.toml", "carryon-common.toml"] {
        let before = names.len();
        for l in dir.lines(file) {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            let table = l.strip_prefix('[').and_then(|t| t.strip_suffix(']'));
            let name = table.or_else(|| l.split_once(" = ").map(|(k, _)| k)).unwrap_or_else(|| panic!("{file} 里认不出这一行：{l}"));
            names.insert(name.to_string());
        }
        assert!(names.len() > before, "{file} 里应有配置项");
    }
    let unknown: Vec<&String> = names.iter().filter(|n| !classes.iter().any(|c| has_constant(c, n))).collect();
    assert!(unknown.is_empty(), "jar 的 CarryConfig 里没有这些名字：{unknown:?}");
}
