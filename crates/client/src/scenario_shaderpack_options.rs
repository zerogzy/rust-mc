//! 光影包选项界面的场景（openspec shaderpack-options）里要菜单和 `Loader` 的部分，都不开窗口、不用显卡：
//! 入口、点进子屏和返回、格子的位置、鼠标的三种操作、提示、应用、取消、重置、新的值编不过。
//! 版面、预设、文字、选项文件、缓存在 `crates/shaderpack/tests/scenario/shaderpack_options.rs`，重编不卡画面在视图 `shaderpack:options`。

use super::*;
use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, Page};
use crate::options::Options;
use shaderpack::menu::Edits;
use std::sync::{Mutex, MutexGuard};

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
const PROPS: &str = "profile.LOW = !A D=1\nprofile.HIGH = A D=4\nscreen = <profile> A [SUB] <empty> *\nscreen.SUB = D\nsliders = D\n";
const LANG: &str = "option.D=档位\noption.D.comment=说明文字\nscreen.SUB=子屏\n";

/// 「正在用的包」是全局的一份，用到它的测试一个一个跑。
static ONE: Mutex<()> = Mutex::new(());

fn pack_of(props: &str, changed: &[(&str, &str)]) -> Arc<Pack> {
    pack_with(props, LANG, changed)
}

fn pack_with(props: &str, lang: &str, changed: &[(&str, &str)]) -> Arc<Pack> {
    let files = [("composite.vsh", VSH), ("composite.fsh", FSH), ("shaders.properties", props), ("lang/zh_cn.lang", lang)];
    let changed = changed.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    Arc::new(Pack::load(&Source::from_files("测试", files), &changed, &Env::default()).unwrap_or_else(|e| panic!("包应该读得进：{e}")))
}

struct Stage {
    g: Gui,
    m: Menu,
    o: Options,
    _one: MutexGuard<'static, ()>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        set_current(None);
    }
}

/// 视频设置页开着，「正在用的包」是 `pack`，设置里选的是 `chosen`。
fn stage(pack: Option<Arc<Pack>>, chosen: Option<&str>) -> Stage {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    set_current(pack);
    let o = Options { shader_pack: chosen.map(str::to_string), ..Options::default() };
    assert_eq!(o.language, "zh_cn", "前提：默认语言是中文");
    let mut g = Gui::new(None, None, "zh_cn");
    g.resize(1280, 720);
    let mut m = Menu::title(&mut g, &o, false);
    m.test_open(&mut g, &o, "video");
    Stage { g, m, o, _one: one }
}

impl Stage {
    /// 选项界面开着。
    fn options(pack: Arc<Pack>) -> Stage {
        let mut s = stage(Some(pack), Some("测试"));
        s.m.test_click(&mut s.g, &mut s.o, "Open(PackOptions)");
        assert!(s.m.page() == Page::PackOptions, "前提：选项界面打开了");
        s
    }

    /// 这一页的控件 (id, 能不能点, 名字, 值)。
    fn widgets(&mut self) -> Vec<(String, bool, String, String)> {
        self.m.test_detail(&mut self.g, &self.o).into_iter().map(|w| (w.id, w.active, w.label, w.aux)).collect()
    }

    #[track_caller]
    fn detail(&mut self, id: &str) -> crate::gui::menu::TestWidget {
        let all = self.m.test_detail(&mut self.g, &self.o);
        let ids: Vec<String> = all.iter().map(|w| w.id.clone()).collect();
        all.into_iter().find(|w| w.id == id).unwrap_or_else(|| panic!("没有控件 {id}：{ids:?}"))
    }

    /// 名字是 `label` 的那一格的 id 和值。
    #[track_caller]
    fn cell(&mut self, label: &str) -> (String, String) {
        let all = self.widgets();
        let w = all.iter().find(|w| w.0.starts_with("PackCell(") && w.2 == label).unwrap_or_else(|| panic!("这一屏没有 {label}：{all:?}"));
        (w.0.clone(), w.3.clone())
    }

