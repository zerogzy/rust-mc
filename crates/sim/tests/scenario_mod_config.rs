//! 场景测试：mod-config 的前 7 条需求（openspec 变更 mod-config-commands，specs/mod-config/spec.md）：
//! 声明配置项、配置文件名、生成默认的配置文件、读配置文件、改正不合法的值、读不懂的配置文件、自己格式的配置文件。
//!
//! 每个测试函数上面的注释写「mod-config / 需求名 / 场景名」，对应规格里的一个场景。
//!
//! 约定：
//! - 测试模组的 `init` 是函数指针，不能捕获；声明时拿到的句柄存进扩展槽 [`Handles`]，建好以后从 `Hooks` 里取。
//!   每次 `build` 各有一份，测试并行也互不影响。
//! - 文件只写在各测试自己的 [`ConfigDir`]（`rmc-test-` 临时目录，drop 时删掉）里。
//! - 警告收集器看得到并行测试写的警告，所以会触发警告的测试各用各的文件名，按"有一条含这个文件名"查。
//!   默认文件名 `rmc_test_a-client.toml` 只有「改之前有备份」一个测试会改坏它。
//! - 要改值时先生成默认文件，再替换其中一处（[`edit`] 会先确认原文里正好有一处），这样注释和声明的一致，不会因为注释触发改正。

use modtest::ConfigDir;
use sim::hooks::config::{ConfigSpec, ConfigType, ConfigValue};
use sim::hooks::{Env, Hooks, ModDef, Registrar, build};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use world::log::Capture;

// ---------------- 测试模组 ----------------

/// 测试模组声明时拿到的句柄。
#[derive(Default)]
struct Handles {
    enabled: Option<ConfigValue<bool>>,
    count: Option<ConfigValue<i32>>,
    names: Option<ConfigValue<Vec<String>>>,
}

/// 分类 `general`：布尔项 `enabled`（默认 true）、范围 0～10 的整数项 `count`（默认 3），登记成文件 `file`；
/// `file` 是 `None` 时用默认的文件名（client 类型）。
fn standard(r: &mut Registrar, file: Option<&str>) {
    let mut b = ConfigSpec::builder();
    b.push("general");
    let enabled = b.comment("Turn it on").define("enabled", true);
    let count = b.comment("How many").define_in_range("count", 3, 0, 10);
    b.pop();
    match file {
        Some(f) => r.register_config_as(ConfigType::Client, b, f),
        None => r.register_config(ConfigType::Client, b),
    }
    let h = r.ext::<Handles>();
    h.enabled = Some(enabled);
    h.count = Some(count);
}

/// [`standard`] 生成的默认文件的每一行。
const STANDARD_LINES: [&str; 7] =
    ["[general]", "\t#Turn it on", "\tenabled = true", "\t#How many", "\t# Default: 3", "\t# Range: 0 ~ 10", "\tcount = 3"];

/// 只有一个布尔项 `enabled` 的配置，登记成 `ty` 类型；`file` 是 `None` 时用默认的文件名。
fn single(r: &mut Registrar, ty: ConfigType, file: Option<&str>) {
    let mut b = ConfigSpec::builder();
    b.define("enabled", true);
    match file {
        Some(f) => r.register_config_as(ty, b, f),
        None => r.register_config(ty, b),
    }
}

// ---------------- 辅助 ----------------

/// 建事件总线，应当成功。
fn built(mods: &[&ModDef]) -> Hooks {
    match build(mods, &Env::default()) {
        Ok(h) => h,
        Err(e) => panic!("测试模组应能启动：{e}"),
    }
}

/// 建事件总线，应当启动失败，返回报错信息。
fn build_err(m: &[&ModDef]) -> String {
    match build(m, &Env::default()) {
        Ok(_) => panic!("期望启动失败，结果通过了"),
        Err(e) => e,
    }
}

