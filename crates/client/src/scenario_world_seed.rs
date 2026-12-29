//! 场景测试：能力 `world-seed` 的「种子从界面到生成器都是 64 位」「老存档的种子」（openspec 变更 vanilla-parity-2，design.md D5、D6）。
//!
//! 约定（照 `scenario_allow_commands.rs`、`scenario_vanilla_features.rs`）：
//! - 界面走真实的 `Menu`：鼠标移到控件中间按下、松开；种子框里的字用 Ctrl+A、Ctrl+C 读，看菜单交给 main 的 `Cmd::Copy`；
//! - 打开、关闭世界走 `session::check_new` → `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 存档都在系统临时目录的 `rmc-test-` 目录里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 菜单要读存档目录的测试在子进程里跑，先用 `paths::set_saves` 换成临时目录，不碰用户的存档；
//! - 要读官方 jar 的测试名字以 `jar_` 开头，找不到 jar 就失败。
//!
//! 「种子框的字怎么变成种子」在 `crates/world/tests/scenario/world_seed.rs`。

use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, NewWorld};
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::in_child;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use winit::keyboard::KeyCode;
use world::{AIR, BlockId};

/// 超出 32 位的种子，`crates/levelgen/tests/data/` 里有它的九个区块。
const SEED: i64 = -4172144997902289642;
/// 世界的目录名。
const WORLD: &str = "rmc-test-world";