    /// 真的拿鼠标点：`button` 0 左 1 右。
    #[track_caller]
    fn click(&mut self, id: &str, button: u16, shift: bool) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, button, shift);
        self.m.mouse_up();
    }

    /// 鼠标挪到 `id` 上，`now` 那一刻的说明面板。
    fn point(&mut self, id: &str, now: Instant) -> Option<(String, Vec<String>, [f32; 4])> {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.test_panel(&mut self.g, &self.o, now)
    }

    /// 从别处挪到 `id` 上，停 `ms` 毫秒以后的说明面板。
    fn rest(&mut self, id: &str, ms: u64) -> Option<(String, Vec<String>, [f32; 4])> {
        let t = Instant::now();
        self.g.mouse = (0.0, 0.0);
        assert_eq!(self.m.test_panel(&mut self.g, &self.o, t), None, "鼠标不在格子上");
        assert_eq!(self.point(id, t), None, "刚停上去");
        self.point(id, t + std::time::Duration::from_millis(ms))
    }

    /// 过了 `ms` 毫秒，标题下面的提示。
    fn notice(&mut self, ms: u64) -> Option<String> {
        self.m.test_notice(&mut self.g, &self.o, Instant::now() + std::time::Duration::from_millis(ms))
    }

    /// 交给 main 的「应用选项」，取走。
    fn applied(&mut self) -> Vec<(Edits, bool)> {
        let all = std::mem::take(&mut self.m.cmds);
        all.into_iter().filter_map(|c| if let Cmd::PackOptions { edits, reset } = c { Some((edits, reset)) } else { None }).collect()
    }
}

