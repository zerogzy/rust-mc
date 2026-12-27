//! 能力 shaderpack-options 里不用显卡的场景：版面、三种控件、预设、显示的文字、选项文件、翻译缓存的清理。
//! 入口、应用、取消、重置在 client 的 `scenario_shaderpack_options`，重编不卡画面在视图 `shaderpack:options`。

use shaderpack::menu::{self, Cell, Control, Edits, OptionCell, View};
use shaderpack::options::{read_config, write_config};
use shaderpack::{CacheStatus, Env, Pack, Source};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const VSH: &str = "#version 330 compatibility\nvoid main() { gl_Position = ftransform(); }\n";
/// A 开关默认开，B 开关默认关，D 可选 1 2 4 默认 2，E 可选 1 2 默认 1。
const FSH: &str = "#version 330 compatibility
#define A
//#define B
#define D 2 // [1 2 4]
#define E 1 // [1 2]
#ifdef A
#endif
#ifdef B
#endif
void main() { gl_FragData[0] = vec4(float(D) * float(E)); }
";

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = std::env::temp_dir().join(format!("rmc-test-shaderpack-options-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[track_caller]
fn load(extra: &[(&str, &str)], changed: &[(&str, &str)]) -> Pack {
    let files = [("composite.vsh", VSH), ("composite.fsh", FSH)].into_iter().chain(extra.iter().copied());
    let source = Source::from_files("测试", files);
    Pack::load(&source, &map(changed), &Env::default()).unwrap_or_else(|e| panic!("包应该读得进：{e}"))
}

#[track_caller]
fn option<'a>(view: &'a View, name: &str) -> &'a OptionCell {
    let found = view.cells.iter().find_map(|c| match c {
        Cell::Option(o) if o.name == name => Some(o),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("这一屏没有选项 {name}：{view:?}"))
}

/// 这一格显示的值。
#[track_caller]
fn shown(pack: &Pack, edits: &Edits, name: &str) -> String {
    let screen = pack.screens.iter().find(|s| s.1.elements.iter().any(|e| matches!(e, shaderpack::ScreenElement::Option { name: n, .. } if n == name)));
    let view = menu::view(pack, screen.map(|s| s.0.as_str()), edits, "zh_cn");
    match &option(&view, name).control {
        Control::Bool(b) => b.to_string(),
        Control::List { text } | Control::Slider { text, .. } => text.clone(),
    }
}

#[track_caller]
fn profile_label(pack: &Pack, edits: &Edits) -> Option<String> {
    let found = menu::view(pack, None, edits, "zh_cn").cells.into_iter().find_map(|c| match c {
        Cell::Profile { label, .. } => Some(label),
        _ => None,
    });
    found.expect("主屏没有预设那一格")
}

// ---------------------------------------------------------------- 版面照包的写法

// shaderpack-options / 版面照包的写法 / 主屏和子屏（点进去、返回在 client 的测试里）
#[test]
fn main_screen_and_sub_screen() {
    let props = "profile.LOW = !A\nscreen = <profile> A [SUB] <empty> *\nscreen.SUB = D\n";
    let pack = load(&[("shaders.properties", props), ("lang/zh_cn.lang", "screen.SUB=子屏\n")], &[]);
    let main = menu::view(&pack, None, &Edits::new(), "zh_cn");
    assert_eq!((main.title.as_str(), main.back, main.columns), ("测试", false, 2));
    let rows: Vec<&[Cell]> = main.rows().collect();
    assert!(matches!(rows[0], [Cell::Profile { .. }, Cell::Option(o)] if o.name == "A"), "第一行：{:?}", rows[0]);
    assert!(matches!(rows[1], [Cell::Link { screen, label, .. }, Cell::Empty] if screen == "SUB" && label == "子屏"), "第二行：{:?}", rows[1]);
    let rest: Vec<&str> = rows[2..].iter().flat_map(|r| r.iter()).map(|c| match c {
        Cell::Option(o) => o.name.as_str(),
        other => panic!("`*` 里不该有 {other:?}"),
    }).collect();
    assert_eq!(rest, ["B", "E"]);

    let sub = menu::view(&pack, Some("SUB"), &Edits::new(), "zh_cn");
    assert_eq!((sub.title.as_str(), sub.back), ("子屏", true));
    assert!(matches!(&sub.cells[..], [Cell::Option(o)] if o.name == "D"), "{:?}", sub.cells);
    // 没有的子屏当主屏
    assert_eq!(menu::view(&pack, Some("没有"), &Edits::new(), "zh_cn"), main);
}

// shaderpack-options / 版面照包的写法 / 列数（格子的位置在 client 的测试里）
#[test]
fn columns() {
    let pack = load(&[("shaders.properties", "screen = A B D E <empty> A B\nscreen.columns = 3\n")], &[]);
    let view = menu::view(&pack, None, &Edits::new(), "zh_cn");
    assert_eq!(view.columns, 3);
    assert_eq!(view.rows().map(|r| r.len()).collect::<Vec<_>>(), [3, 3, 1]);
}

// ---------------------------------------------------------------- 三种控件

// shaderpack-options / 三种控件 / 开关
#[test]
fn toggle() {
    let pack = load(&[], &[]);
    let mut edits = Edits::new();
    let a = |edits: &Edits| option(&menu::view(&pack, None, edits, "zh_cn"), "A").clone();
    assert_eq!((a(&edits).control, a(&edits).modified, a(&edits).default), (Control::Bool(true), false, true));
    menu::step(&pack, &mut edits, "A", 1);
    assert_eq!((a(&edits).control, a(&edits).modified, a(&edits).default), (Control::Bool(false), true, false));
    menu::step(&pack, &mut edits, "A", 1);
    assert_eq!((a(&edits).control, a(&edits).modified), (Control::Bool(true), false));
}

// shaderpack-options / 三种控件 / 取值列表
#[test]
fn value_list_wraps_both_ways() {
    let pack = load(&[], &[("D", "4")]);
    let mut edits = Edits::new();
    assert_eq!(shown(&pack, &edits, "D"), "4");
    let mut seen = Vec::new();
    for dir in [1, -1, -1] {
        menu::step(&pack, &mut edits, "D", dir);
        seen.push(shown(&pack, &edits, "D"));
    }
    assert_eq!(seen, ["1", "4", "2"]);
    // 4 是正在用的值：换到 2 算改过，换回 4 不算
    assert!(option(&menu::view(&pack, None, &edits, "zh_cn"), "D").modified);
    menu::step(&pack, &mut edits, "D", 1);
    assert!(!option(&menu::view(&pack, None, &edits, "zh_cn"), "D").modified);
}

// shaderpack-options / 三种控件 / 滑条
#[test]
fn slider() {
    let pack = load(&[("shaders.properties", "sliders = D\n")], &[]);
    let mut edits = Edits::new();
    let d = |edits: &Edits| option(&menu::view(&pack, None, edits, "zh_cn"), "D").control.clone();
    assert_eq!(d(&edits), Control::Slider { text: "2".into(), index: Some(1), count: 3 });
    assert!(matches!(option(&menu::view(&pack, None, &edits, "zh_cn"), "E").control, Control::List { .. }), "不在 sliders 里的不是滑条");
    menu::slide(&pack, &mut edits, "D", 1.0);
    assert_eq!(d(&edits), Control::Slider { text: "4".into(), index: Some(2), count: 3 });
    menu::slide(&pack, &mut edits, "D", 0.0);
    assert_eq!(d(&edits), Control::Slider { text: "1".into(), index: Some(0), count: 3 });
    // 中间一段是中间的值，拖出两头不越界
    menu::slide(&pack, &mut edits, "D", 0.5);
    assert_eq!(shown(&pack, &edits, "D"), "2");
    menu::slide(&pack, &mut edits, "D", 7.0);
    assert_eq!(shown(&pack, &edits, "D"), "4");
    menu::slide(&pack, &mut edits, "D", -3.0);
    assert_eq!(shown(&pack, &edits, "D"), "1");
}

// shaderpack-options / 三种控件 / 回到默认值
#[test]
fn shift_click_goes_back_to_default() {
    let pack = load(&[], &[("D", "4"), ("A", "false")]);
    let mut edits = Edits::new();
    menu::reset(&pack, &mut edits, "D");
    menu::reset(&pack, &mut edits, "A");
    assert_eq!((shown(&pack, &edits, "D"), shown(&pack, &edits, "A")), ("2".to_string(), "true".to_string()));
    assert!(option(&menu::view(&pack, None, &edits, "zh_cn"), "D").default);
}

// ---------------------------------------------------------------- 预设

const PROFILES: &str = "profile.LOW = !A D=1\nprofile.HIGH = A D=4\nscreen = <profile> *\n";

// shaderpack-options / 预设 / 换预设
#[test]
fn next_profile_sets_what_it_names() {
    let pack = load(&[("shaders.properties", PROFILES)], &[("A", "false"), ("D", "1")]);
    let mut edits = Edits::new();
    assert_eq!(profile_label(&pack, &edits).as_deref(), Some("LOW"));
    menu::step(&pack, &mut edits, "B", 1);
    assert!(menu::profile(&pack, &mut edits, 1));
    assert_eq!(profile_label(&pack, &edits).as_deref(), Some("HIGH"));
    assert_eq!([shown(&pack, &edits, "A"), shown(&pack, &edits, "D"), shown(&pack, &edits, "B")], ["true", "4", "true"]);
    // 右键是上一个
    assert!(menu::profile(&pack, &mut edits, -1));
    assert_eq!(profile_label(&pack, &edits).as_deref(), Some("LOW"));
    assert_eq!(shown(&pack, &edits, "B"), "true");
    // 没有预设的包点了没反应
    let plain = load(&[], &[]);
    assert!(!menu::profile(&plain, &mut edits.clone(), 1));
}

// shaderpack-options / 预设 / 自定义
#[test]
fn no_matching_profile_is_custom() {
    let pack = load(&[("shaders.properties", PROFILES), ("lang/en_us.lang", "profile.HIGH=High\n")], &[("D", "4")]);
    let mut edits = Edits::new();
    assert_eq!(profile_label(&pack, &edits).as_deref(), Some("High"));
    menu::step(&pack, &mut edits, "D", -1);
    assert_eq!(shown(&pack, &edits, "D"), "2");
    assert_eq!(profile_label(&pack, &edits), None);
    // 对不上时下一个是排最前的（两个预设写的一样多，按写的次序 LOW 在前），上一个是排最后的
    let mut back = edits.clone();
    assert!(menu::profile(&pack, &mut edits, 1));
    assert_eq!(profile_label(&pack, &edits).as_deref(), Some("LOW"));
    assert!(menu::profile(&pack, &mut back, -1));
    assert_eq!(profile_label(&pack, &back).as_deref(), Some("High"));
}

// ---------------------------------------------------------------- 显示的文字

// shaderpack-options / 显示的文字 / 语言回退
#[test]
fn labels_fall_back_to_english_then_the_name() {
    let lang = [("lang/zh_cn.lang", "option.A=甲\n"), ("lang/en_us.lang", "option.A=Alpha\noption.B=Beta\nvalue.D.4=Four\n")];
    let pack = load(&lang, &[("D", "4")]);
    let view = menu::view(&pack, None, &Edits::new(), "zh_cn");
    let label = |n: &str| option(&view, n).label.clone();
    assert_eq!([label("A"), label("B"), label("E")], ["甲", "Beta", "E"]);
    let mut edits = Edits::new();
    assert_eq!(shown(&pack, &edits, "D"), "Four");
    menu::step(&pack, &mut edits, "D", -1);
    assert_eq!(shown(&pack, &edits, "D"), "2");
    // 英文界面不用中文的
    assert_eq!(option(&menu::view(&pack, None, &Edits::new(), "en_us"), "A").label, "Alpha");
}

// shaderpack-options / 显示的文字 / 前后缀和说明（面板在 client 的测试里）
#[test]
fn prefix_suffix_and_comment() {
    let lang = "prefix.D=约\nsuffix.D=倍\noption.D.comment=说明文字\nscreen.SUB.comment=子屏的说明\nprofile.comment=预设的说明\nvalue.D.4=四\n";
    let props = "profile.LOW = !A\nscreen = <profile> [SUB] *\nscreen.SUB = E\n";
    let pack = load(&[("lang/zh_cn.lang", lang), ("shaders.properties", props)], &[]);
    let mut edits = Edits::new();
    assert_eq!(shown(&pack, &edits, "D"), "约2倍");
    let view = menu::view(&pack, None, &edits, "zh_cn");
    assert_eq!(option(&view, "D").comment.as_deref(), Some("说明文字"));
    assert_eq!(option(&view, "A").comment, None);
    assert!(matches!(&view.cells[0], Cell::Profile { comment: Some(c), .. } if c == "预设的说明"), "{:?}", view.cells[0]);
    assert!(matches!(&view.cells[1], Cell::Link { comment: Some(c), .. } if c == "子屏的说明"), "{:?}", view.cells[1]);
    // 取值有翻译的只加前缀，不加后缀（Iris StringElementWidget.createValueLabel）
    menu::step(&pack, &mut edits, "D", 1);
    assert_eq!(shown(&pack, &edits, "D"), "约四");
}

// ---------------------------------------------------------------- 选项文件

// shaderpack-options / 选项文件 / 手改的文件
#[test]
fn hand_edited_option_file() {
    let dir = TempDir::new("file");
    let path = dir.0.join("测试.txt");
    std::fs::write(&path, "# 手写的\n! 也是注释\nD = 4\nA:false\nX=1\n").unwrap();
    let file = read_config(&path).unwrap();
    assert_eq!(file, map(&[("D", "4"), ("A", "false"), ("X", "1")]));
    let pack = load(&[], &file.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>());
    assert_eq!((pack.options.value("D").as_deref(), pack.options.value("A").as_deref()), (Some("4"), Some("false")));
    assert_eq!(pack.options.value("X"), None);

    // 应用一次（没有别的改动）：文件里只剩认识的
    write_config(&path, &pack.options.merged(&file, &Edits::new(), false)).unwrap();
    assert_eq!(read_config(&path).unwrap(), map(&[("A", "false"), ("D", "4")]));
    // 改动盖在文件上；改回默认的那一项不写
    write_config(&path, &pack.options.merged(&file, &map(&[("D", "2"), ("B", "true")]), false)).unwrap();
    assert_eq!(read_config(&path).unwrap(), map(&[("A", "false"), ("B", "true")]));
    // 重置：全部回默认，改动也不要了，文件删掉
    write_config(&path, &pack.options.merged(&file, &map(&[("B", "true")]), true)).unwrap();
    assert!(!path.exists());
}

// ---------------------------------------------------------------- 翻译缓存的清理

/// 存一份翻译结果，返回新出现的那个文件。
#[track_caller]
fn store(dir: &Path, changed: &[(&str, &str)], limit: u64) -> PathBuf {
    let before = cached_files(dir);
    let (t, status) = shaderpack::cache::translate_cached_within(&load(&[], changed), dir, None, limit);
    assert_eq!(status, CacheStatus::Miss);
    assert!(!t.programs.is_empty() && t.programs.values().all(|p| matches!(p, shaderpack::Outcome::Ok(_))), "测试用的包应该翻得过");
    let new: Vec<PathBuf> = cached_files(dir).into_iter().filter(|f| !before.contains(f)).collect();
    assert_eq!(new.len(), 1, "应该正好多出一个文件");
    new[0].clone()
}

fn cached_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rmcsp")).collect();
    v.sort();
    v
}

