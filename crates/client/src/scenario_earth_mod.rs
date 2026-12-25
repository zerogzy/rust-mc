//! 场景测试：真实地球模组（openspec 变更 earth-mod，specs/earth-mod/spec.md）。
//!
//! 这里写了「新建世界的选项」的四个场景。
//!
//! 约定：
//! - 界面走真实的 `Menu`：鼠标移到控件中间按下、松开，往输入框里打字，再看它交给 main 的 `Cmd::Open`；
//! - 事件总线只装 `real_earth`，只挂在这个 `Gui` 上，不装进全局；
//! - 只到交出 `Cmd::Open` 为止，不打开世界，所以不下载数据；
//! - 存档在系统临时目录的 `rmc-test-*` 里，由 [`TempRoot`] 丢掉时（断言失败也算）删掉。

use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, NewWorld};
use crate::inventory::Inventory;
use crate::options::Options;
use crate::save::{LevelData, testkit};
use serde_json::{Value, json};
use sim::hooks::{Env, build};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use winit::keyboard::KeyCode;

/// 真实地球的预设。搬成模组以后换成 `real_earth:earth`。
const EARTH: &str = "rmc:earth";
const NORMAL: &str = "minecraft:normal";
/// 装了 `real_earth` 时的预设个数：普通、超平坦、真实地球。
const PRESETS: usize = 3;

const LAT: &str = "Field(Preset(0))";
const LON: &str = "Field(Preset(1))";
const SEED: &str = "Field(Seed)";
/// 经纬度填错时页面上的字。
const RANGE: &str = "纬度填 -80 到 80，经度填 -180 到 180。";

// ---------------- 辅助 ----------------

/// 临时的存档根目录。
struct TempRoot(PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
}