fn edits(pairs: &[(&str, &str)]) -> Edits {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("rmc-test-pack-options-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}

/// 选了「测试」、已经读好的 `Loader`。
fn loader(pack: Arc<Pack>) -> Loader {
    let mut l = Loader { chosen: Some("测试".into()), ..Loader::default() };
    l.keep(Some(pack));
    l
}

// ---------------------------------------------------------------- 选项界面的入口

// shaderpack-options / 选项界面的入口 / 打开
#[test]
fn 打开() {
    let mut s = stage(Some(pack_of(PROPS, &[])), Some("测试"));
    let w = s.detail("Open(PackOptions)");
    assert!(w.active && w.tip.is_none(), "有包可调时「选项」能点");
    // 和「光影包」在同一行、在它右边
    let pack = s.detail("Opt(ShaderPack)");
    assert!(w.r[1] == pack.r[1] && w.r[0] >= pack.r[0] + pack.r[2], "选项 {:?}，光影包 {:?}", w.r, pack.r);
    s.m.test_click(&mut s.g, &mut s.o, "Open(PackOptions)");
    assert!(s.m.page() == Page::PackOptions);
    let all = s.widgets();
    assert!(all.iter().any(|w| w.0 == "None" && w.2 == "测试"), "标题应是包名：{all:?}");
    assert!(!all.iter().any(|w| w.0 == "PackBack"), "主屏没有返回");
}

// shaderpack-options / 选项界面的入口 / 没有包可调
#[test]
fn 没有包可调() {
    for (chosen, word) in [(None, "先选"), (Some("测试"), "还没读好")] {
        let mut s = stage(None, chosen);
        let w = s.detail("Open(PackOptions)");
        assert!(!w.active, "{chosen:?}：没有包可调时不能点");
        assert!(w.tip.as_deref().is_some_and(|t| t.contains(word)), "{chosen:?}：提示里要写原因：{:?}", w.tip);
        // 真去点也打不开
        s.click("Open(PackOptions)", 0, false);
        assert!(s.m.page() == Page::Video);
    }
    // 包里一个选项都没有
    let files = [("final.vsh", VSH), ("final.fsh", "#version 330 compatibility\nvoid main() { gl_FragData[0] = vec4(1.0); }\n")];
    let plain = Arc::new(Pack::load(&Source::from_files("空", files), &BTreeMap::new(), &Env::default()).unwrap());
    let mut s = stage(Some(plain), Some("空"));
    let w = s.detail("Open(PackOptions)");
    assert!(!w.active && w.tip.as_deref().is_some_and(|t| t.contains("没有选项")), "{:?}", w.tip);
}

// ---------------------------------------------------------------- 版面照包的写法

// shaderpack-options / 版面照包的写法 / 主屏和子屏（每一格是什么在 shaderpack 的测试里）
#[test]
fn 点进子屏再返回() {
    let mut s = Stage::options(pack_of(PROPS, &[]));
    let main = s.widgets();
    let (link, _) = s.cell("子屏");
    assert_eq!(link, "PackCell(2)");
    s.click(&link, 0, false);
    let sub = s.widgets();
    assert!(sub.iter().any(|w| w.0 == "None" && w.2 == "子屏"), "标题应是子屏的名字：{sub:?}");
    let cells: Vec<&str> = sub.iter().filter(|w| w.0.starts_with("PackCell(")).map(|w| w.2.as_str()).collect();
    assert_eq!(cells, ["档位: "], "子屏里只有 D");
    s.click("PackBack", 0, false);
    assert_eq!(s.widgets(), main, "返回以后是主屏");
}

// shaderpack-options / 版面照包的写法 / 列数
#[test]
fn 一行三格() {
    let mut s = Stage::options(pack_of("screen = A B D E A B D\nscreen.columns = 3\n", &[]));
    let r: Vec<[f32; 4]> = (0..7).map(|i| s.detail(&format!("PackCell({i})")).r).collect();
    for row in r.chunks(3) {
        assert!(row.iter().all(|c| c[1] == row[0][1] && c[2] == row[0][2] && c[3] == row[0][3]), "同一行的格子一样高、一样宽：{row:?}");
        assert!(row.windows(2).all(|p| p[1][0] >= p[0][0] + p[0][2]), "从左到右、不重叠：{row:?}");
    }
    assert!(r[3][1] > r[0][1] && r[6][1] > r[3][1], "三行");
    assert_eq!((r[3][0], r[6][0]), (r[0][0], r[0][0]), "每行从同一处开始");
    assert!(r[2][0] + r[2][2] <= r[0][0] + 400.0, "一行不超过 400 宽");
}

// ---------------------------------------------------------------- 三种控件（真的拿鼠标点）

// shaderpack-options / 三种控件 / 开关、取值列表、回到默认值
#[test]
fn 鼠标点开关和取值() {
    let mut s = Stage::options(pack_of("screen = A E D\n", &[("D", "4")]));
    let (a, on) = s.cell("A: ");
    assert_eq!(on, "开");
    s.click(&a, 0, false);
    assert_eq!(s.cell("A: ").1, "关");
    // 左键下一个、右键上一个，到头绕回去
    let (d, now) = s.cell("档位: ");
    assert_eq!(now, "4");
    let mut seen = Vec::new();
    for button in [0, 1, 1] {
        s.click(&d, button, false);
        seen.push(s.cell("档位: ").1);
    }
    assert_eq!(seen, ["1", "4", "2"]);
    // 按住 Shift 点：回默认。D 默认 2，先换到别的再回来
    s.click(&d, 0, false);
    assert_eq!(s.cell("档位: ").1, "4");
    s.click(&d, 0, true);
    assert_eq!(s.cell("档位: ").1, "2");
    s.click(&a, 1, true);
    assert_eq!(s.cell("A: ").1, "开");
    assert!(s.applied().is_empty(), "只是点，没有应用");
}

// shaderpack-options / 三种控件 / 滑条
#[test]
fn 拖滑条() {
    let mut s = Stage::options(pack_of("screen = D A\nsliders = D\n", &[]));
    let (d, now) = s.cell("档位: ");
    assert_eq!(now, "2");
    let r = s.detail(&d).r;
    let y = s.m.test_center(&mut s.g, &s.o, &d).1;
    // 在中间按下，拖到最右，再拖到最左，值跟着变
    s.g.mouse = (r[0] + r[2] / 2.0, y);
    s.m.mouse_down(&mut s.g, &mut s.o, 0, false);
    assert_eq!(s.cell("档位: ").1, "2");
    s.g.mouse = (r[0] + r[2] + 50.0, y);
    s.m.mouse_move(&mut s.g, &mut s.o, 0.0);
    assert_eq!(s.cell("档位: ").1, "4");
    s.g.mouse = (r[0] - 50.0, y);
    s.m.mouse_move(&mut s.g, &mut s.o, 0.0);
    assert_eq!(s.cell("档位: ").1, "1");
    s.m.mouse_up();
    // 松手以后鼠标再动不改值
    s.g.mouse = (r[0] + r[2], y);
    s.m.mouse_move(&mut s.g, &mut s.o, 0.0);
    assert_eq!(s.cell("档位: ").1, "1");
}

// shaderpack-options / 预设 / 换预设（在界面上点）
#[test]
fn 点预设() {
    let mut s = Stage::options(pack_of(PROPS, &[("A", "false"), ("D", "1")]));
    let (p, now) = s.cell("预设: ");
    assert_eq!(now, "LOW");
    s.click(&p, 0, false);
    assert_eq!((s.cell("预设: ").1, s.cell("A: ").1), ("HIGH".to_string(), "开".to_string()));
    s.click(&p, 1, false);
    assert_eq!(s.cell("预设: ").1, "LOW");
    let (b, _) = s.cell("B: ");
    s.click(&b, 0, false);
    assert_eq!(s.cell("预设: ").1, "LOW", "预设没写到的选项不影响它");
    let (a, _) = s.cell("A: ");
    s.click(&a, 0, false);
    assert_eq!(s.cell("预设: ").1, "自定义");
}

// shaderpack-options / 显示的文字 / 前后缀和说明（面板里）
#[test]
fn 说明里有名字和说明() {
    let mut s = Stage::options(pack_of("screen = D A\n", &[]));
    let (d, _) = s.cell("档位: ");
    let (title, body, _) = s.rest(&d, 600).expect("有说明的选项要有说明面板");
    assert_eq!((title.as_str(), body), ("档位", vec!["说明文字".to_string()]));
    let (a, _) = s.cell("A: ");
    assert_eq!(s.rest(&a, 5000), None, "没有说明的不出面板");
}

// ---------------------------------------------------------------- 说明面板

// shaderpack-options / 说明面板 / 停够了才出
#[test]
fn 停够了才出说明() {
    let mut s = Stage::options(pack_of("screen = D A\n", &[]));
    let (d, _) = s.cell("档位: ");
    assert_eq!(s.rest(&d, 400), None, "0.4 秒还不出");
    let (title, body, [x, y, w, h]) = s.rest(&d, 600).expect("0.6 秒该出了");
    assert_eq!(title, "档位");
    assert_eq!(body.len(), 1);
    let (sw, sh) = s.g.size;
    assert_eq!((x, w), ((sw / 2.0).floor() - 157.0, 314.0), "底部居中");
    assert_eq!((y + h, h), (sh - 4.0, 50.0), "说明短的面板高 50");
}

// shaderpack-options / 说明面板 / 换了格子重新计时
#[test]
fn 换格子重新计时() {
    let lang = "option.D=档位\noption.D.comment=说明文字\noption.E=另一个\noption.E.comment=别的说明\n";
    let mut s = Stage::options(pack_with("screen = D E\n", lang, &[]));
    let ((d, _), (e, _)) = (s.cell("档位: "), s.cell("另一个: "));
    let t = Instant::now();
    let at = |ms: u64| t + std::time::Duration::from_millis(ms);
    assert_eq!(s.point(&d, at(0)), None);
    assert!(s.point(&d, at(600)).is_some(), "前提：第一格的出来了");
    assert_eq!(s.point(&e, at(600)), None, "刚换过来不出");
    assert_eq!(s.point(&e, at(1000)), None, "从换过来的时候算起");
    assert_eq!(s.point(&e, at(1200)).map(|p| (p.0, p.1)), Some(("另一个".into(), vec!["别的说明".into()])));
}

// shaderpack-options / 说明面板 / 按句子断行
#[test]
fn 说明按句子断行() {
    // 没有官方字体时一个字的宽度不同，写得足够长，哪种都折成三行以上
    let long = "很长的一句".repeat(60);
    let lang = format!("option.D=档位\noption.D.comment=First. Second sentence.\noption.E=另一个\noption.E.comment=§c{long}\n");
    let mut s = Stage::options(pack_with("screen = D E\n", &lang, &[]));
    let ((d, _), (e, _)) = (s.cell("档位: "), s.cell("另一个: "));
    assert_eq!(s.rest(&d, 600).expect("有说明").1, ["First", "Second sentence"]);
    let (_, body, r) = s.rest(&e, 600).expect("有说明");
    assert!(body.len() > 2, "太长的折行：{body:?}");
    assert!(body.iter().all(|l| l.starts_with("§c")), "折下去的还是红的：{body:?}");
    assert_eq!(body.concat().replace("§c", ""), long, "一个字不丢");
    assert_eq!(r[3], (18.0 + body.len() as f32 * 10.0).max(50.0));
}

// ---------------------------------------------------------------- 导入和导出

/// 选文件窗口的替身：不管一开始指着哪，选它旁边的 `换着用.txt`。
fn pick_beside(_save: bool, start: PathBuf, done: Box<dyn FnOnce(PathBuf) + Send>) {
    done(start.with_file_name("换着用.txt"));
}

fn never(_: bool, _: PathBuf, _: Box<dyn FnOnce(PathBuf) + Send>) {
    panic!("不该弹选文件窗口");
}

// shaderpack-options / 导入和导出 / 导入
#[test]
fn 导入() {
    let d = temp("import");
    let pack = pack_of("screen = D A\n", &[("A", "false"), ("D", "4")]);
    let config = d.0.join("测试.txt");
    std::fs::write(&config, "A=false\nD=4\n").unwrap();
    std::fs::write(d.0.join("换着用.txt"), "D=1\nX=9\n").unwrap();
    let mut s = Stage::options(pack.clone());
    s.o.fullscreen = false;
    s.m.test_pack_files(&d.0, pick_beside);
    assert_eq!((s.cell("A: ").1, s.cell("档位: ").1), ("关".into(), "4".into()), "前提：现在是应用过的值");
    s.click("PackImport", 0, false);
    assert_eq!((s.cell("A: ").1, s.cell("档位: ").1), ("开".into(), "1".into()));
    assert_eq!(s.notice(0).as_deref(), Some("§e§o已从“换着用.txt”导入光影设置"));
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "A=false\nD=4\n", "没应用，选项文件不变");
    assert!(s.applied().is_empty(), "导入不自动应用");
    s.click("PackApply", 0, false);
    let cmds = s.applied();
    let [(edits, false)] = cmds.as_slice() else { panic!("应该应用一次：{cmds:?}") };
    let mut l = loader(pack);
    l.apply_options_in(&d.0, edits, false);
    assert_eq!(std::fs::read_to_string(&config).unwrap(), "D=1\n");
}

// shaderpack-options / 导入和导出 / 导出
#[test]
fn 导出再导入() {
    let d = temp("export");
    std::fs::write(d.0.join("测试.txt"), "D=4\n").unwrap();
    let mut s = Stage::options(pack_of("screen = D A\n", &[("D", "4")]));
    s.o.fullscreen = false;
    s.m.test_pack_files(&d.0, pick_beside);
    let (a, _) = s.cell("A: ");
    s.click(&a, 0, false);
    assert_eq!(s.cell("A: ").1, "关", "前提：改了没应用");
    s.click("PackExport", 0, false);
    assert_eq!(std::fs::read_to_string(d.0.join("换着用.txt")).unwrap(), "D=4\n", "只有应用过的");
    s.click("PackImport", 0, false);
    assert_eq!((s.cell("A: ").1, s.cell("档位: ").1), ("开".into(), "4".into()));
}

// shaderpack-options / 导入和导出 / 读不了的文件
#[test]
fn 导入失败() {
    let d = temp("bad");
    let mut s = Stage::options(pack_of("screen = D A\n", &[]));
    s.o.fullscreen = false;
    s.m.test_pack_files(&d.0, pick_beside);
    let (a, _) = s.cell("A: ");
    s.click(&a, 0, false);
    s.click("PackImport", 0, false);
    assert_eq!(s.notice(0).as_deref(), Some("§c§o导入光影设置文件“换着用.txt”失败"), "没有这个文件");
    assert_eq!(s.cell("A: ").1, "关", "攒着的改动还在");
    assert_eq!(s.notice(5000), None, "5 秒后没了");
    for name in ["一.txt", "二.txt"] {
        let f = d.0.join(name);
        std::fs::write(&f, "D=1\n").unwrap();
        s.m.drop_file(&s.g, f);
    }
    assert_eq!(s.notice(0).as_deref(), Some("§c§o无法导入多个光影设置文件！"));
    assert_eq!((s.cell("A: ").1, s.cell("档位: ").1), ("关".into(), "2".into()), "选项都没变");
    s.m.drop_file(&s.g, d.0.join("一.txt"));
    assert_eq!((s.cell("A: ").1, s.cell("档位: ").1), ("开".into(), "1".into()), "拖一个就是导入它");
}

// shaderpack-options / 导入和导出 / 全屏
#[test]
fn 全屏时不弹窗口() {
    let mut s = Stage::options(pack_of("screen = D A\n", &[]));
    s.o.fullscreen = true;
    s.m.test_pack_files(Path::new("没有这个目录"), never);
    for id in ["PackImport", "PackExport"] {
        s.click(id, 0, false);
        assert_eq!(s.notice(0).as_deref(), Some("§c§l请先禁用全屏！"));
    }
}

// ---------------------------------------------------------------- 应用、取消、重置

// shaderpack-options / 应用、取消、重置 / 应用才生效
#[test]
fn 应用才生效() {
    let dir = temp("apply");
    let file = dir.0.join("测试.txt");
    let pack = pack_of(PROPS, &[]);
    // 先开界面（拿到串行的锁），再造 `Loader`：它也要写「正在用的包」
    let mut s = Stage::options(pack.clone());
    let mut l = loader(pack);
    assert!(!s.detail("PackApply").active, "没改动时「应用」不能点");
    let (a, _) = s.cell("A: ");
    s.click(&a, 0, false);
    assert!(s.applied().is_empty() && !file.exists() && !l.busy(), "没点应用：文件没变，包没重编");
    assert!(s.detail("PackApply").active);

    s.click("PackApply", 0, false);
    let sent = s.applied();
    assert_eq!(sent, [(edits(&[("A", "false")]), false)]);
    assert!(s.m.page() == Page::PackOptions, "应用以后还在这一页");
    assert!(!s.detail("PackApply").active, "应用以后没有攒着的改动");
    l.apply_options_in(&dir.0, &sent[0].0, sent[0].1);
    assert_eq!(shaderpack::options::read_config(&file).unwrap(), edits(&[("A", "false")]));
    assert!(l.busy(), "包开始重编");
    // 不等那 0.6 秒
    assert!(l.want.as_ref().is_some_and(|w| w.0.as_deref() == Some("测试") && w.1.elapsed() >= SETTLE));
}

// shaderpack-options / 应用、取消、重置 / 应用才生效（「完成」和 Esc 先应用再走）
#[test]
fn 完成先应用再走() {
    for esc in [false, true] {
        let mut s = Stage::options(pack_of(PROPS, &[]));
        let (a, _) = s.cell("A: ");
        s.click(&a, 0, false);
        if esc {
            s.m.test_key(&mut s.g, &mut s.o, winit::keyboard::KeyCode::Escape);
        } else {
            s.click("Back", 0, false);
        }
        assert!(s.m.page() == Page::Video, "esc={esc}");
        assert_eq!(s.applied(), [(edits(&[("A", "false")]), false)], "esc={esc}");
        // 没改动时走了不重编
        s.m.test_click(&mut s.g, &mut s.o, "Open(PackOptions)");
        s.click("Back", 0, false);
        assert!(s.applied().is_empty(), "esc={esc}");
    }
}

// shaderpack-options / 应用、取消、重置 / 取消
#[test]
fn 取消() {
    let mut s = Stage::options(pack_of(PROPS, &[]));
    let (a, _) = s.cell("A: ");
    s.click(&a, 0, false);
    assert_eq!(s.cell("A: ").1, "关");
    s.click("PackCancel", 0, false);
    assert!(s.m.page() == Page::Video);
    assert!(s.applied().is_empty(), "取消不该交出改动");
    s.m.test_click(&mut s.g, &mut s.o, "Open(PackOptions)");
    assert_eq!(s.cell("A: ").1, "开", "再打开是原来的值");
    assert!(!s.detail("PackApply").active);
}

// shaderpack-options / 应用、取消、重置 / 重置
#[test]
fn 重置要按住_shift() {
    let dir = temp("reset");
    let file = dir.0.join("测试.txt");
    std::fs::write(&file, "A=false\nD=4\n").unwrap();
    let pack = pack_of(PROPS, &[("A", "false"), ("D", "4")]);
    // 先开界面（拿到串行的锁），再造 `Loader`：它也要写「正在用的包」
    let mut s = Stage::options(pack.clone());
    let mut l = loader(pack);
    let (b, _) = s.cell("B: ");
    s.click(&b, 0, false);

    s.click("PackReset", 0, false);
    assert!(s.applied().is_empty(), "不按 Shift 点重置没反应");
    assert_eq!(s.cell("B: ").1, "开", "攒着的改动还在");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "A=false\nD=4\n");

    s.click("PackReset", 0, true);
    let sent = s.applied();
    assert_eq!(sent, [(Edits::new(), true)]);
    l.apply_options_in(&dir.0, &sent[0].0, sent[0].1);
    assert!(!file.exists(), "重置以后选项文件删掉");
    assert!(l.busy(), "包用默认值重编");
}

