//! 场景测试：真实地球模组（openspec 变更 earth-mod，specs/earth-mod/spec.md）。
//!
//! 这里写了「新建世界的选项」的四个场景、「老世界」的两个场景和「底层不依赖真实地球」的「不装也能玩」。
//!
//! 约定：
//! - 界面走真实的 `Menu`：鼠标移到控件中间按下、松开，往输入框里打字，再看它交给 main 的 `Cmd::Open`，不打开世界；
//! - 事件总线只装 `real_earth`（「不装也能玩」什么都不装），只挂在这个 `Gui` 或世界上，不装进全局；
//! - 「老世界」打开、关闭世界走 `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 装没装 `real_earth` 是按线程的：`testkit::real_earth` 只管本线程，地形换成地面 y = 100 的石头平地，不下载数据；
//! - 存档在系统临时目录的 `rmc-test-*` 里，由 [`TempRoot`] 丢掉时（断言失败也算）删掉。

use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, NewWorld};
use crate::inventory::Inventory;
use crate::options::Options;
use crate::save::{self, LevelData, testkit};
use crate::session::{self, Config, Info, Opened};
use glam::IVec3;
use real_earth::stub::Stub;
use serde_json::{Value, json};
use sim::hooks::{Env, build};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;

/// 真实地球的预设。
const EARTH: &str = "real_earth:earth";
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
        crate::testkit::real_earth(Stub::flat(TOP, world::STONE, "Cfb"), None);
        let mods = modlist::selected(Some(&["trees", "real_earth"])).unwrap_or_else(|e| panic!("模组列表里应有 real_earth：{e}"));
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

// ---------------- 老世界 ----------------

/// 老世界的目录名。
const OLD: &str = "rmc-test-old";
/// 代替真实地球的平地最高的实心方块的 y。
const TOP: i32 = 100;
/// 等区块生成的上限。
const LIMIT: Duration = Duration::from_secs(60);

/// 老存档里已经改过的方块：平地上原来都不是它们，分在两个区域文件里。
const EDITED: [(IVec3, &str); 3] = [
    (IVec3::new(5, 0, 9), "minecraft:gold_block"),
    (IVec3::new(-20, 200, 40), "minecraft:emerald_block"),
    (IVec3::new(5, 2047, 9), "minecraft:iron_block"),
];
/// 打开以后再改的。
const PLACED: [(IVec3, &str); 2] = [(IVec3::new(6, TOP, 9), "minecraft:diamond_block"), (IVec3::new(-20, TOP + 1, 41), "minecraft:lapis_block")];

fn block(name: &str) -> world::BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

/// 在 `root` 里写一份搬成模组以前的真实地球存档：`earth-2`，纬度 46.5、经度 8.0、比例尺 5，方块改过 [`EDITED`]。
fn write_old(root: &Path) {
    let mut edits = HashMap::new();
    for (p, name) in EDITED {
        testkit::put(&mut edits, p, block(name));
    }
    testkit::write(root, OLD, &edits, testkit::world(&Inventory::default(), LevelData::default())).expect("写老存档");
    let mut v = world_json(root);
    v["terrain"] = "earth-2".into();
    v["earth"] = json!({ "lat": 46.5, "lon": 8.0, "scale": 5.0 });
    assert!(v.get("generator").is_none(), "前提：老存档里没有 generator");
    fs::write(root.join(OLD).join("world.json"), serde_json::to_vec_pretty(&v).expect("写成 JSON")).expect("写 world.json");
}

fn world_json(root: &Path) -> Value {
    serde_json::from_slice(&fs::read(root.join(OLD).join("world.json")).expect("读 world.json")).expect("解析 world.json")
}

/// 打开着的老世界，本线程要先装上 `real_earth`。丢掉时（断言失败也算）等存档线程写完、释放世界目录的锁，[`TempRoot`] 才删得掉。
struct World<'a> {
    root: &'a Path,
    o: Option<Opened>,
}