impl Ui {
    /// 标题界面，装了 `real_earth`。
    fn title() -> Self {
        let mods = modlist::selected(Some(&["real_earth"])).unwrap_or_else(|e| panic!("模组列表里应有 real_earth：{e}"));
        let hooks = build(&mods, &Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        g.mod_hooks = Some(Arc::new(hooks));
        let o = Options::default();
        let m = Menu::title(&mut g, &o, false);
        Self { g, o, m }
    }

    /// 新建世界界面的“世界”页。
    fn create_page() -> Self {
        let mut ui = Self::title();
        ui.m.test_open(&mut ui.g, &ui.o, "create");
        ui.click("Tab(1)");
        ui
    }

    /// 鼠标移到控件中间，按下再松开。
    fn click(&mut self, id: &str) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    /// 按“创建新的世界”，返回交给 main 的新世界；没有创建时是 None。
    fn try_create(&mut self) -> Option<NewWorld> {
        self.m.cmds.clear();
        self.click("Create");
        self.m.cmds.drain(..).find_map(|c| match c {
            Cmd::Open { new, .. } => Some(new.expect("应是新建世界")),
            _ => None,
        })
    }

    fn create(&mut self) -> NewWorld {
        self.try_create().expect("按了创建应交出 Cmd::Open")
    }

    /// 点“地图类型”，直到交出来的预设是 `want`；预设的先后不管。
    fn choose(&mut self, want: &str) {
        let mut seen = vec![self.create().preset];
        while seen.last().is_some_and(|p| p != want) {
            assert!(seen.len() <= PRESETS, "点了 {PRESETS} 次地图类型也没有选中 {want}，依次是 {seen:?}");
            self.click("MapType");
            seen.push(self.create().preset);
        }
    }

    /// 这一页有没有这个控件。
    fn has(&mut self, id: &str) -> bool {
        self.m.test_widgets(&mut self.g, &self.o).iter().any(|w| w.0 == id)
    }

    /// 输入框里现在的字。
    fn field(&mut self, id: &str) -> String {
        assert!(self.has(id), "页面上应有输入框 {id}"); // 顺便排好版
        self.m.test_field(id)
    }

    /// 点输入框，删光原来的字，打上 `text`。
    fn fill(&mut self, id: &str, text: &str) {
        self.click(id);
        self.m.test_key(&mut self.g, &mut self.o, KeyCode::End);
        for _ in 0..64 {
            if self.field(id).is_empty() {
                break;
            }
            self.m.test_key(&mut self.g, &mut self.o, KeyCode::Backspace);
        }
        assert_eq!(self.field(id), "", "前提：{id} 应删得光");
        self.m.ime(text);
        assert_eq!(self.field(id), text, "前提：{id} 应打得进字");
    }

    /// 页面上所有的字。
    fn texts(&mut self) -> Vec<String> {
        self.m.test_widgets(&mut self.g, &self.o).into_iter().map(|w| w.2).collect()
    }

    /// “自定义”按钮能不能按。
    fn customize_active(&mut self) -> bool {
        let label = self.g.tr("selectWorld.customizeType");
        let all = self.m.test_active(&mut self.g, &self.o);
        all.iter().find(|w| w.2 == label).unwrap_or_else(|| panic!("页面上应有“{label}”按钮：{all:?}")).1
    }
}

/// 新世界的设置应是这个纬度、经度、比例尺。
#[track_caller]
fn assert_place(new: &NewWorld, lat: f64, lon: f64, scale: f64) {
    assert_eq!(new.preset, EARTH, "新世界的预设");
    let s = new.settings.as_ref().expect("真实地球的新世界应带着设置");
    // 按数比：5 和 5.0 算一样
    let got = ["lat", "lon", "scale"].map(|k| s[k].as_f64().unwrap_or_else(|| panic!("设置里的 {k} 应是数：{s}")));
    assert_eq!(got, [lat, lon, scale], "设置里的纬度、经度、比例尺");
}

// ---------------- 新建世界的选项 ----------------

/// earth-mod / 新建世界的选项 / 选地点
#[test]
fn pick_a_place() {
    let mut ui = Ui::create_page();
    ui.choose(EARTH);
    ui.click("Preset(0)");
    assert_place(&ui.create(), 27.96, 86.83, 5.0);
}

/// earth-mod / 新建世界的选项 / 填错
#[test]
fn out_of_range_refuses_to_create() {
    let mut ui = Ui::create_page();
    ui.choose(EARTH);
    // 需求正文：经度超出范围也一样
    for (id, bad, good) in [(LAT, "95", "46.5"), (LON, "181", "8")] {
        ui.fill(id, bad);
        assert!(ui.try_create().is_none(), "{id} 填 {bad} 不应创建");
        assert!(ui.has("MapType"), "{id} 填 {bad}：应停在“世界”页");
        let texts = ui.texts();
        assert!(texts.iter().any(|t| t == RANGE), "{id} 填 {bad}：页面上应有“{RANGE}”，实际：{texts:?}");
        ui.fill(id, good);
    }
    // 对照：改成范围里的数就能创建，上面不创建是因为填错了
    assert_place(&ui.create(), 46.5, 8.0, 5.0);
}

/// earth-mod / 新建世界的选项 / 没有选项的预设
#[test]
fn preset_without_editor() {
    let mut ui = Ui::create_page();
    ui.choose(NORMAL);
    assert!(!ui.customize_active(), "{NORMAL} 的“自定义”按钮应是灰的");
    assert!(ui.has(SEED), "{NORMAL} 应有填种子的框");
    // 对照（design.md D4）：有编辑器的预设不显示种子框，显示自己的选项
    assert!(!ui.has(LAT), "{NORMAL} 不应有纬度框");
    ui.choose(EARTH);
    assert!(!ui.has(SEED), "真实地球不显示种子框");
    assert!(ui.has(LAT) && ui.has(LON), "真实地球应有纬度框和经度框");
}

/// earth-mod / 新建世界的选项 / 重新创建
#[test]
fn recreate_keeps_the_place() {
    const WORLD: &str = "rmc-test-world";
    let root = TempRoot(testkit::temp_root("earth-recreate"));
    testkit::write(&root.0, WORLD, &HashMap::new(), testkit::world(&Inventory::default(), LevelData::default())).expect("写存档");
    // 改成真实地球的老存档
    let file = root.0.join(WORLD).join("world.json");
    let mut v: Value = serde_json::from_slice(&fs::read(&file).expect("读 world.json")).expect("解析 world.json");
    v["terrain"] = "earth-2".into();
    v["earth"] = json!({ "lat": 46.5, "lon": 8.0, "scale": 5.0 });
    fs::write(&file, serde_json::to_vec_pretty(&v).expect("写成 JSON")).expect("写 world.json");

    let mut ui = Ui::title();
    ui.m.test_worlds(&root.0, WORLD);
    ui.click("Recreate");
    ui.click("Tab(1)");
    assert_eq!(ui.field(LAT), "46.5", "纬度框");
    assert_eq!(ui.field(LON), "8", "经度框");
    assert_place(&ui.create(), 46.5, 8.0, 5.0);
}