// ---------------- 存档的辅助 ----------------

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
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        Self {
            o: None,
            hooks: Arc::new(sim::hooks::build(&[], &sim::hooks::Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        }
    }

    /// 打开目录名是 `dir` 的世界；`new` 是新建。
    fn open(&mut self, dir: &str, new: Option<&NewWorld>) -> &Opened {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, dir).unwrap_or_else(|e| panic!("打不开存档 {dir}：{e}"));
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
        let o = session::open(&cfg, Some(l), new, dir).unwrap_or_else(|e| panic!("世界 {dir} 应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o.insert(o)
    }

    /// 新建一个超平坦世界并打开，目录名和世界名都是 [`WORLD`]。
    fn create_flat(&mut self, seed: i64) -> &Opened {
        self.open(WORLD, Some(&NewWorld { name: WORLD.into(), seed, creative: true, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None }))
    }

    /// 保存并关闭，等写完。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    /// 改关掉的世界的 `world.json`，备份也不留。
    fn edit_json(&self, dir: &str, f: impl FnOnce(&mut Value)) {
        assert!(self.o.is_none(), "世界还开着");
        let file = self.root.join(dir).join("world.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&file).expect("应有 world.json")).expect("world.json 应是 JSON");
        f(&mut v);
        fs::write(&file, v.to_string()).expect("写 world.json");
        let bak = self.root.join(dir).join("world.json.bak");
        if bak.exists() {
            fs::remove_file(&bak).expect("删 world.json.bak");
        }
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

/// 子进程里把菜单用的存档目录换成 `g` 的临时目录。
fn use_saves(g: &Rig) {
    crate::paths::set_saves(g.root.clone());
    assert_eq!(crate::paths::saves(), g.root, "前提：菜单读的是临时存档目录，不是用户的");
}

// ---------------- 界面的辅助 ----------------

/// 标题画面上打开的菜单。
struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
}

impl Ui {
    /// 从标题画面打开 `page` 这一页（`Page::parse` 的名字）。
    fn new(page: &str) -> Self {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        let o = Options::default();
        let mut m = Menu::title(&mut g, &o, false);
        m.test_open(&mut g, &o, page);
        Self { g, o, m }
    }

    /// 鼠标移到控件中间，按下再松开。
    fn click(&mut self, id: &str) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    /// 种子框里的字：点进框里，全选，复制（要先翻到“世界”那一页）。
    fn seed_text(&mut self) -> String {
        self.click("Field(Seed)");
        self.m.cmds.clear();
        for code in [KeyCode::KeyA, KeyCode::KeyC] {
            self.m.key(&mut self.g, &mut self.o, code, None, false, true, false, &mut || None);
        }
        let copied = self.m.cmds.drain(..).find_map(|c| match c {
            Cmd::Copy(s) => Some(s),
            _ => None,
        });
        copied.expect("在种子框里按 Ctrl+C 应交出 Cmd::Copy")
    }

    /// 按“创建新的世界”，返回交给 main 的目录名和新世界。
    fn create(&mut self) -> (String, NewWorld) {
        self.m.cmds.clear();
        self.click("Create");
        let opened = self.m.cmds.drain(..).find_map(|c| match c {
            Cmd::Open { dir, new } => Some((dir, new)),
            _ => None,
        });
        let (dir, new) = opened.expect("按了创建应交出 Cmd::Open");
        (dir, new.expect("应是新建世界"))
    }
}

// ---------------- 原版的对照数据 ----------------

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../levelgen/tests/data/");
const MIN_Y: i32 = -64;
const HEIGHT: usize = 384;

/// 原版的一个区块，方块已经换成引擎的，下标 (z * 16 + x) * 384 + (y + 64)。
struct Expected {
    cx: i32,
    cz: i32,
    blocks: Vec<BlockId>,
}

impl Expected {
    fn at(&self, x: usize, y: i32, z: usize) -> BlockId {
        self.blocks[(z * 16 + x) * HEIGHT + (y - MIN_Y) as usize]
    }

    /// 一列最高的实心方块（水不算）。
    fn top(&self, x: usize, z: usize) -> (i32, BlockId) {
        let mut down = (MIN_Y..MIN_Y + HEIGHT as i32).rev().map(|y| (y, self.at(x, y, z)));
        down.find(|&(_, b)| b != AIR && b != world::terrain_gen::water()).expect("一整列都没有实心方块")
    }
}

/// 种子 [`SEED`] 的九个区块：底层取法、铺完地表的（格式见 `crates/levelgen/tests/data/README.md`）。
/// 引擎的原版地形用的就是底层取法（没有洞穴、含水层、矿脉），深板岩换成石头（规格 vanilla-terrain「方块对照表」）。
fn expected() -> Vec<Expected> {
    let list = fs::read_to_string(format!("{DATA}chunks.txt")).expect("读不了 chunks.txt");
    let mut zip = zip::ZipArchive::new(fs::File::open(format!("{DATA}chunks.zip")).expect("打不开 chunks.zip")).expect("chunks.zip 不是有效的 zip");
    let mut out = Vec::new();
    for line in list.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f[0].parse::<i64>().expect("chunks.txt 的种子") != SEED {
            continue;
        }
        let name = format!("{}/{}_{}/solid_surface.txt", f[0], f[1], f[2]);
        let mut text = String::new();
        zip.by_name(&name).unwrap_or_else(|e| panic!("chunks.zip 里没有 {name}：{e}")).read_to_string(&mut text).expect("读 chunks.zip");
        let mut lines = text.lines();
        let block = |n: &str| {
            let n = if n == "minecraft:deepslate" { "minecraft:stone" } else { n };
            world::id_of(n).unwrap_or_else(|| panic!("引擎里没有方块 {n}"))
        };
        let palette: Vec<BlockId> = lines.next().expect("第一行是调色板").split_whitespace().map(block).collect();
        let mut blocks = Vec::with_capacity(256 * HEIGHT);
        for (i, line) in lines.enumerate() {
            for run in line.split_whitespace() {
                let (id, count) = run.split_once('*').expect("游程写成 下标*格数");
                blocks.extend(std::iter::repeat_n(palette[id.parse::<usize>().expect("下标")], count.parse().expect("格数")));
            }
            assert_eq!(blocks.len(), (i + 1) * HEIGHT, "{name} 第 {i} 列不是 {HEIGHT} 格");
        }
        assert_eq!(blocks.len(), 256 * HEIGHT, "{name} 不是 256 列");
        out.push(Expected { cx: f[1].parse().expect("cx"), cz: f[2].parse().expect("cz"), blocks });
    }
    assert_eq!(out.len(), 9, "前提：对照数据里种子 {SEED} 有九个区块");
    out
}

// ---------------- 种子从界面到生成器都是 64 位 ----------------

/// world-seed / 种子从界面到生成器都是 64 位 / 大种子的地形
///
/// 对照数据没有地物，新世界带原版地物，所以分两步比：
/// - 刚新建的世界用 `Terrain::grounds` 比每一列的地面高度和方块：一格宽时它给的是放地物之前的地面；
/// - 存档以后把生成器设置改成 `"features": false` 再打开，用 `Terrain::column` 逐方块比。
///
/// 在子进程里跑：点“创建”时菜单要到存档目录里找没用过的目录名，要先换成临时目录。
#[test]
fn jar_big_seed_terrain_matches_vanilla() {
    in_child(concat!(module_path!(), "::jar_big_seed_terrain_matches_vanilla"), || {
        assert!(crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
        let want = expected();
        let mut g = Rig::new("seed-terrain");
        use_saves(&g);

        let mut ui = Ui::new("create");
        ui.click("Tab(1)");
        ui.click("MapType");
        ui.click("MapType");
        ui.click("Field(Seed)");
        ui.m.ime(&SEED.to_string());
        let (dir, new) = ui.create();
        assert_eq!(new.preset, "minecraft:normal","前提：按两次地图类型选中 minecraft:normal");
        assert_eq!(new.seed, SEED, "界面交出去的种子");

        let o = g.open(&dir, Some(&new));
        assert_eq!(o.seed, SEED, "打开的世界的种子");
        assert_eq!(o.terrain.preset().as_str(), "minecraft:normal", "前提：打开的是原版世界");
        for c in &want {
            let ground = o.terrain.grounds(c.cx * 16, c.cz * 16, 1, 16).expect("原版地形不用等数据");
            for (i, got) in ground.iter().enumerate() {
                let (x, z) = (i % 16, i / 16);
                let (y, id) = c.top(x, z);
                let names = (world::name_of(id), world::name_of(got.id));
                assert_eq!((got.top, got.id), (y, id), "新世界的区块 ({}, {}) 的列 ({x}, {z}) 的地面（方块：原版 {}，这里 {}）", c.cx, c.cz, names.0, names.1);
            }
        }
        g.close();

        g.edit_json(&dir, |v| {
            let settings = v["generator"]["generator"].as_object_mut().expect("原版世界的存档应有生成器设置");
            settings.insert("features".into(), false.into());
        });
        let o = g.open(&dir, None);
        assert_eq!(o.seed, SEED, "再打开的世界的种子");
        for c in &want {
            let col = o.terrain.column(c.cx, c.cz, 0).expect("原版地形不用等数据");
            assert_eq!((col.height.min_y(), col.height.height()), (MIN_Y, HEIGHT as i32), "列的高度范围");
            let (mut wrong, mut first) = (0, Vec::new());
            for y in col.height.ys() {
                for i in 0..256 {
                    let (x, z) = (i % 16, i / 16);
                    let (got, id) = (col.get(x, y, z), c.at(x, y, z));
                    if got != id {
                        wrong += 1;
                        if first.len() < 5 {
                            first.push(format!("({x}, {y}, {z})：原版 {}，这里 {}", world::name_of(id), world::name_of(got)));
                        }
                    }
                }
            }
            assert!(wrong == 0, "区块 ({}, {}) 有 {wrong} 格和原版不一样，前几处（列内坐标）：\n{}", c.cx, c.cz, first.join("\n"));
        }
    });
}

/// world-seed / 种子从界面到生成器都是 64 位 / 存了再读
#[test]
fn big_seed_survives_reopen() {
    let mut g = Rig::new("seed-reopen");
    assert_eq!(g.create_flat(SEED).seed, SEED, "新建以后的种子");
    g.close();
    assert_eq!(g.open(WORLD, None).seed, SEED, "再打开以后的种子");
}

/// world-seed / 种子从界面到生成器都是 64 位 / 重新创建
///
/// 在子进程里跑：菜单从存档目录读世界列表，要先换成临时目录。
#[test]
fn recreate_fills_big_seed() {
    in_child(concat!(module_path!(), "::recreate_fills_big_seed"), || {
        let mut g = Rig::new("seed-recreate");
        use_saves(&g);
        g.create_flat(SEED);
        g.close();

        let mut ui = Ui::new("worlds");
        ui.click("World(0)");
        ui.click("Recreate");
        ui.click("Tab(1)");
        assert_eq!(ui.seed_text(), "-4172144997902289642", "种子框里的字");
    });
}

// ---------------- 老存档的种子 ----------------

/// world-seed / 老存档的种子 / 读旧的种子
#[test]
fn old_seed_reads_as_same_number() {
    let mut g = Rig::new("seed-old");
    g.create_flat(7);
    g.close();
    g.edit_json(WORLD, |v| {
        assert_eq!(v["seed"], 7, "前提：存档里的种子写成数字");
        v["seed"] = 4294967295u32.into();
    });
    assert_eq!(g.open(WORLD, None).seed, 4294967295, "旧存档的种子应读成同一个数，不变成负数");
}