impl<'a> World<'a> {
    fn open(root: &'a Path) -> Self {
        let mods = modlist::selected(Some(&["trees", "real_earth"])).unwrap_or_else(|e| panic!("模组列表里应有 real_earth：{e}"));
        let hooks = build(&mods, &Env::default()).unwrap_or_else(|e| panic!("real_earth 应通过启动检查：{e}"));
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        let options = Options::default();
        // 种子、预设和存档里的都不一样：读档时用了它们就能看出来
        let cfg = Config {
            root,
            view: 2,
            lod_levels: 1,
            pools: Arc::new(jobs::build_pools(&topo)),
            options: &options,
            seed: 999,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: Arc::new(hooks),
        };
        let l = save::open(root, OLD).unwrap_or_else(|e| panic!("装着 real_earth，老世界应能打开：{e}"));
        let o = session::open(&cfg, Some(l), None, OLD).unwrap_or_else(|e| panic!("装着 real_earth，老世界应能打开：{e}"));
        Self { root, o: Some(o) }
    }

    /// 等 `list` 里的方块所在的列都生成好。
    fn load(&mut self, list: &[(IVec3, &str)]) {
        let s = &mut self.o.as_mut().expect("世界没打开").streamer;
        let start = Instant::now();
        while let Some((p, _)) = list.iter().find(|(p, _)| s.column(p.x >> 4, p.z >> 4).is_none()) {
            assert!(start.elapsed() < LIMIT, "等了 {LIMIT:?}，{p} 所在的列还没生成好");
            s.update((-1, 1), (0.0, 0.0));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 放上 [`PLACED`]。
    fn place(&mut self) {
        self.load(&PLACED);
        let s = &mut self.o.as_mut().expect("世界没打开").streamer;
        for (p, name) in PLACED {
            assert!(s.set_block(p.x, p.y, p.z, block(name)), "前提：{p} 应能改成 {name}");
        }
    }

    /// 地形是真实地球，设置是存档里那三个数。
    fn assert_earth(&self, when: &str) {
        let t = &self.o.as_ref().expect("世界没打开").terrain;
        assert_eq!(t.preset().as_str(), "real_earth:earth", "{when}：地形的预设");
        let s = &t.stem().settings;
        let got = ["lat", "lon", "scale"].map(|k| s[k].as_f64().unwrap_or_else(|| panic!("{when}：设置里的 {k} 应是数：{s}")));
        assert_eq!(got, [46.5, 8.0, 5.0], "{when}：设置里的纬度、经度、比例尺");
    }

    fn assert_blocks(&mut self, list: &[(IVec3, &str)], when: &str) {
        self.load(list);
        let s = &self.o.as_ref().expect("世界没打开").streamer;
        for &(p, name) in list {
            let id = s.block(p.x, p.y, p.z).unwrap_or_else(|| panic!("{p} 所在的列应已加载"));
            assert_eq!(world::name_of(id), name, "{when}：{p} 的方块");
        }
    }

    /// 保存关闭（等写盘线程写完）。
    fn close(mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        assert!(self.root.join(OLD).join("world.json").is_file(), "前提：保存以后应有 world.json");
        for f in ["level.json", "generated.json", "region/r.0.0.bin", "region/r.-1.0.bin"] {
            assert!(testkit::overworld_dir(self.root, OLD).join(f).is_file(), "前提：保存以后主世界的目录里应有 {f}");
        }
    }
}

impl Drop for World<'_> {
    fn drop(&mut self) {
        if let Some(mut o) = self.o.take()
            && let Some(mut s) = o.save.take()
        {
            s.finish();
        }
    }
}

/// 目录下全部文件的路径和字节。
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for e in fs::read_dir(dir).unwrap_or_else(|e| panic!("读 {}：{e}", dir.display())) {
        let p = e.expect("读目录里的一项").path();
        if p.is_dir() {
            out.extend(files(&p));
        } else {
            let b = fs::read(&p).unwrap_or_else(|e| panic!("读 {}：{e}", p.display()));
            out.insert(p, b);
        }
    }
    out
}

/// 存档目录和 `before` 比，文件一个不多、一个不少，内容一样。
#[track_caller]
fn assert_untouched(dir: &Path, before: &BTreeMap<PathBuf, Vec<u8>>, when: &str) {
    let now = files(dir);
    assert_eq!(now.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>(), "{when}：存档目录里的文件应不变");
    for (p, b) in before {
        assert!(now[p] == *b, "{when}：{} 的内容应不变", p.display());
    }
}