fn set_age(path: &Path, seconds: u64) {
    std::fs::File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(seconds)).unwrap();
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().len()
}

/// 三份旧的（越前面越久没用），和第四份有多大。`scratch`：量第四份用的临时目录的名字，
/// 测试是并行跑的，每个调用的地方用自己的，不然会撞上别人刚存的那一份。
fn three_old(dir: &Path, scratch: &str) -> ([PathBuf; 3], u64) {
    let old = [("D", "1"), ("D", "4"), ("E", "2")].map(|c| store(dir, &[c], u64::MAX));
    for (i, f) in old.iter().enumerate() {
        set_age(f, 3000 - i as u64 * 1000);
    }
    let scratch = TempDir::new(scratch);
    let fourth = size(&store(&scratch.0, &[("B", "true")], u64::MAX));
    (old, fourth)
}

// shaderpack-options / 翻译缓存的清理 / 超过上限
#[test]
fn cache_drops_the_least_recently_used() {
    let dir = TempDir::new("prune");
    let (old, fourth) = three_old(&dir.0, "prune-size");
    // 上限正好放得下最新的两份：要删两份，删到不超过为止
    let limit = size(&old[2]) + fourth;
    let new = store(&dir.0, &[("B", "true")], limit);
    assert_eq!(cached_files(&dir.0), { let mut v = vec![old[2].clone(), new]; v.sort(); v });

    // 没超过上限时一份也不删
    let dir = TempDir::new("keep");
    let (old, _) = three_old(&dir.0, "keep-size");
    store(&dir.0, &[("B", "true")], u64::MAX);
    assert!(old.iter().all(|f| f.exists()) && cached_files(&dir.0).len() == 4);
}

