//! 场景测试：原版世界存了再开、以前存下的原版世界（openspec 变更 terrain-features，
//! specs/vanilla-features/spec.md 的「去过的地方不长树」）。
//!
//! 约定（照 `scenario_world_generator.rs`）：
//! - 打开、关闭世界走 `session::check_new` → `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 世界都是预设 `minecraft:normal`、种子 [`SEED`]，出生点周围（[`home`]）有树，每个测试先断言这一点；
//! - 放地物之前的地形：把同一个种子的存档的生成器设置改成 `"features": false` 再打开（[`bare`]）；
//! - 存档都在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 都要读官方 jar，名字以 `jar_` 开头，找不到 jar 就失败。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::Column;
use world::generated::Generated;

type Col = (i32, i32);

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 出生点周围全是森林的种子（12345 的出生点周围没有树）。
const SEED: u32 = 23;
/// 名单里代表"有原版地表的地物"的一项（design.md D3）。
const SURFACE: &str = "minecraft:surface_features";
/// 没去过的区块：离去过的（[`home`]）隔着一个区块，周围八个也都没去过。
const FAR: Col = (3, 0);
/// 等区块生成的上限。
const LIMIT: Duration = Duration::from_secs(60);

// ---------------- 辅助 ----------------

/// 出生点所在的区块和周围 8 个。
fn home() -> Vec<Col> {
    (-1..=1).flat_map(|z| (-1..=1).map(move |x| (x, z))).collect()
}

/// 两列里不一样的格子（列内坐标）。
fn diff<'a>(a: &'a Column, b: &'a Column) -> impl Iterator<Item = (usize, i32, usize)> + 'a {
    assert_eq!(a.height, b.height, "两列的高度范围应一样");
    a.height.ys().flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).filter(|&(x, y, z)| a.get(x, y, z) != b.get(x, y, z))
}

/// 两列逐格比较，不一样就失败，信息里列出前几格。
fn assert_same(now: &Column, want: &Column, what: &str) {
    let l: Vec<String> = diff(now, want)
        .take(5)
        .map(|(x, y, z)| format!("({x}, {y}, {z}) {} → {}", world::name_of(want.get(x, y, z)), world::name_of(now.get(x, y, z))))
        .collect();
    assert!(l.is_empty(), "{what} 应逐格一样，前几处不同（列内坐标，应当是 → 现在）：{l:?}");
}

/// 一列里树干和树叶的个数。
fn trees(c: &Column) -> usize {
    c.height
        .ys()
        .flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4)))
        .filter(|&(x, y, z)| {
            let n = world::name_of(c.get(x, y, z));
            let n = n.split('[').next().unwrap_or(&n);
            n.ends_with("_log") || n.ends_with("_leaves")
        })
        .count()
}

/// 前提：[`home`] 的每个区块都有原版的树，`bare`（同样这些区块放地物之前的样子）里都没有。
fn assert_decorated(cols: &[Arc<Column>], bare: &[Arc<Column>]) {
    for ((c, col), b) in home().iter().zip(cols).zip(bare) {
        assert_eq!(trees(b), 0, "前提：\"features\": false 的区块 {c:?} 里没有树");
        assert!(trees(col) > 0, "前提：新世界的区块 {c:?} 里应有树（和 \"features\": false 的不同）");
    }
}