/// 本线程没装 `real_earth`。
fn without_real_earth() {
    world::generator::set_for_thread(None);
    assert!(world::generator::installed().preset("real_earth:earth").is_none(), "前提：没装 real_earth 时没有它的预设");
}

/// earth-mod / 老世界 / 打开再存
#[test]
fn old_world_opens_and_saves_as_before() {
    crate::testkit::real_earth(Stub::flat(TOP, world::STONE, "Cfb"), None);
    let root = TempRoot(testkit::temp_root("earth-old"));
    write_old(&root.0);
    let before = world_json(&root.0);

    let mut w = World::open(&root.0);
    w.assert_earth("打开");
    w.assert_blocks(&EDITED, "打开");
    w.place();
    w.close();

    let v = world_json(&root.0);
    assert_eq!(v["terrain"], "earth-2", "再存以后的地形名");
    assert_eq!(v["earth"], before["earth"], "再存以后的选地");
    assert!(v.get("generator").is_none(), "再存以后不该有 generator：{}", v["generator"]);
    assert_eq!(v["seed"], 7, "再存以后的种子");

    let mut w = World::open(&root.0);
    w.assert_earth("再打开");
    w.assert_blocks(&EDITED, "再打开");
    w.assert_blocks(&PLACED, "再打开");
    // 没改过的地面还是平地的样子
    w.assert_blocks(&[(IVec3::new(1, TOP, 1), "minecraft:stone")], "再打开");
}

/// earth-mod / 老世界 / 没装模组
#[test]
fn old_world_needs_the_mod() {
    let root = TempRoot(testkit::temp_root("earth-gone"));
    // 另开一个线程装着 real_earth 造存档、玩一次：同一个存档装着就打得开，下面打不开只因为没装
    std::thread::scope(|s| {
        let made = s.spawn(|| {
            crate::testkit::real_earth(Stub::flat(TOP, world::STONE, "Cfb"), None);
            write_old(&root.0);
            let mut w = World::open(&root.0);
            w.place();
            w.close();
        });
        made.join().expect("造老存档的线程失败了");
    });
    without_real_earth();
    let dir = root.0.join(OLD);
    let before = files(&dir);

    let e = save::open(&root.0, OLD).err().expect("没装 real_earth，应打不开");
    assert!(e.contains("real_earth"), "报错里没有 real_earth：{e}");
    assert_untouched(&dir, &before, "打不开以后");

    let list = save::list(&root.0);
    assert_eq!(list.iter().map(|i| i.dir.as_str()).collect::<Vec<_>>(), [OLD], "世界列表");
    let why = list[0].broken.as_deref().expect("世界列表里应标成打不开");
    assert!(why.contains("real_earth"), "世界列表的说明里没有 real_earth：{why}");
    assert_untouched(&dir, &before, "列出世界以后");
}

// ---------------- 底层不依赖真实地球 ----------------

/// earth-mod / 底层不依赖真实地球 / 不装也能玩
#[test]
fn playable_without_the_mod() {
    without_real_earth();
    let hooks = build(&[], &Env::default()).unwrap_or_else(|e| panic!("没有模组的事件总线应建得起来：{e}"));
    let mut g = Gui::new(None, None, "zh_cn");
    g.resize(1280, 720);
    g.mod_hooks = Some(Arc::new(hooks));
    let o = Options::default();
    let m = Menu::title(&mut g, &o, false);
    let mut ui = Ui { g, o, m };
    ui.m.test_open(&mut ui.g, &ui.o, "create");

    // 直接创建，不翻到“世界”页
    assert_eq!(ui.create().preset, "minecraft:normal", "直接创建的预设");
    ui.click("Tab(1)");
    for want in ["minecraft:flat", "minecraft:normal", "minecraft:flat", "minecraft:normal"] {
        ui.click("MapType");
        assert_eq!(ui.create().preset, want, "按一次地图类型以后的预设");
    }
}