/// 重新建一次并从 `d` 加载，应当成功。
fn loaded(m: &ModDef, d: &ConfigDir) -> Hooks {
    let h = built(&[m]);
    h.load_configs(d.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    h
}

fn enabled(h: &Hooks) -> bool {
    *h.ext::<Handles>().expect("测试模组存了句柄").enabled.as_ref().expect("声明了 enabled").get()
}

fn count(h: &Hooks) -> i32 {
    *h.ext::<Handles>().expect("测试模组存了句柄").count.as_ref().expect("声明了 count").get()
}

fn names(h: &Hooks) -> Vec<String> {
    h.ext::<Handles>().expect("测试模组存了句柄").names.as_ref().expect("声明了 names").get().clone()
}

/// 把文件里的 `from` 换成 `to`（原文里必须正好有一处），返回写进去的内容。
fn edit(d: &ConfigDir, file: &str, from: &str, to: &str) -> String {
    let old = d.read(file);
    assert_eq!(old.matches(from).count(), 1, "{file} 里应正好有一处 {from:?}，实际内容：\n{old}");
    let new = old.replace(from, to);
    d.write(file, &new);
    new
}

/// 按 `old` 的换行写法（换行符、末尾有没有换行）把 `lines` 拼成文件内容。
fn join_like(old: &str, lines: &[&str]) -> String {
    let nl = if old.contains("\r\n") { "\r\n" } else { "\n" };
    let mut s = lines.join(nl);
    if old.ends_with('\n') {
        s.push_str(nl);
    }
    s
}

fn modified(d: &ConfigDir, file: &str) -> std::time::SystemTime {
    std::fs::metadata(d.path().join(file)).and_then(|m| m.modified()).expect("读修改时间")
}

// ---------------- 声明配置项 ----------------

// mod-config / 声明配置项 / 没加载时是默认值
#[test]
fn defaults_before_loading() {
    const FILE: &str = "rmc_test_unloaded.toml";
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some(FILE)) };
    let h = built(&[&M]);
    assert!(enabled(&h), "没加载时 enabled 应是默认值 true");
    assert_eq!(count(&h), 3, "没加载时 count 应是默认值 3");
    // 没给过目录，只能查它可能自作主张去写的地方：当前目录和仓库的 run/config（只看有没有，不写）
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    for dir in [PathBuf::from("."), PathBuf::from("config"), PathBuf::from("run/config"), root.join("run/config"), root.join("config")] {
        assert!(!dir.join(FILE).exists(), "没加载配置，不应写出 {}", dir.join(FILE).display());
    }
}

// mod-config / 声明配置项 / 默认值超出范围
#[test]
fn default_out_of_range_fails() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            b.define_in_range("count", 11, 0, 10);
            r.register_config(ConfigType::Client, b);
        },
    };
    let err = build_err(&[&M]);
    assert!(err.contains("rmc_test_a") && err.contains("count"), "报错里应含有 rmc_test_a 和 count，实际是：{err}");
}

// mod-config / 声明配置项 / 重名的配置项
#[test]
fn duplicate_entry_fails() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            b.push("general");
            b.define("enabled", true);
            b.define("enabled", true);
            b.pop();
            r.register_config(ConfigType::Client, b);
        },
    };
    let err = build_err(&[&M]);
    assert!(err.contains("rmc_test_a") && err.contains("enabled"), "报错里应含有 rmc_test_a 和 enabled，实际是：{err}");
}

// mod-config / 声明配置项 / 没用上的注释
#[test]
fn dangling_comment_fails() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            b.define("enabled", true);
            b.comment("Nothing follows");
            r.register_config(ConfigType::Client, b);
        },
    };
    let err = build_err(&[&M]);
    assert!(err.contains("rmc_test_a"), "报错里应含有 rmc_test_a，实际是：{err}");
}

// ---------------- 配置文件名 ----------------

// mod-config / 配置文件名 / 默认的文件名
#[test]
fn default_file_names() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            single(r, ConfigType::Client, None);
            single(r, ConfigType::Local, None);
        },
    };
    let d = ConfigDir::new();
    loaded(&M, &d);
    assert_eq!(d.files(), ["rmc_test_a-client.toml", "rmc_test_a-local.toml"]);
}

