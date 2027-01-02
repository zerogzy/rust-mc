//! 场景测试：选预设建世界、存档记生成器、负高度的改动存读（openspec 变更 vanilla-terrain，
//! specs/world-generator/spec.md 的「新建世界时选预设」「存档记生成器」，specs/world-height/spec.md 的「负高度的改动能存能读」）。
//!
//! 约定：
//! - 界面走真实的 `Menu`：鼠标移到控件中间按下、松开，再看它交给 main 的 `Cmd::Open`；
//! - 打开、关闭世界走 `session::check_new` → `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 装着真实地球模组（`testkit::real_earth`，只管本线程），地形换成地面 y = 100 的石头平地，不下载数据；
//! - 存档都在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 用到 `minecraft:normal` 地形的测试要读官方 jar，名字以 `jar_` 开头，找不到 jar 就失败。

use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, NewWorld};
use crate::inventory::Inventory;
use crate::options::Options;
use crate::save::{self, LevelData, testkit};
use crate::session::{self, Config, Info, Opened};
use glam::IVec3;
use real_earth::stub::Stub;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::{BlockId, Column};

type Col = (i32, i32);

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 代替真实地球的平地最高的实心方块的 y。
const EARTH_TOP: i32 = 100;
/// 等区块生成的上限。
const LIMIT: Duration = Duration::from_secs(60);

// ---------------- 辅助 ----------------

fn block(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

/// 要用原版地形的测试先调它：没有官方 jar 就失败，不跳过。
fn need_jar() {
    assert!(crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
}

/// 两列逐格比较，不一样就失败，信息里列出前几格。
fn assert_same(now: &Column, before: &Column, what: &str) {
    assert_eq!(now.height, before.height, "{what} 的高度范围应一样");
    let diff: Vec<String> = before
        .height
        .ys()
        .flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4)))
        .filter(|&(x, y, z)| now.get(x, y, z) != before.get(x, y, z))
        .take(5)
        .map(|(x, y, z)| format!("({x}, {y}, {z}) {} → {}", world::name_of(before.get(x, y, z)), world::name_of(now.get(x, y, z))))
        .collect();
    assert!(diff.is_empty(), "{what} 应逐格一样，前几处不同（列内坐标，之前 → 现在）：{diff:?}");
}

/// 新建世界界面。
struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
}

impl Ui {
    fn new() -> Self {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        let o = Options::default();
        let mut m = Menu::title(&mut g, &o, false);
        m.test_open(&mut g, &o, "create");
        let mut ui = Self { g, o, m };
        // 地图类型、种子在“世界”那一页
        ui.click("Tab(1)");
        ui
    }

    /// 鼠标移到控件中间，按下再松开。
    fn click(&mut self, id: &str) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    /// 按“创建新的世界”，返回交给 main 的新世界。
    fn create(&mut self) -> NewWorld {
        self.m.cmds.clear();
        self.click("Create");
        let opened = self.m.cmds.drain(..).find_map(|c| match c {
            Cmd::Open { new, .. } => Some(new),
            _ => None,
        });
        opened.expect("按了创建应交出 Cmd::Open").expect("应是新建世界")
    }

    /// 现在选中的预设：按创建看交出去的是哪个（界面留在原处，可以接着点）。
    fn chosen(&mut self) -> String {
        self.create().preset
    }
}

