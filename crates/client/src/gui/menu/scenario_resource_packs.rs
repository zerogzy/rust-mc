//! 场景测试：资源包选择界面和设置（openspec 变更 texture-packs-out，specs/resource-packs/spec.md）。
//!
//! 包在临时目录里现做；鼠标点的是界面上真的位置，走 `Menu::mouse_down`。

use super::*;
use crate::packswap;
use assets::packs::{VANILLA, discover};
use std::path::PathBuf;

struct Temp(PathBuf);

impl Temp {
    /// 每个包：(文件夹名, `pack.mcmeta`)。
    fn new(test: &str, packs: &[(&str, &str)]) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        for (name, meta) in packs {
            std::fs::create_dir_all(p.join(name)).unwrap();
            std::fs::write(p.join(name).join("pack.mcmeta"), meta).unwrap();
        }
        Self(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const GOOD: &str = r#"{"pack":{"description":"好的","min_format":97,"max_format":97}}"#;
const OLD: &str = r#"{"pack":{"description":"旧的","pack_format":46}}"#;
const A: &str = "file/甲";
const B: &str = "file/乙";

/// 开着资源包页的菜单，包从 `dir` 读。
fn open(dir: &Temp, o: &Options) -> (Gui, Menu) {
    let mut g = Gui::new(None, None, "zh_cn");
    g.resize(1280, 720);
    let mut m = Menu::title(&mut g, o, false);
    m.pages.push((Page::ResourcePacks, 0.0));
    m.choosing = Some(Box::new(packs::Packs::open(dir.0.clone(), packswap::top_first(o))));
    m.layout(&mut g, o);
    (g, m)
}

/// 点一个包图标上的一块。
fn press(g: &mut Gui, o: &mut Options, m: &mut Menu, id: &str, part: &str) {
    m.layout(g, o);
    let (x, y) = m.packs().unwrap().spot(g, id).unwrap_or_else(|| panic!("界面里没有 {id}"));
    let (dx, dy) = match part {
        "选中" | "取消" => (0.0, 0.0),
        "上移" => (16.0, 0.0),
        "下移" => (16.0, 16.0),
        _ => panic!("没有 {part}"),
    };
    g.mouse = (x + dx, y + dy);
    m.mouse_down(g, o, 0, false);
    m.mouse_up();
}

fn click(g: &mut Gui, o: &mut Options, m: &mut Menu, id: Do) {
    m.layout(g, o);
    let r = m.widgets.iter().find(|w| w.id == id).map(|w| m.rect(w)).unwrap_or_else(|| panic!("没有 {id:?}"));
    g.mouse = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    m.mouse_down(g, o, 0, false);
    m.mouse_up();
}

fn selected(m: &mut Menu) -> Vec<String> {
    m.packs().unwrap().choice.selected.clone()
}

/// 点完成，返回菜单交出来的次序。
fn done(g: &mut Gui, o: &mut Options, m: &mut Menu) -> Vec<String> {
    m.cmds.clear();
    click(g, o, m, Do::Back);
    let got = m.cmds.iter().find_map(|c| if let Cmd::ResourcePacks(v) = c { Some(v.clone()) } else { None });
    got.expect("点了完成，菜单没有交出选中的包")
}

// 场景：选中、移动、取消
#[test]
fn select_move_unselect() {
    let dir = Temp::new("packs-select", &[("甲", GOOD), ("乙", GOOD)]);
    let mut o = Options::default();
    let (mut g, mut m) = open(&dir, &o);
    assert_eq!(selected(&mut m), [VANILLA]);
    press(&mut g, &mut o, &mut m, A, "选中");
    assert_eq!(selected(&mut m), [A, VANILLA]);
    press(&mut g, &mut o, &mut m, B, "选中");
    assert_eq!(selected(&mut m), [B, A, VANILLA]);
    press(&mut g, &mut o, &mut m, B, "下移");
    assert_eq!(selected(&mut m), [A, B, VANILLA]);
    press(&mut g, &mut o, &mut m, A, "取消");
    assert_eq!(selected(&mut m), [B, VANILLA]);
    let [left, right] = m.packs().unwrap().test_columns(&g);
    assert_eq!((left, right), (vec![A.to_string()], vec![B.to_string(), VANILLA.to_string()]));
    // "默认"取消不了
    press(&mut g, &mut o, &mut m, VANILLA, "取消");
    assert_eq!(selected(&mut m), [B, VANILLA]);
    assert_eq!(done(&mut g, &mut o, &mut m), [B, VANILLA]);
}

// 场景：选不兼容的包
#[test]
fn incompatible_pack_asks_first() {
    let dir = Temp::new("packs-old", &[("旧", OLD)]);
    let mut o = Options::default();
    let (mut g, mut m) = open(&dir, &o);
    press(&mut g, &mut o, &mut m, "file/旧", "选中");
    assert_eq!(m.page(), Page::Confirm);
    click(&mut g, &mut o, &mut m, Do::Back);
    assert_eq!((m.page(), selected(&mut m)), (Page::ResourcePacks, vec![VANILLA.to_string()]));
    press(&mut g, &mut o, &mut m, "file/旧", "选中");
    assert_eq!(m.page(), Page::Confirm);
    click(&mut g, &mut o, &mut m, Do::Yes);
    assert_eq!((m.page(), selected(&mut m)), (Page::ResourcePacks, vec!["file/旧".to_string(), VANILLA.to_string()]));
    // 点过"是"的下次启动照用
    let chosen = done(&mut g, &mut o, &mut m);
    let found = discover(&dir.0);
    assert!(packswap::store(&mut o, &chosen, &found));
    assert_eq!(o.incompatible_resource_packs, ["file/旧"]);
    assert!(!packswap::check(&mut o, &found), "记着点过「是」的包又被去掉了：{:?}", o.resource_packs);
    // 没记着的去掉
    o.incompatible_resource_packs.clear();
    assert!(packswap::check(&mut o, &found));
    assert!(!o.resource_packs.iter().any(|i| i == "file/旧"));
}

// 场景：什么也没改
#[test]
fn nothing_changed_nothing_reloaded() {
    let dir = Temp::new("packs-same", &[("甲", GOOD)]);
    let mut o = Options::default();
    let (mut g, mut m) = open(&dir, &o);
    press(&mut g, &mut o, &mut m, A, "选中");
    press(&mut g, &mut o, &mut m, A, "取消");
    let chosen = done(&mut g, &mut o, &mut m);
    let found = discover(&dir.0);
    assert!(!packswap::store(&mut o, &chosen, &found), "没变也当成变了");
    assert!(o.resource_packs.is_empty());
    assert!(packswap::store(&mut o, &[A.into(), VANILLA.into()], &found), "真的变了却当成没变");
}

// 场景：重开以后还在
#[test]
fn choice_survives_restart() {
    let dir = Temp::new("packs-restart", &[("甲", GOOD), ("乙", GOOD)]);
    let mut o = Options::default();
    let chosen: Vec<String> = [A, B, VANILLA].map(String::from).into();
    assert!(packswap::store(&mut o, &chosen, &discover(&dir.0)));
    let text = serde_json::to_string(&o).unwrap();
    assert!(text.contains(r#""resourcePacks":["vanilla","file/乙","file/甲"]"#), "和原版 options.txt 的次序不一样：{text}");

    let mut again: Options = serde_json::from_str(&text).unwrap();
    assert!(!packswap::check(&mut again, &discover(&dir.0)));
    assert_eq!(packswap::top_first(&again), chosen);

    std::fs::remove_dir_all(dir.0.join("甲")).unwrap();
    let log = world::log::Capture::start();
    assert!(packswap::check(&mut again, &discover(&dir.0)));
    assert_eq!(packswap::top_first(&again), [B, VANILLA]);
    assert!(log.lines().iter().any(|l| l.contains(A)), "没有写着甲的警告：{:?}", log.lines());

    // 旧设置里没有这一项
    let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
    old.as_object_mut().unwrap().remove("resourcePacks");
    let old: Options = serde_json::from_value(old).unwrap();
    assert_eq!(packswap::top_first(&old), [VANILLA]);
}

// 拖文件进来：问一句，像包的复制进去，不像的说一声（PackSelectionScreen.onFilesDrop）
#[test]
fn dropped_files_are_copied_after_asking() {
    let dir = Temp::new("packs-drop", &[]);
    let from = Temp::new("packs-drop-from", &[("甲", GOOD)]);
    std::fs::write(from.0.join("读我.txt"), "不是包").unwrap();
    let mut o = Options::default();
    let (mut g, mut m) = open(&dir, &o);
    m.drop_file(&g, from.0.join("甲"));
    m.drop_file(&g, from.0.join("读我.txt"));
    assert_eq!(m.page(), Page::Confirm);
    assert!(discover(&dir.0).is_empty(), "还没点「是」就复制了");
    click(&mut g, &mut o, &mut m, Do::Yes);
    assert_eq!(m.page(), Page::Message, "有不像包的，要说一声");
    click(&mut g, &mut o, &mut m, Do::Back);
    let [left, _] = m.packs().unwrap().test_columns(&g);
    assert_eq!(left, [A]);
    assert!(from.0.join("甲/pack.mcmeta").exists(), "原来的文件要留着");
    assert!(!dir.0.join("读我.txt").exists());
}