// shaderpack-options / 翻译缓存的清理 / 用过的算新的
#[test]
fn a_cache_hit_counts_as_use() {
    let dir = TempDir::new("touch");
    let (old, fourth) = three_old(&dir.0, "touch-size");
    let (_, status) = shaderpack::cache::translate_cached_within(&load(&[], &[("D", "1")]), &dir.0, None, u64::MAX);
    assert_eq!(status, CacheStatus::Hit);
    // 放得下三份：只删一份，删的是没被命中过的里最旧的
    let limit = size(&old[0]) + size(&old[2]) + fourth;
    store(&dir.0, &[("B", "true")], limit);
    assert!(old[0].exists(), "刚命中过的被删了");
    assert!(!old[1].exists(), "该删的是最久没用的那一份");
    assert!(old[2].exists());
}

// ---------------------------------------------------------------- 导入和导出

// shaderpack-options / 导入和导出 / 导入（界面上的在 client 的测试里）
#[test]
fn import_starts_from_defaults() {
    let pack = load(&[], &[("A", "false"), ("D", "4")]);
    // 改过的先回到默认；没有的名字、不合法的布尔值不理；没改过、文件里也没有的不记
    let edits = menu::import(&pack, &map(&[("D", "1"), ("X", "9"), ("A", "yes")]));
    assert_eq!(edits, map(&[("A", "true"), ("D", "1")]));
    assert_eq!(menu::import(&pack, &map(&[])), map(&[("A", "true"), ("D", "2")]), "空文件就是全部回默认");
}

// shaderpack-options / 导入和导出 / 导出
#[test]
fn export_copies_the_applied_options() {
    let dir = TempDir::new("export");
    let (from, to) = (dir.0.join("包.txt"), dir.0.join("另存.txt"));
    std::fs::write(&from, "# 手写的\nD = 4\n").unwrap();
    shaderpack::options::export_config(&from, &to).unwrap();
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "D=4\n");
    // 全是默认值时没有选项文件，导出一个空的
    shaderpack::options::export_config(&dir.0.join("没有.txt"), &to).unwrap();
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "");
}