// shaderpack-options / 应用、取消、重置 / 新的值编不过
#[test]
fn 编不过时界面还能打开() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let old = pack_of(PROPS, &[]);
    let mut l = loader(old.clone());
    // 包本身读不进（后台没有给出读好的包）：留着上一份
    l.took(None);
    assert!(current().is_some_and(|p| Arc::ptr_eq(&p, &old)));
    // 读得进、管线建不了：换成新读的这一份，界面上是新的值，能改回去
    let new = pack_of(PROPS, &[("D", "4")]);
    l.took(Some(new.clone()));
    assert!(current().is_some_and(|p| Arc::ptr_eq(&p, &new)));
    assert_eq!(shaderpack::menu::view(&current().unwrap(), Some("SUB"), &Edits::new(), "zh_cn").cells.len(), 1);
    // 换一个包、关掉：不留
    l.choose(Some("别的".into()));
    assert!(current().is_none());
    set_current(None);
}

// shaderpack-options / 选项文件 / 手改的文件（`Loader` 读、写用的是同一个地方）
#[test]
fn 手改的选项文件() {
    let dir = temp("file");
    let shaders = dir.0.join("包/shaders");
    std::fs::create_dir_all(&shaders).unwrap();
    std::fs::write(shaders.join("composite.vsh"), VSH).unwrap();
    std::fs::write(shaders.join("composite.fsh"), FSH).unwrap();
    std::fs::write(dir.0.join("包.txt"), "# 手写的\nD = 4\nA:false\nX=1\n").unwrap();
    let (_, pack) = read(&dir.0, "包", "", true, true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((pack.options.value("D").as_deref(), pack.options.value("A").as_deref()), (Some("4"), Some("false")));
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut l = Loader { chosen: Some("包".into()), ..Loader::default() };
    l.keep(Some(Arc::new(pack)));
    l.apply_options_in(&dir.0, &Edits::new(), false);
    assert_eq!(shaderpack::options::read_config(&dir.0.join("包.txt")).unwrap(), edits(&[("A", "false"), ("D", "4")]));
    set_current(None);
}