// mod-config / 配置文件名 / 自己指定的文件名
#[test]
fn custom_file_name() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| single(r, ConfigType::Local, Some("other-common.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    assert_eq!(d.files(), ["other-common.toml"], "应只有自己指定的文件名，没有 rmc_test_a-local.toml");
}

// mod-config / 配置文件名 / 文件名冲突
#[test]
fn file_name_conflict_fails() {
    static A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| single(r, ConfigType::Client, Some("same.toml")) };
    static B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: |r| single(r, ConfigType::Client, Some("same.toml")) };
    let err = build_err(&[&A, &B]);
    for s in ["same.toml", "rmc_test_a", "rmc_test_b"] {
        assert!(err.contains(s), "报错里应含有 {s}，实际是：{err}");
    }
}

// ---------------- 生成默认的配置文件 ----------------

// mod-config / 生成默认的配置文件 / 写出的内容
#[test]
fn default_file_content() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            b.push("general");
            b.comment("Turn it on").define("enabled", true);
            b.comment("How strong").define_in_range("alpha", 0.65, 0.0, 1.0);
            b.define_list("names", vec!["a".to_string(), "b".to_string()], |_| true);
            b.pop();
            r.register_config(ConfigType::Client, b);
        },
    };
    let d = ConfigDir::new();
    assert!(!d.path().exists(), "加载之前目录还不存在，由加载来建");
    loaded(&M, &d);
    assert_eq!(
        d.lines("rmc_test_a-client.toml"),
        [
            "[general]",
            "\t#Turn it on",
            "\tenabled = true",
            "\t#How strong",
            "\t# Default: 0.65",
            "\t# Range: 0.0 ~ 1.0",
            "\talpha = 0.65",
            "\tnames = [\"a\", \"b\"]",
        ]
    );
    // 换行用系统的
    let raw = d.read("rmc_test_a-client.toml");
    let (lf, crlf) = (raw.matches('\n').count(), raw.matches("\r\n").count());
    assert_eq!(crlf, if cfg!(windows) { lf } else { 0 }, "换行应全用系统的，实际内容：{raw:?}");
}

// mod-config / 生成默认的配置文件 / 只有一头的范围
#[test]
fn one_sided_range() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            b.define_in_range("limit", 10, 1, i32::MAX);
            r.register_config(ConfigType::Client, b);
        },
    };
    let d = ConfigDir::new();
    loaded(&M, &d);
    let lines = d.lines("rmc_test_a-client.toml");
    assert!(lines.iter().any(|l| l == "# Range: > 1"), "应有一行 `# Range: > 1`，实际是：{lines:?}");
}

// mod-config / 生成默认的配置文件 / 写出来的文件再读不改动
#[test]
fn generated_file_is_stable() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("stable.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    let first = d.read("stable.toml");
    assert_eq!(d.lines("stable.toml"), STANDARD_LINES);
    loaded(&M, &d);
    assert_eq!(d.read("stable.toml"), first, "再加载一次，文件内容应不变");
    assert_eq!(d.files(), ["stable.toml"], "不应有备份文件");
}

// ---------------- 读配置文件 ----------------

// mod-config / 读配置文件 / 读到改过的值
#[test]
fn reads_changed_value() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("changed.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    let before = edit(&d, "changed.toml", "count = 3", "count = 7");
    let time = modified(&d, "changed.toml");
    let h = loaded(&M, &d);
    assert_eq!(count(&h), 7);
    assert!(enabled(&h), "没改的 enabled 还是 true");
    assert_eq!(d.read("changed.toml"), before, "正确的文件内容应不变");
    assert_eq!(modified(&d, "changed.toml"), time, "正确的文件不应被改写");
    assert_eq!(d.files(), ["changed.toml"], "不应有备份文件");
}