/// 一个临时存档根目录和打开着的世界（可能没打开），没有模组。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    ents: crate::entities::World,
    hooks: Arc<sim::hooks::Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Self {
        assert!(crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        Self {
            o: None,
            ents: crate::entities::World::new(),
            hooks: Arc::new(sim::hooks::build(&[], &sim::hooks::Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        }
    }

    fn open(&mut self, new: Option<&NewWorld>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
        self.ents = crate::entities::World::new();
        // 这里的种子和测试里的不一样：读档时用了它就能看出来
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 999,
            earth: None,
            preset: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new, WORLD, &mut self.ents).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        assert_eq!(o.terrain.preset().as_str(), "minecraft:normal", "前提：打开的是原版世界");
        self.o = Some(o);
    }

    /// 新建原版世界并打开。
    fn create(&mut self) {
        self.open(Some(&NewWorld { name: WORLD.into(), seed: SEED, creative: true, earth: None, preset: Some("minecraft:normal".into()) }));
    }

    /// 读档打开。
    fn reopen(&mut self) {
        self.open(None);
    }

    /// 保存关闭（等写盘线程写完）。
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

    fn file(&self, name: &str) -> PathBuf {
        self.root.join(WORLD).join(name)
    }

    /// 存档里的 `generated.json`。
    fn records(&self) -> Generated {
        let b = fs::read(self.file("generated.json")).expect("保存后应有 generated.json");
        Generated::decode(&b).unwrap_or_else(|e| panic!("generated.json 应读得出来：{e}"))
    }

    /// 改 `world.json` 里生成器的设置（世界要先关上）。
    fn edit_settings(&self, f: impl FnOnce(&mut serde_json::Map<String, Value>)) {
        assert!(self.o.is_none(), "世界还开着");
        let p = self.file("world.json");
        let mut v: Value = serde_json::from_slice(&fs::read(&p).expect("读 world.json")).expect("解析 world.json");
        f(v["generator"]["generator"].as_object_mut().expect("原版世界的存档应有生成器设置"));
        fs::write(&p, serde_json::to_vec_pretty(&v).expect("写成 JSON")).expect("写 world.json");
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

/// 同一个种子、设置写着 `"features": false` 的世界里 [`home`] 的区块。
fn bare() -> Vec<Arc<Column>> {
    let mut g = Rig::new("features-bare");
    g.create();
    g.close();
    g.edit_settings(|s| {
        s.insert("features".into(), false.into());
    });
    g.reopen();
    g.load((0, 0), &home())
}

// ---------------- 去过的地方不长树 ----------------

/// vanilla-features / 去过的地方不长树 / 存了再开
#[test]
fn jar_features_survive_reopen() {
    let mut g = Rig::new("features-reopen");
    g.create();
    let before = g.load((0, 0), &home());
    g.close();
    assert_decorated(&before, &bare());

    let r = g.records();
    for c in home() {
        let set = r.set_of(c).unwrap_or_else(|| panic!("generated.json 里应记着加载过的区块 {c:?}"));
        assert!(set.iter().any(|s| s == SURFACE), "区块 {c:?} 的名单里应有 {SURFACE}：{set:?}");
    }

    g.reopen();
    let after = g.load((0, 0), &home());
    for ((c, now), was) in home().iter().zip(&after).zip(&before) {
        assert_same(now, was, &format!("再打开以后的区块 {c:?}"));
    }
}

/// vanilla-features / 去过的地方不长树（需求正文：这个变更之前存下的原版世界，去过的区块没有原版地物，没去过的有）
#[test]
fn jar_old_world_keeps_visited_chunks_bare() {
    let mut g = Rig::new("features-old");
    // 没有任何记录的新世界：没去过的区块应当是什么样
    g.create();
    let fresh = g.load((0, 0), &home());
    let far = g.load(FAR, &[FAR]).remove(0);
    g.close();
    let bare = bare();
    assert_decorated(&fresh, &bare);
    assert!(trees(&far) > 0, "前提：新世界的区块 {FAR:?} 里应有树");

    // 改成这个变更之前存下的样子：出生点周围这些列是在空名单下生成的，别的没去过，设置里没有 features
    let old = Generated::legacy(home());
    assert_eq!(old.sets(), [Vec::<String>::new()], "前提：旧存档只有一个空名单");
    fs::write(g.file("generated.json"), old.encode()).expect("写 generated.json");
    let _ = fs::remove_file(g.file("generated.json.bak"));
    g.edit_settings(|s| {
        s.remove("features");
    });

    // 第二遍：存过一次以后还是这样
    for round in ["第一次打开", "存了再开"] {
        g.reopen();
        let visited = g.load((0, 0), &home());
        for ((c, now), want) in home().iter().zip(&visited).zip(&bare) {
            assert_same(now, want, &format!("{round}：去过的区块 {c:?} 和 \"features\": false 的"));
        }
        let now = g.load(FAR, &[FAR]).remove(0);
        assert_same(&now, &far, &format!("{round}：没去过的区块 {FAR:?} 和新世界的"));
        g.close();

        let r = g.records();
        for c in home() {
            assert_eq!(r.set_of(c), Some(&Vec::new()), "{round}：去过的区块 {c:?} 应还记在空名单下");
        }
        assert!(r.set_of(FAR).is_some_and(|s| s.iter().any(|s| s == SURFACE)), "{round}：新去的区块 {FAR:?} 的名单里应有 {SURFACE}：{:?}", r.set_of(FAR));
    }
}
