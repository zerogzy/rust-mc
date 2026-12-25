//! 场景测试：`mod-worldgen`「已生成的区块不动」（openspec 变更 mod-worldgen）。
//!
//! 约定（照 `scenario_mod_payloads.rs`）：
//! - 打开、关闭世界走 `save::open` → `session::open` / `session::close`，和游戏里进世界、回到标题画面同一条路；
//! - 世界是真实地球，用 `save::stub_for_test` 换成地面 y = 100 的石头平地，不下载数据；"没装模组"是地物表给 None，
//!   "装上 `marker`"是给测试 jar 建出来的地物表；
//! - 区块由 `Streamer::update` 在后台生成，[`Rig::load`] 循环等到要的列都有了，超过 [`LIMIT`] 就失败；
//! - `marker` 有两层：地面上方几格（区段本来就露着，加载完就看得到）和 y = 50 上下（共用的石头区段，挖到附近才放出来）；
//! - 注册表一个进程只能装一次，每个测试都放在子进程里，最先装测试模组；
//! - 存档都在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, EarthData, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::in_child;
use modtest::{RulesDir, testgen};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::terrain_gen::Stub;
use world::worldgen::Table;
use world::{BlockId, Column, WORLD_HEIGHT};

type Col = (i32, i32);

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 平地最高的实心方块的 y。
const TOP: i32 = 100;
/// 等区块生成的上限。
const LIMIT: Duration = Duration::from_secs(60);
/// 埋着的 `marker` 所在的大致高度。
const DEEP: i32 = 50;
/// 旧存档里玩家改过的那一格，在区块 (3, 3) 里。
const EDITED: [i32; 3] = [3 * 16 + 4, TOP, 3 * 16 + 9];

// ---------------- 辅助 ----------------

fn block(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

/// 每个区块 5 个、水平随机、原版高度在 `lo` 到 `hi` 之间的修饰器。
fn placement(lo: i32, hi: i32) -> serde_json::Value {
    json!([
        { "type": "minecraft:count", "count": 5 },
        { "type": "minecraft:in_square" },
        { "type": "minecraft:height_range", "height": { "type": "minecraft:uniform", "min_inclusive": { "absolute": lo }, "max_inclusive": { "absolute": hi } } }
    ])
}

/// 装上 `rmc_test_g:marker` 时的地物表：每个区块都有。
///
/// 高度换算（design.md D3）：原版 65～70 是地面上方 2～7 格；原版 −5～5 在地面 y = 100 时是 y 46～55。
fn marker_table() -> Arc<Table> {
    let marker = json!({ "type": "rmc_test_g:marker" });
    let pack = testgen::Pack::new()
        .placed("marker_high", marker.clone(), placement(65, 70))
        .placed("marker_deep", marker, placement(-5, 5))
        .add_features("add_high", "#minecraft:is_overworld", "rmc_test_g:marker_high", "underground_ores")
        .add_features("add_deep", "#minecraft:is_overworld", "rmc_test_g:marker_deep", "underground_ores");
    pack.build().worldgen.expect("前提：测试 jar 应建出地物表")
}

/// 一列里 `marker` 的个数。
fn markers(c: &Column) -> usize {
    let id = block("rmc_test_g:marker");
    (0..WORLD_HEIGHT).flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).filter(|&(x, y, z)| c.get(x, y, z) == id).count()
}

/// 两列逐格比较，不一样就失败，信息里列出前几格。
fn assert_same(now: &Column, before: &Column, what: &str) {
    let diff: Vec<String> = (0..WORLD_HEIGHT)
        .flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4)))
        .filter(|&(x, y, z)| now.get(x, y, z) != before.get(x, y, z))
        .take(5)
        .map(|(x, y, z)| format!("({x}, {y}, {z}) {} → {}", world::name_of(before.get(x, y, z)), world::name_of(now.get(x, y, z))))
        .collect();
    assert!(diff.is_empty(), "{what} 应逐格一样，前几处不同（列内坐标，之前 → 现在）：{diff:?}");
}

/// `c` 和周围 8 列。
fn around(c: Col) -> Vec<Col> {
    (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (c.0 + dx, c.1 + dz))).collect()
}

/// 一个临时存档根目录和打开着的世界（可能没打开）。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    ents: crate::entities::World,
    hooks: Arc<sim::hooks::Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
    _rules: RulesDir,
}