// mod-config / 读配置文件 / 值的先后不影响
#[test]
fn order_does_not_matter() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("order.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    assert_eq!(d.lines("order.toml"), STANDARD_LINES, "默认文件应是 enabled 在前、count 在后");
    // count 连同它的注释挪到 enabled 前面，两个值都改成不是默认值
    let swapped = join_like(
        &d.read("order.toml"),
        &["[general]", "\t#How many", "\t# Default: 3", "\t# Range: 0 ~ 10", "\tcount = 7", "\t#Turn it on", "\tenabled = false"],
    );
    d.write("order.toml", &swapped);
    let h = loaded(&M, &d);
    assert_eq!(count(&h), 7);
    assert!(!enabled(&h), "enabled 应是文件里的 false");
    assert_eq!(d.read("order.toml"), swapped, "文件内容应不变");
    assert_eq!(d.files(), ["order.toml"], "不应有备份文件");
}

// ---------------- 改正不合法的值 ----------------

// mod-config / 改正不合法的值 / 超出范围的数字
#[test]
fn out_of_range_is_clamped() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("over_range.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    edit(&d, "over_range.toml", "count = 3", "count = 99");
    edit(&d, "over_range.toml", "enabled = true", "enabled = false");
    let log = Capture::start();
    let h = loaded(&M, &d);
    assert_eq!(count(&h), 10, "99 应改成最近的边界 10");
    assert!(!enabled(&h), "合法的 false 应保留");
    assert_eq!(
        d.lines("over_range.toml"),
        ["[general]", "\t#Turn it on", "\tenabled = false", "\t#How many", "\t# Default: 3", "\t# Range: 0 ~ 10", "\tcount = 10"]
    );
    assert!(log.has("over_range.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 改正不合法的值 / 类型不对
#[test]
fn wrong_type_becomes_default() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("wrong_type.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    edit(&d, "wrong_type.toml", "count = 3", "count = \"many\"");
    let log = Capture::start();
    let h = loaded(&M, &d);
    assert_eq!(count(&h), 3);
    assert_eq!(d.lines("wrong_type.toml"), STANDARD_LINES, "文件里应改回 count = 3");
    assert!(log.has("wrong_type.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 改正不合法的值 / 列表里有坏元素
#[test]
fn bad_list_elements_are_removed() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            let names = b.define_list("names", vec!["a".to_string(), "b".to_string()], |_| true);
            r.register_config_as(ConfigType::Client, b, "bad_list.toml");
            r.ext::<Handles>().names = Some(names);
        },
    };
    let d = ConfigDir::new();
    loaded(&M, &d);
    edit(&d, "bad_list.toml", r#"names = ["a", "b"]"#, r#"names = ["a", 5, "c"]"#);
    let log = Capture::start();
    let h = loaded(&M, &d);
    assert_eq!(names(&h), ["a", "c"]);
    assert_eq!(d.lines("bad_list.toml"), [r#"names = ["a", "c"]"#]);
    assert!(log.has("bad_list.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 改正不合法的值 / 缺项和多余的项
#[test]
fn missing_added_and_unknown_removed() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("missing.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    assert_eq!(d.lines("missing.toml"), STANDARD_LINES);
    let text = join_like(&d.read("missing.toml"), &["[general]", "\t#Turn it on", "\tenabled = true", "\tunknown = 1"]);
    d.write("missing.toml", &text);
    let log = Capture::start();
    let h = loaded(&M, &d);
    assert_eq!(count(&h), 3);
    let lines = d.lines("missing.toml");
    assert!(lines.iter().any(|l| l == "\tcount = 3"), "应补上 count = 3，实际是：{lines:?}");
    assert!(!d.read("missing.toml").contains("unknown"), "应删掉 unknown，实际是：{lines:?}");
    assert!(log.has("missing.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 改正不合法的值 / 改之前有备份
#[test]
fn backup_before_correction() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, None) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    let before = edit(&d, "rmc_test_a-client.toml", "count = 3", "count = 99");
    let log = Capture::start();
    loaded(&M, &d);
    assert_eq!(d.read("rmc_test_a-client-1.toml.bak"), before, "备份应和加载之前的文件一样");
    assert_ne!(d.read("rmc_test_a-client.toml"), before, "原文件应改正过");
    assert_eq!(d.files(), ["rmc_test_a-client-1.toml.bak", "rmc_test_a-client.toml"]);
    assert!(log.has("rmc_test_a-client.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 改正不合法的值 / 备份最多五份
#[test]
fn at_most_five_backups() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("five.toml")) };
    let d = ConfigDir::new();
    loaded(&M, &d);
    let mut current = "count = 3";
    let mut written = Vec::new();
    for bad in 91..=96 {
        written.push(edit(&d, "five.toml", current, &format!("count = {bad}")));
        loaded(&M, &d);
        // 每次都改正成上限，下一次从这里改
        current = "count = 10";
    }
    assert_eq!(
        d.files(),
        ["five-1.toml.bak", "five-2.toml.bak", "five-3.toml.bak", "five-4.toml.bak", "five-5.toml.bak", "five.toml"]
    );
    // -1 是最新的（96），-5 是最旧的（92），91 已经挤掉
    for n in 1..=5 {
        let text = d.read(&format!("five-{n}.toml.bak"));
        assert_eq!(text, written[6 - n], "备份 -{n} 应是 count = {} 的那一份", 97 - n);
    }
}

// ---------------- 读不懂的配置文件 ----------------

// mod-config / 读不懂的配置文件 / 坏文件重建
#[test]
fn unparsable_file_is_rebuilt() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("broken.toml")) };
    let d = ConfigDir::new();
    d.write("broken.toml", "[general");
    let log = Capture::start();
    let h = loaded(&M, &d);
    assert!(enabled(&h), "enabled 应是默认值 true");
    assert_eq!(count(&h), 3, "count 应是默认值 3");
    assert_eq!(d.lines("broken.toml"), STANDARD_LINES, "文件应按默认值重新生成");
    assert_eq!(d.read("broken-1.toml.bak"), "[general", "备份应是原来的内容");
    assert_eq!(d.files(), ["broken-1.toml.bak", "broken.toml"]);
    assert!(log.has("broken.toml"), "应有一条含文件名的警告，收到的是：{:?}", log.lines());
}

// mod-config / 读不懂的配置文件 / 写不了
#[test]
fn unwritable_dir_fails() {
    static M: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: |r| standard(r, Some("unwritable.toml")) };
    // 普通文件放在临时目录里面，drop 时能一起删掉
    let d = ConfigDir::new();
    d.write("config", "not a directory");
    let blocked = d.path().join("config");
    assert!(blocked.is_file(), "配置目录的路径上应是一个普通文件");
    let err = built(&[&M]).load_configs(&blocked).expect_err("配置目录建不了，加载应返回错误");
    assert!(err.contains("unwritable.toml"), "错误里应含有配置文件名，实际是：{err}");
    assert_eq!(d.read("config"), "not a directory", "原来的普通文件不应被动");
}

// ---------------- 自己格式的配置文件 ----------------

/// 回调每次调用时记下的目录和当时 `enabled` 的值。
#[derive(Default, Clone)]
struct Calls(Arc<Mutex<Vec<(PathBuf, bool)>>>);

// mod-config / 自己格式的配置文件 / 回调拿到目录
#[test]
fn config_dir_callback() {
    static M: ModDef = ModDef {
        id: "rmc_test_a",
        deps: &[],
        init: |r| {
            let mut b = ConfigSpec::builder();
            let enabled = b.define("enabled", true);
            r.register_config_as(ConfigType::Client, b, "callback.toml");
            let calls = r.ext::<Calls>().clone();
            r.on_config_dir(move |dir| calls.0.lock().unwrap().push((dir.to_path_buf(), *enabled.get())));
        },
    };
    let d = ConfigDir::new();
    d.write("callback.toml", "enabled = false\n");
    let h = built(&[&M]);
    let calls = h.ext::<Calls>().expect("测试模组存了记录").clone();
    assert!(calls.0.lock().unwrap().is_empty(), "加载之前不应调回调");
    h.load_configs(d.path()).unwrap_or_else(|e| panic!("加载配置应成功：{e}"));
    assert_eq!(*calls.0.lock().unwrap(), [(d.path().to_path_buf(), false)], "应正好调一次，拿到这个目录和文件里的 false");
}