/// 一个临时存档根目录和打开着的世界（可能没打开），没有模组。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    hooks: Arc<sim::hooks::Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Self {
        // 本线程之后打开的真实地球都不联网
        crate::testkit::real_earth(Stub::flat(EARTH_TOP, world::STONE, "Cfb"), None);
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        Self {
            o: None,
           
            hooks: Arc::new(sim::hooks::build(&[], &sim::hooks::Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: testkit::temp_root(tag),
        }
    }

    fn open(&mut self, new: Option<&NewWorld>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
        // 这里的种子和测试里的都不一样：读档时用了它就能看出来
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 999,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o = Some(o);
    }

    /// 新建世界并打开。
    fn create(&mut self, new: &NewWorld) {
        self.open(Some(new));
    }

    /// 读档打开。
    fn reopen(&mut self) {
        self.open(None);
    }

    /// 保存关闭（等写盘线程写完）。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    fn opened(&self) -> &Opened {
        self.o.as_ref().expect("世界没打开")
    }

    /// 打开的世界从哪个预设建的。
    fn preset(&self) -> &'static str {
        // 名字都是登记过的，进程里一直在
        self.opened().terrain.preset().as_str()
    }

    /// (最低高度, 总高)，地形和区块流的要一致。
    fn height(&self) -> (i32, i32) {
        let o = self.opened();
        assert_eq!(o.streamer.height(), o.terrain.height(), "区块流和地形的高度应一样");
        (o.terrain.height().min_y(), o.terrain.height().height())
    }

    /// 镜头放在 `center` 这一列，等 `want` 里的列都生成好，按 `want` 的次序返回。
    fn load(&mut self, center: Col, want: &[Col]) -> Vec<Arc<Column>> {
        let s = &mut self.o.as_mut().expect("世界没打开").streamer;
        let start = Instant::now();
        loop {
            s.update(center, (0.0, 0.0));
            if let Some(v) = want.iter().map(|&(x, z)| s.column(x, z)).collect::<Option<Vec<_>>>() {
                return v;
            }
            let missing: Vec<&Col> = want.iter().filter(|c| s.column(c.0, c.1).is_none()).collect();
            assert!(start.elapsed() < LIMIT, "等了 {LIMIT:?}，镜头在 {center:?}，这些列还没生成好：{missing:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 改一格（那一列要先加载好）。
    fn set(&mut self, p: IVec3, id: BlockId) {
        let s = &mut self.o.as_mut().expect("世界没打开").streamer;
        assert!(s.set_block(p.x, p.y, p.z, id), "前提：{p} 应能改成 {}", world::name_of(id));
    }

    /// 已加载的一格叫什么。
    fn name_at(&self, p: IVec3) -> String {
        world::name_of(self.opened().streamer.block(p.x, p.y, p.z).unwrap_or_else(|| panic!("{p} 所在的列还没加载")))
    }

    fn world_json(&self) -> PathBuf {
        self.root.join(WORLD).join("world.json")
    }

    /// 存档里 `world.json` 的内容。
    fn saved(&self) -> Value {
        serde_json::from_slice(&fs::read(self.world_json()).expect("读 world.json")).expect("解析 world.json")
    }

    /// 把 `v` 写成这个世界的 `world.json`，返回写下的字节。
    fn write_json(&self, v: &Value) -> Vec<u8> {
        let b = serde_json::to_vec_pretty(v).expect("写成 JSON");
        fs::create_dir_all(self.root.join(WORLD)).expect("建世界目录");
        fs::write(self.world_json(), &b).expect("写 world.json");
        b
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(mut o) = self.o.take()
            && let Some(mut s) = o.save.take()
        {
            s.finish();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 用预设 `preset` 的新世界，种子 12345。
fn new_world(preset: &str, settings: Option<Value>) -> NewWorld {
    NewWorld { name: WORLD.into(), seed: 12345, creative: true, allow_commands: true, difficulty: Default::default(), preset: preset.into(), settings }
}

/// 真实地球的设置。
fn place() -> Value {
    json!({ "lat": 46.5, "lon": 8.0, "scale": 5.0 })
}

/// 写下一个超平坦、种子 7、改过 `edits` 的世界，返回它的 `world.json`。先确认里面没有记生成器的字段、地形名是以前的写法。
fn old_json(g: &Rig, edits: &HashMap<Col, Arc<world::stream::ColumnEdits>>) -> Value {
    testkit::write(&g.root, WORLD, edits, testkit::world(&Inventory::default(), LevelData::default())).expect("写存档");
    let v = g.saved();
    assert!(v.get("generator").is_none(), "前提：旧存档里没有 generator");
    assert!(v.get("earth").is_none(), "前提：超平坦的旧存档没有选地数据");
    assert_eq!(v["terrain"], "flat-1", "前提：超平坦的旧存档的地形名");
    v
}

// ---------------- 新建世界时选预设 ----------------

/// world-generator / 新建世界时选预设 / 轮换
#[test]
fn map_type_cycles_presets() {
    crate::testkit::real_earth(Stub::flat(EARTH_TOP, world::STONE, "Cfb"), None);
    let mut ui = Ui::new();
    assert_eq!(ui.chosen(), "minecraft:normal", "默认的预设");
    for want in ["minecraft:flat", "real_earth:earth", "minecraft:normal"] {
        ui.click("MapType");
        assert_eq!(ui.chosen(), want, "按一次地图类型以后选中的预设");
    }
}

/// world-generator / 新建世界时选预设 / 按选的预设建
#[test]
fn jar_create_with_chosen_preset() {
    need_jar();
    crate::testkit::real_earth(Stub::flat(EARTH_TOP, world::STONE, "Cfb"), None);
    let mut ui = Ui::new();
    // 转一圈回到 minecraft:normal
    for _ in 0..3 {
        ui.click("MapType");
    }
    ui.click("Field(Seed)");
    ui.m.ime("12345");
    let new = ui.create();
    assert_eq!(new.preset, "minecraft:normal", "前提：选中的是 minecraft:normal");
    assert_eq!(new.seed, 12345, "种子应是填的那个");

    let mut g = Rig::new("generator-chosen");
    g.create(&new);
    assert_eq!(g.height().0, -64, "打开的世界的最低高度");
    assert_eq!(g.preset(), "minecraft:normal", "打开的世界的预设");
    assert_eq!(g.opened().seed, 12345, "打开的世界的种子");
    g.close();
    assert_eq!(g.saved()["generator"]["preset"], "minecraft:normal", "存档里的预设");
}

// ---------------- 存档记生成器 ----------------

/// world-generator / 存档记生成器 / 存了再开
#[test]
fn jar_normal_world_survives_reopen() {
    need_jar();
    let mut g = Rig::new("generator-reopen");
    g.create(&new_world("minecraft:normal", None));
    let before = g.load((0, 0), &[(0, 0)]).remove(0);
    g.close();

    // 需求正文：记预设 id、维度类型的 id 和高度、生成器类型和它的设置；写法照 design.md D10
    let v = g.saved();
    assert_eq!(v["seed"], 12345, "存档里的种子");
    assert_eq!(v["terrain"], "noise-1", "旧版游戏靠这个名字认出自己打不开");
    assert_eq!(
        v["generator"],
        json!({
            "preset": "minecraft:normal",
            "type": "minecraft:overworld", "min_y": -64, "height": 384,
            "generator": { "type": "minecraft:noise", "settings": "minecraft:overworld", "biome_source": { "type": "minecraft:multi_noise", "preset": "minecraft:overworld" } }
        }),
        "存档里的生成器"
    );

    g.reopen();
    assert_eq!(g.preset(), "minecraft:normal", "再打开的预设");
    assert_eq!(g.height(), (-64, 384), "再打开的最低高度和总高");
    assert_eq!(g.opened().seed, 12345, "再打开的种子");
    let after = g.load((0, 0), &[(0, 0)]).remove(0);
    assert_same(&after, &before, "区块 (0, 0)");
}

/// world-generator / 存档记生成器 / 旧存档
#[test]
fn old_saves_open_as_before() {
    // 选地数据（没有是超平坦）、改动前的地形名、应当是哪个预设、没改过的一格地面
    let worlds = [
        (Some(place()), "earth-2", "real_earth:earth",(EARTH_TOP, "minecraft:stone")),
        (None, "flat-1", "minecraft:flat", (63, "minecraft:grass_block")),
    ];
    // 改过的方块：两种地形上原来都不是它们
    let edited = [
        (IVec3::new(5, 0, 9), "minecraft:gold_block"),
        (IVec3::new(5, 64, 9), "minecraft:diamond_block"),
        (IVec3::new(-20, 200, 40), "minecraft:emerald_block"),
        (IVec3::new(5, 2047, 9), "minecraft:iron_block"),
    ];
    for (earth, terrain, preset, (top, ground)) in worlds {
        let mut g = Rig::new("generator-old");
        let mut edits = HashMap::new();
        for (p, name) in edited {
            testkit::put(&mut edits, p, block(name));
        }
        let mut v = old_json(&g, &edits);
        v["terrain"] = terrain.into();
        if let Some(e) = &earth {
            v["earth"] = e.clone();
        }
        g.write_json(&v);

        g.reopen();
        assert_eq!(g.preset(), preset, "{terrain}：应当作这种世界打开");
        assert_eq!(g.opened().terrain.stem().generator.as_str(), preset, "{terrain}：生成器和预设同名");
        assert_eq!(g.opened().terrain.stem().settings, earth.clone().unwrap_or(json!({})), "{terrain}：选地");
        assert_eq!(g.opened().seed, 7, "{terrain}：种子");
        assert_eq!(g.height(), (0, 2048), "{terrain}：最低高度和总高");
        g.load((-1, 1), &[(0, 0), (-2, 2)]);
        for (p, name) in edited {
            assert_eq!(g.name_at(p), name, "{terrain}：改过的 {p} 应还在");
        }
        assert_eq!(g.name_at(IVec3::new(1, top, 1)), ground, "{terrain}：没改过的地面");

        // design.md D10：再存一次也不写新字段
        g.close();
        let v = g.saved();
        assert!(v.get("generator").is_none(), "{terrain}：再存以后不该有 generator：{}", v["generator"]);
        assert_eq!(v["terrain"], terrain, "{terrain}：再存以后的地形名");
    }
}

/// world-generator / 存档记生成器（vanilla-terrain design.md D10：真实地球的存档不写 `generator`，和改动前一样）
#[test]
fn earth_saves_have_no_generator() {
    let (preset, earth) = ("real_earth:earth", Some(place()));
    let mut g = Rig::new("generator-none");
    g.create(&new_world(preset, earth.clone()));
    assert_eq!(g.preset(), preset, "前提：打开的是选的预设");
    assert!(!g.opened().camera.game.lv.flat, "不是超平坦，天空和雾照普通世界的地平线算");
    g.close();
    let v = g.saved();
    assert!(v.get("generator").is_none(), "{preset} 的存档里不该有 generator：{}", v["generator"]);
    assert_eq!(v["terrain"], "earth-2", "{preset} 的存档的地形名应和改动前一样");
    assert_eq!(v.get("earth"), earth.as_ref(), "{preset} 的存档的选地数据");
}

/// world-generator / 存档记生成器 / 新的超平坦
#[test]
fn flat_saves_keep_their_layers() {
    let mut g = Rig::new("generator-flat");
    g.create(&new_world("minecraft:flat", None));
    g.close();
    let v = g.saved();
    assert_eq!(v["generator"]["preset"], "minecraft:flat", "存档里的预设");
    let layers = json!([{ "block": "minecraft:bedrock", "height": 1 }, { "block": "minecraft:dirt", "height": 2 }, { "block": "minecraft:grass_block", "height": 1 }]);
    assert_eq!(v["generator"]["generator"]["settings"]["layers"], layers, "存档里的层");

    g.reopen();
    assert_eq!(g.preset(), "minecraft:flat", "再打开的预设");
    assert!(g.opened().camera.game.lv.flat, "是超平坦，天空和雾照世界最低处算");
    assert_eq!(g.height(), (-64, 384), "再打开的最低高度和总高");
    g.load((0, 0), &[(0, 0)]);
    for (y, name) in [(-64, "minecraft:bedrock"), (-61, "minecraft:grass_block"), (-60, "minecraft:air")] {
        assert_eq!(g.name_at(IVec3::new(1, y, 1)), name, "再打开以后的 y = {y}");
    }
}

/// world-generator / 存档记生成器 / 缺生成器
#[test]
fn missing_generator_refuses_to_open() {
    let g = Rig::new("generator-gone");
    let old = old_json(&g, &HashMap::new());
    let with = |generator: &str| {
        let mut v = old.clone();
        v["terrain"] = "noise-1".into();
        v["generator"] = json!({ "preset": "gone_mod:world", "type": "gone_mod:low", "min_y": -16, "height": 64, "generator": { "type": generator } });
        v
    };
    // 对照：只把生成器换成登记过的就读得进来，下面打不开不是因为别的地方写错了
    g.write_json(&with("minecraft:noise"));
    drop(save::open(&g.root, WORLD).unwrap_or_else(|e| panic!("前提：生成器登记过的存档应读得进来：{e}")));

    let before = g.write_json(&with("gone_mod:gen"));
    let e = save::open(&g.root, WORLD).err().expect("生成器没有登记，应打不开");
    assert!(e.contains("gone_mod:gen"), "报错里没有 gone_mod:gen：{e}");
    assert_eq!(fs::read(g.world_json()).expect("world.json 应还在"), before, "world.json 的内容应不变");
    for ext in ["bak", "damaged", "tmp"] {
        let p = g.root.join(WORLD).join(format!("world.json.{ext}"));
        assert!(!p.exists(), "不该多出 {}", p.display());
    }
}

// ---------------- 世界知道自己的维度（openspec 变更 level-identity，specs/levels/spec.md） ----------------

/// levels / 世界知道自己的维度 / 新建的世界
#[test]
fn jar_new_world_knows_its_dimension() {
    need_jar();
    let mut g = Rig::new("levels-new");
    g.create(&new_world("minecraft:normal", None));
    assert_eq!(g.preset(), "minecraft:normal", "前提：打开的是选的预设");
    let lv = &g.opened().camera.game.lv;
    assert_eq!(lv.dimension.as_str(), "minecraft:overworld", "维度");
    assert_eq!(lv.kind.id.as_str(), "minecraft:overworld", "维度类型的 id");
    assert_eq!((lv.kind.height.min_y(), lv.kind.height.height()), (-64, 384), "维度类型的最低高度和总高");
    assert!(lv.kind.has_skylight, "有天空光");
}

/// levels / 世界知道自己的维度 / 厚平地
#[test]
fn thick_flat_knows_its_dimension_after_reopen() {
    let mut g = Rig::new("levels-thick");
    g.create(&new_world("rmc:thick_flat", None));
    for when in ["新建的", "重新打开的"] {
        if when == "重新打开的" {
            g.close();
            g.reopen();
        }
        assert_eq!(g.preset(), "rmc:thick_flat", "前提：{when}是厚平地");
        let lv = &g.opened().camera.game.lv;
        assert_eq!(lv.dimension.as_str(), "minecraft:overworld", "{when}：维度");
        assert_eq!(lv.kind.id.as_str(), "rmc:tall", "{when}：维度类型的 id");
        assert_eq!((lv.kind.height.min_y(), lv.kind.height.height()), (0, 2048), "{when}：维度类型的最低高度和总高");
    }
}

// ---------------- 负高度的改动能存能读 ----------------

/// world-height / 负高度的改动能存能读 / 存了再读
#[test]
fn jar_negative_edits_survive_reopen() {
    need_jar();
    let placed = [
        (-64, "minecraft:gold_block"),
        (-33, "minecraft:diamond_block"),
        (-1, "minecraft:emerald_block"),
        (0, "minecraft:lapis_block"),
        (319, "minecraft:iron_block"),
    ]
    .map(|(y, name)| (IVec3::new(5, y, 9), name));

    let mut g = Rig::new("height-reopen");
    g.create(&new_world("minecraft:normal", None));
    g.load((0, 0), &[(0, 0)]);
    for (p, name) in placed {
        g.set(p, block(name));
    }
    let before = g.load((0, 0), &[(0, 0)]).remove(0);
    g.close();

    g.reopen();
    let after = g.load((0, 0), &[(0, 0)]).remove(0);
    for (p, name) in placed {
        assert_eq!(g.name_at(p), name, "再打开以后的 {p}");
    }
    assert_same(&after, &before, "改过的区块 (0, 0)");
}

/// 按 save.rs 开头写的格式读一个区域文件：每列的坐标和里面的 (下标, 方块名)。不用 save.rs 的解码，单独核对写出来的字节。
fn region_cells(b: &[u8]) -> Vec<(Col, Vec<(u32, String)>)> {
    let mut at = 0;
    let mut take = |n: usize| {
        at += n;
        &b[at - n..at]
    };
    let int = |s: &[u8]| u32::from_le_bytes(s.try_into().expect("4 个字节"));
    let short = |s: &[u8]| u16::from_le_bytes(s.try_into().expect("2 个字节")) as usize;
    assert_eq!(take(4), b"MCSV", "文件头");
    assert_eq!(int(take(4)), 4, "存档版本");
    let names: Vec<String> = (0..int(take(4)))
        .map(|_| {
            let n = short(take(2));
            String::from_utf8(take(n).to_vec()).expect("方块名是 UTF-8")
        })
        .collect();
    let cols = (0..int(take(4)))
        .map(|_| {
            let c = (int(take(4)) as i32, int(take(4)) as i32);
            let cells = (0..int(take(4))).map(|_| (int(take(4)), names[short(take(2))].clone())).collect();
            (c, cells)
        })
        .collect();
    take(4); // CRC32
    assert_eq!(at, b.len(), "读完应正好到文件末尾");
    cols
}

/// world-height / 负高度的改动能存能读 / 现有世界的存档格式
#[test]
fn flat_save_format_unchanged() {
    // 列 (−1, 1) 里的 x = 13、z = 5
    let (x, z) = (-3, 21);
    let placed = [(0, "minecraft:gold_block"), (64, "minecraft:diamond_block"), (2047, "minecraft:iron_block")];
    let mut g = Rig::new("height-format");
    g.create(&new_world("rmc:thick_flat", None));
    g.load((-1, 1), &[(-1, 1)]);
    for (y, name) in placed {
        g.set(IVec3::new(x, y, z), block(name));
    }
    g.close();

    let file = testkit::overworld_dir(&g.root, WORLD).join("region").join("r.-1.0.bin");
    let mut cols = region_cells(&fs::read(&file).expect("应写出区域文件 r.-1.0.bin"));
    assert_eq!(cols.len(), 1, "只改了一列");
    let (c, mut cells) = cols.remove(0);
    cells.sort();
    assert_eq!(c, (-1, 1), "改的是哪一列");
    // 改动前的编码 x | z<<4 | y<<8
    let want = placed.map(|(y, name)| (13u32 | 5 << 4 | (y as u32) << 8, name.to_string()));
    assert_eq!(cells, want, "三处的下标和方块名");
}