impl Rig {
    fn new(tag: &str) -> Self {
        let rules = RulesDir::new();
        let hooks = Arc::new(sim::hooks::build(&[], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        let pools = Arc::new(jobs::build_pools(&topo));
        Self { o: None, ents: crate::entities::World::new(), hooks, pools, options: Options::default(), root: temp_root(tag), _rules: rules }
    }

    /// 打开世界，地物表是 `table`（None = 没装带地物的模组）。`fresh`：这是新建的世界。
    fn open(&mut self, fresh: bool, table: Option<Arc<Table>>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        save::stub_for_test(Stub::flat(TOP, world::STONE, "Cfb"), table);
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert_eq!(l.world.is_none(), fresh, "前提：只有新世界还没有 world.json");
        let new = fresh.then(|| NewWorld { name: WORLD.into(), seed: 7, creative: true, earth: Some(EarthData::new(46.5, 8.0)), preset: None });
        self.ents = crate::entities::World::new();
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 7,
            earth: None,
            preset: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new.as_ref(), WORLD, &mut self.ents).expect("打开世界");
        assert!(o.earth.is_some(), "前提：打开的应是真实地球世界");
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o = Some(o);
    }

    /// 保存关闭（`session::close`：等写盘线程写完）。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, &self.ents, Info { name: &o.name, seed: o.seed, earth: o.earth, time: o.time, bare: &o.bare });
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

    fn set(&mut self, [x, y, z]: [i32; 3], id: BlockId) {
        let s = &mut self.o.as_mut().expect("世界没打开").streamer;
        assert!(s.set_block(x, y, z, id), "前提：({x}, {y}, {z}) 应能改成 {}", world::name_of(id));
    }

    /// 在（已加载的）列 `c` 正中的地底挖掉一格，返回挖开以后的这一列。
    fn dig(&mut self, c: Col) -> Arc<Column> {
        self.set([c.0 * 16 + 8, DEEP, c.1 * 16 + 8], world::AIR);
        self.o.as_ref().unwrap().streamer.column(c.0, c.1).expect("挖的这一列应已加载")
    }

    /// `generated.json` 和它的备份。
    fn records(&self) -> [PathBuf; 2] {
        ["generated.json", "generated.json.bak"].map(|n| self.root.join(WORLD).join(n))
    }

    /// 没有地物时新建世界，加载 (0, 0) 和周围 8 列，保存关闭。返回这 9 列（次序同 [`around`]）。
    fn first_visit(&mut self) -> Vec<Arc<Column>> {
        self.open(true, None);
        let cols = self.load((0, 0), &around((0, 0)));
        for (c, col) in around((0, 0)).iter().zip(&cols) {
            assert_eq!(markers(col), 0, "前提：没装地物时区块 {c:?} 里没有 marker");
            assert_eq!(col.get(0, TOP, 0), world::STONE, "前提：区块 {c:?} 的地面是测试用的平地");
        }
        self.close();
        assert!(self.records()[0].is_file(), "保存后应有 generated.json，记下生成过的区块");
        cols
    }

    /// 没有地物时新建世界，加载 (3, 3) 周围（含 (5, 5)），把 [`EDITED`] 改成金块，保存关闭。返回改过以后的区块 (3, 3)。
    fn edited_world(&mut self) -> Arc<Column> {
        self.open(true, None);
        for col in self.load((3, 3), &[(3, 3), (5, 5)]) {
            assert_eq!(markers(&col), 0, "前提：没装地物时没有 marker");
        }
        self.set(EDITED, block("minecraft:gold_block"));
        let col = self.load((3, 3), &[(3, 3)]).remove(0);
        self.close();
        col
    }

    /// 装上 `marker` 打开没有可用记录的世界：改过的 (3, 3) 不动，没改过的 (5, 5) 里有 `marker`。
    fn check_legacy(&mut self, edited: &Column) {
        let cols = self.load((3, 3), &[(3, 3), (5, 5)]);
        let [x, y, z] = EDITED;
        assert_eq!(cols[0].get((x & 15) as usize, y, (z & 15) as usize), block("minecraft:gold_block"), "玩家改过的那一格应还在");
        assert_eq!(markers(&cols[0]), 0, "玩家改过的区块 (3, 3) 应当作已经生成过，没有 marker");
        assert_same(&cols[0], edited, "区块 (3, 3)");
        assert!(markers(&cols[1]) > 0, "没改过的区块 (5, 5) 里应有 marker");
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

// ---------------- 已生成的区块不动 ----------------

// mod-worldgen / 已生成的区块不动 / 后装的地物不进去过的区块
#[test]
fn 后装的地物不进去过的区块() {
    in_child(concat!(module_path!(), "::后装的地物不进去过的区块"), || {
        testgen::install();
        let mut g = Rig::new("worldgen-visited");
        let first = g.first_visit();

        g.open(false, Some(marker_table()));
        let again = g.load((0, 0), &around((0, 0)));
        for ((c, now), before) in around((0, 0)).iter().zip(&again).zip(&first) {
            assert_same(now, before, &format!("去过的区块 {c:?}"));
        }
        // 埋着的那一层在挖开时才放：去过的区块挖开也没有
        assert_eq!(markers(&g.dig((0, 0))), 0, "去过的区块 (0, 0) 挖开地底也不应有 marker");

        let far = g.load((100, 100), &[(100, 100)]).remove(0);
        let shown = markers(&far);
        assert!(shown > 0, "从没去过的区块 (100, 100) 里应有 marker");
        assert!(markers(&g.dig((100, 100))) > shown, "从没去过的区块 (100, 100) 挖开地底应露出埋着的 marker（上面 (0, 0) 挖开的对照）");

        g.close();
        let w: serde_json::Value = serde_json::from_slice(&fs::read(g.root.join(WORLD).join("world.json")).expect("读 world.json")).expect("解析 world.json");
        assert_eq!(w["version"], 3, "存档版本号应不变");
    });
}

// mod-worldgen / 已生成的区块不动 / 再存再开还是一样
#[test]
fn 再存再开还是一样() {
    in_child(concat!(module_path!(), "::再存再开还是一样"), || {
        testgen::install();
        let mut g = Rig::new("worldgen-again");
        let first = g.first_visit();
        let table = marker_table();

        // 上一个场景：装上 marker 打开，去过 (0, 0) 和 (100, 100)，保存关闭
        g.open(false, Some(table.clone()));
        assert_eq!(markers(&g.load((0, 0), &[(0, 0)])[0]), 0, "前提：第二次打开时 (0, 0) 没有 marker");
        let far = g.load((100, 100), &around((100, 100)));
        assert!(markers(&far[4]) > 0, "前提：第二次打开时 (100, 100) 里有 marker");
        g.close();

        g.open(false, Some(table));
        let home = g.load((0, 0), &around((0, 0)));
        assert_eq!(markers(&home[4]), 0, "再打开时 (0, 0) 应还是没有 marker");
        for ((c, now), before) in around((0, 0)).iter().zip(&home).zip(&first) {
            assert_same(now, before, &format!("第一次去过的区块 {c:?}"));
        }
        let far_again = g.load((100, 100), &around((100, 100)));
        for ((c, now), before) in around((100, 100)).iter().zip(&far_again).zip(&far) {
            assert_same(now, before, &format!("第二次去过的区块 {c:?}"));
        }
    });
}

// mod-worldgen / 已生成的区块不动 / 旧存档
#[test]
fn 旧存档() {
    in_child(concat!(module_path!(), "::旧存档"), || {
        testgen::install();
        let mut g = Rig::new("worldgen-legacy");
        let edited = g.edited_world();
        // 旧存档没有这份记录
        for p in g.records() {
            let _ = fs::remove_file(&p);
            assert!(!p.exists(), "前提：旧存档没有 {}", p.display());
        }

        g.open(false, Some(marker_table()));
        g.check_legacy(&edited);
    });
}

// mod-worldgen / 已生成的区块不动 / 记录坏了
#[test]
fn 记录坏了() {
    in_child(concat!(module_path!(), "::记录坏了"), || {
        testgen::install();
        let mut g = Rig::new("worldgen-damaged");
        let edited = g.edited_world();
        assert!(g.records()[0].is_file(), "前提：保存后有 generated.json");
        for p in g.records() {
            fs::write(&p, b"\xff\x00}{ rmc-test \xfe").expect("写乱码");
        }
        let table = marker_table();

        let log = world::log::Capture::start();
        g.open(false, Some(table));
        assert!(log.has("generated.json"), "应有一条警告含 generated.json，收到的是：{:?}", log.lines());
        g.check_legacy(&edited);
    });
}
