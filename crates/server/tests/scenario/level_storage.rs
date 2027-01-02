//! 场景测试：每个维度一个目录、写到一半断电、旧格式的世界不打开（openspec 变更 level-set，`specs/level-storage/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 在临时目录里真的建世界、存、关、重新打开，走 `session` 的 `prepare`、`save`、`close`。世界是超平坦的，不读官方 jar。
//! 双世界场景通过数据包打开洞穴，并从各自加载好的区块读写方块。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::{Game, NoHost};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use server::world::save::dimension_dir;
use server::world::save::testkit::{block_at, copy_sample, host_json, level_json, overworld_dir, pack_with_dimensions, temp_root};
use server::world::session::{self, Config, Create, Info, Owner, Place, Prepared};
use server::world::{StoreEdit, save};
use server::{DedicatedServer, StartError, Tuning, WorldSetup};
use sim::Blocks;
use sim::border::Border;
use sim::commands::{EntityId, Me};
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::level::{self, BlockEntity, Moving, TICK_VANILLA};
use sim::mob::Kind;
use sim::place::dir_of;
use sim::player::GameMode;
use sim::things::{Frame, Stand};
use world::chunks::Center;
use world::generated::Generated;
use world::{BlockId, Identifier, reg};

use crate::level_set::{CAVE, OVERWORLD, With, add_flat_cave};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
/// 世界的目录名。
pub(crate) const WORLD: &str = "rmc-test-world";
/// 旧格式的样本，存档版本 3。
const OLD: &str = "save-v3-chest";

// ---------------------------------------------------------------- 文件

/// 存档的根目录，丢掉时删掉（断言失败也算）。要比世界先建，这样世界先丢。
pub(crate) struct Root(pub(crate) PathBuf);

impl Root {
    pub(crate) fn new(tag: &str) -> Root {
        Root(temp_root(tag))
    }

    /// 带着旧格式样本的，世界目录是 [`WORLD`]。
    fn with_old(tag: &str) -> Root {
        let root = Root::new(tag);
        copy_sample(OLD, &root.0, WORLD);
        let w = root.world();
        assert_eq!(read_json(&w.join("world.json"))["version"], json!(3), "前提：样本是版本 3");
        assert!(w.join("regions/r.0.0.bin").is_file(), "前提：样本有 regions/r.0.0.bin");
        assert!(!w.join("lock").exists() && !w.join("dimensions").exists(), "前提：样本里没有 lock、dimensions");
        root
    }

    pub(crate) fn world(&self) -> PathBuf {
        self.0.join(WORLD)
    }

    /// 主世界目录里的一个文件。
    fn overworld(&self, file: &str) -> PathBuf {
        overworld_dir(&self.0, WORLD).join(file)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_dir_all(&self.0) {
            eprintln!("临时目录 {} 删不掉：{e}", self.0.display());
        }
    }
}

fn bytes(p: &Path) -> Vec<u8> {
    fs::read(p).unwrap_or_else(|e| panic!("{} 读不了：{e}", p.display()))
}

pub(crate) fn read_json(p: &Path) -> Value {
    serde_json::from_slice(&bytes(p)).unwrap_or_else(|e| panic!("{} 不是 JSON：{e}", p.display()))
}

/// 目录下的全部东西，一层层往下：文件是内容，目录是 None（多出来的空目录也看得出）。
pub(crate) fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![dir.to_owned()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap_or_else(|e| panic!("{} 列不出来：{e}", d.display())) {
            let p = e.unwrap().path();
            if p.is_dir() {
                out.insert(p.clone(), None);
                todo.push(p);
            } else {
                let b = bytes(&p);
                out.insert(p, Some(b));
            }
        }
    }
    out
}

#[track_caller]
pub(crate) fn assert_untouched(dir: &Path, before: &BTreeMap<PathBuf, Option<Vec<u8>>>, what: &str) {
    let after = snapshot(dir);
    assert_eq!(after.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>(), "{what}：不该多出、少掉文件");
    for (p, b) in before {
        assert!(after[p] == *b, "{what}：{} 的内容变了", p.display());
    }
}

/// 路径写成 `/` 的，好按规格里的写法找。
fn slashes(s: &str) -> String {
    s.replace('\\', "/")
}

/// 打不开的原因；打开了就失败。
#[track_caller]
fn refused(root: &Root) -> String {
    match save::open(&root.0, WORLD) {
        Err(e) => e,
        Ok(_) => panic!("这个世界不该打得开"),
    }
}

/// 世界列表里这一项读不了的原因。
#[track_caller]
fn broken(root: &Root) -> String {
    let all = save::list(&root.0);
    assert_eq!(all.iter().map(|i| i.dir.as_str()).collect::<Vec<_>>(), [WORLD], "列表里应正好有这个世界");
    all[0].broken.clone().expect("应标成读不了")
}

/// 占着一个文件，谁也写不了；丢掉时放开。
struct Occupied {
    #[cfg(windows)]
    _file: fs::File,
    #[cfg(not(windows))]
    block: PathBuf,
}

impl Occupied {
    #[cfg(windows)]
    fn new(p: &Path) -> Occupied {
        use std::os::windows::fs::OpenOptionsExt;
        let file = fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap_or_else(|e| panic!("前提：占得住 {}：{e}", p.display()));
        assert!(fs::File::open(p).is_err(), "前提：别人打不开 {}", p.display());
        Occupied { _file: file }
    }

    /// 别的系统上开着的文件照样能改名、覆盖，所以拿一个不空的目录占住它的临时文件的名字（先写临时文件再改名，design.md D7）。
    #[cfg(not(windows))]
    fn new(p: &Path) -> Occupied {
        let mut name = p.as_os_str().to_owned();
        name.push(".tmp");
        let block = PathBuf::from(name);
        fs::create_dir(&block).unwrap_or_else(|e| panic!("前提：占得住 {}：{e}", block.display()));
        fs::write(block.join("占着"), b"x").unwrap();
        Occupied { block }
    }
}

#[cfg(not(windows))]
impl Drop for Occupied {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.block);
    }
}

// ---------------------------------------------------------------- 世界

fn block(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 打开着的单人世界。
pub(crate) struct Rig {
    save: Option<save::Save>,
    seed: i64,
    name: String,
    bare: Vec<(i32, i32)>,
    pub(crate) g: Game,
    w: StoreEdit,
}

impl Rig {
    /// 新建（目录是空的）或者打开存过的，等原点两边的列加载好。
    fn open(root: &Root) -> Rig {
        let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
        let cfg = Config { dir: Some(root.world()), jar: None, extra_packs: &[], hooks, debug: None };
        let new = Create { name: WORLD.into(), seed: 7, mode: GameMode::Survival, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
        let loaded = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        let prepared = session::prepare(&cfg, Some(loaded), &new, WORLD).unwrap_or_else(|e| panic!("建不了世界：{e}"));
        let mut r = Self::restore(prepared, cfg, pools);
        let end = Instant::now() + LONG;
        while ![(0, 0), (-1, 0)].iter().all(|&(x, z)| r.w.column_loaded(x * 16, z * 16)) {
            assert!(Instant::now() < end, "原点两边的列一直没加载好");
            r.w.update(&[Center { col: (0, 0), speed: (0.0, 0.0) }]);
            std::thread::yield_now();
        }
        r
    }

    /// 恢复世界并触发加载事件；需要方块的场景再按维度等列加载。
    pub(crate) fn restore(prepared: Prepared, cfg: Config<'_>, pools: Arc<jobs::Pools>) -> Rig {
        let mut w = StoreEdit::new(prepared.terrain.clone(), 2, pools);
        let mut g = Game::new(DVec3::new(0.5, -60.0, 0.5), prepared.mode);
        let session::Opened { save, seed, name, bare, .. } = prepared.restore(&cfg, Place::Last, None, &mut w.store, &mut g);
        assert!(save.is_some(), "前提：这个世界读写存档");
        // 从这里起断言失败也会等存档线程停下，见 `Drop`
        let mut r = Rig { save, seed, name, bare, g, w };
        session::fire_load(&mut r.g, &mut r.w);
        r.g.set_me(Me::new("甲", 1));
        r
    }

    #[track_caller]
    pub(crate) fn in_level<R>(&mut self, name: &str, f: impl FnOnce(&mut Game, &mut StoreEdit) -> R) -> R {
        let id = Identifier::parse(name).expect("前提：维度名有效");
        self.g.in_level(id, &mut self.w, |g, w| {
            assert_eq!(g.lv.dimension, id, "前提：切换到了 {name}");
            f(g, w)
        }).unwrap_or_else(|| panic!("{name} 应已打开"))
    }

    fn set(&mut self, p: IVec3, id: BlockId) {
        assert!(self.w.store.set_blocks(&[(p.to_array(), id)]), "前提：{p} 的方块改了");
    }

    /// 放一只，排在最后。
    fn spawn(&mut self, kind: Kind, pos: DVec3) -> u32 {
        self.g.mobs.spawn(kind, pos, false, false)
    }

    /// 活着的生物，按次序：种类、位置、有没有标签 `甲`。
    fn mobs(&self) -> Vec<(Kind, DVec3, bool)> {
        let tagged = |id| self.g.cmd.engine.tags(EntityId::Mob(id)).is_some_and(|t| t.contains("甲"));
        self.g.mobs.list.iter().filter(|m| m.alive()).map(|m| (m.kind, m.pos, tagged(m.id))).collect()
    }

    /// 存一次，不等写完。
    pub(crate) fn save(&mut self) {
        let sv = self.save.as_mut().expect("世界开着");
        session::save(sv, &mut self.g, &mut self.w, Info { name: &self.name, seed: self.seed, bare: &self.bare, owner: Owner::Host });
    }

    /// 报了存档没写成吗。
    fn failed(&mut self) -> bool {
        let sv = self.save.as_mut().expect("世界开着");
        sv.poll();
        sv.error
    }

    /// 存一次，等写完，关掉。
    pub(crate) fn close(mut self) {
        session::close(&mut self.save, &mut self.g, &mut self.w, Info { name: &self.name, seed: self.seed, bare: &self.bare, owner: Owner::Host });
        assert!(self.save.is_none(), "前提：存档写完、放开了");
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // 断言失败时：存档线程停了才好删目录
        if let Some(mut s) = self.save.take() {
            s.finish();
        }
    }
}

/// 用区块仓库的加载票等原点那一列。测试用的票只放在仓库里，不写进存档。
pub(crate) fn load_origin(g: &Game, w: &mut StoreEdit) {
    let mut forced = g.lv.forced_columns();
    forced.insert((0, 0));
    w.store.set_forced(forced);
    let end = Instant::now() + LONG;
    while !w.column_loaded(0, 0) {
        assert!(Instant::now() < end, "{} 的 (0, 0) 一直没加载好", g.lv.dimension);
        w.update(&[]);
        std::thread::yield_now();
    }
}

// ---------------------------------------------------------------- 每个维度一个目录

// level-storage / 每个维度一个目录 / 存在哪
// 只有主世界的那一半；`rmc_test:cave` 的那一半等能开第二个维度以后再补。
#[test]
fn 存在哪() {
    let root = Root::new("level-where");
    let (at, gold) = (IVec3::new(2, -60, 3), block("gold_block"));
    let mut r = Rig::open(&root);
    r.set(at, gold);
    // 有生物和掉落物，`world.json` 里没有它们才说明问题
    r.spawn(Kind::Cow, DVec3::new(3.5, -60.0, 10.5));
    r.g.drops.spawn_item(DVec3::new(5.5, -60.0, 5.5), DVec3::ZERO, Stack::named("diamond", 7).expect("前提：有钻石这种物品"), 10);
    r.close();

    let world = root.world();
    let dir = world.join("dimensions/minecraft/overworld");
    for f in ["region/r.0.0.bin", "level.json"] {
        assert!(dir.join(f).is_file(), "应有 dimensions/minecraft/overworld/{f}");
    }
    assert!(!world.join("regions").exists(), "世界目录下不该有 regions");
    let v = read_json(&world.join("world.json"));
    for k in ["mobs", "drops", "level"] {
        assert!(v.get(k).is_none(), "world.json 里不该有 {k}");
    }
    let level = read_json(&dir.join("level.json"));
    for k in ["mobs", "drops"] {
        assert_eq!(level[k].as_array().map(Vec::len), Some(1), "level.json 的 {k} 里应有放的那一个");
    }

    let mut l = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("应打得开：{e}"));
    l.save.finish();
    assert_eq!(block_at(&l.edits, at), Some(gold), "改的方块在主世界的区域文件里");
}

// level-storage / 每个维度一个目录 / 一个维度的文件写不了
// 拿主世界代替 `rmc_test:cave`，第二个维度的以后再补。
#[test]
fn 一个维度的文件写不了() {
    let root = Root::new("level-occupied");
    let region = root.overworld("region/r.0.0.bin");
    let other = root.overworld("region/r.-1.0.bin");
    let (gold, diamond, iron) = (block("gold_block"), block("diamond_block"), block("iron_block"));
    let (a, b, c) = (IVec3::new(2, -60, 3), IVec3::new(4, -60, 5), IVec3::new(-5, -60, 6));
    let mut r = Rig::open(&root);
    r.set(a, gold);
    r.close();
    let first = bytes(&region);
    assert!(!other.exists(), "前提：旁边那个区域还没有文件");

    let mut r = Rig::open(&root);
    r.set(b, diamond);
    r.set(c, iron);
    r.spawn(Kind::Cow, DVec3::new(3.5, -60.0, 10.5));
    r.g.time.set(5000.0);
    r.g.inv.items[0] = Stack::named("diamond", 7);
    assert!(r.g.inv.items[0].is_some(), "前提：有钻石这种物品");
    assert!(!r.failed(), "前提：还没有写不成的");
    let occupied = Occupied::new(&region);
    r.save();
    let end = Instant::now() + LONG;
    while !r.failed() {
        assert!(Instant::now() < end, "一直没报存档没写成");
        std::thread::yield_now();
    }
    // 报出来时这一次已经写完了，别的文件都该是新的
    assert!(other.is_file(), "另一个区域文件写好了");
    assert_eq!(level_json(&root.0, WORLD)["mobs"].as_array().map(Vec::len), Some(1), "level.json 写好了，里面有牛");
    assert_eq!(read_json(&root.world().join("world.json"))["time"].as_f64(), Some(5000.0), "world.json 写好了");
    assert_eq!(host_json(&root.0, WORLD)["items"][0]["id"], json!("minecraft:diamond"), "玩家的文件写好了");

    drop(occupied);
    assert!(bytes(&region) == first, "前提：占着的时候确实没写成");
    // 这中间没再改过方块：写进去的只能是上次欠着的
    r.close();
    let mut l = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("应打得开：{e}"));
    l.save.finish();
    assert_eq!([a, b, c].map(|p| block_at(&l.edits, p)), [Some(gold), Some(diamond), Some(iron)], "放开以后的下一次存档把它写好");
}

// level-storage / 每个维度一个目录 / 一个维度的 `level.json` 坏了
// 拿主世界代替 `rmc_test:cave`，第二个维度的以后再补。
#[test]
fn 一个维度的level_json坏了() {
    let root = Root::new("level-garbage");
    let (level, bak) = (root.overworld("level.json"), root.overworld("level.json.bak"));
    Rig::open(&root).close();
    // 存过第二次才有备份
    Rig::open(&root).close();
    assert!(level.is_file() && bak.is_file(), "前提：level.json 和它的备份都有");
    let (bad, bad_bak): (&[u8], &[u8]) = (b"\x00\xff rmc-test 1", b"{ rmc-test 2");
    fs::write(&level, bad).unwrap();
    fs::write(&bak, bad_bak).unwrap();
    let world_json = bytes(&root.world().join("world.json"));

    // 第二次还是打不开：没有悄悄换成新的
    for n in 1..=2 {
        let why = refused(&root);
        assert!(slashes(&why).contains("dimensions/minecraft/overworld/level.json"), "第 {n} 次：原因里要有这个文件的路径：{why}");
        assert_eq!(bytes(&level), bad, "第 {n} 次：坏的 level.json 留着");
        assert_eq!(bytes(&bak), bad_bak, "第 {n} 次：坏的备份留着");
        assert!(bytes(&root.world().join("world.json")) == world_json, "第 {n} 次：world.json 没有动");
    }
}

// ---------------------------------------------------------------- 两个实际打开的维度

fn set_in(w: &mut StoreEdit, at: IVec3, id: BlockId) {
    assert!(w.store.set_blocks(&[(at.to_array(), id)]), "前提：改了 {at} 的方块");
}

fn check_block(w: &StoreEdit, at: IVec3, id: BlockId) {
    assert_eq!(w.block(at.x, at.y, at.z), id, "{at} 的方块");
}

// level-storage / 每个维度一个目录 / 存在哪（两个维度）
#[test]
fn 两个维度存在哪() {
    let root = Root::new("level-two-dirs");
    add_flat_cave(&root);
    let with = With::default();
    let edits = [(OVERWORLD, IVec3::new(2, 4, 3), block("gold_block")), (CAVE, IVec3::new(2, 4, 3), block("iron_block"))];
    let mut r = with.open(&root);
    for (name, at, id) in edits {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            set_in(w, at, id);
            g.mobs.spawn(Kind::Pig, at.as_dvec3() + DVec3::Y, false, false);
            g.drops.spawn_item(at.as_dvec3() + DVec3::X, DVec3::ZERO, Stack::named("cobblestone", 5).unwrap(), 10);
        });
    }
    r.close();
    let world = root.world();
    for (name, _, _) in edits {
        let dir = dimension_dir(&world, Identifier::parse(name).unwrap());
        assert_eq!(dir, world.join("dimensions").join(name.replace(':', "/")));
        assert!(dir.join("region/r.0.0.bin").is_file(), "{name} 应有自己的区域文件");
        let level = read_json(&dir.join("level.json"));
        for key in ["mobs", "drops"] {
            assert_eq!(level[key].as_array().map(Vec::len), Some(1), "{name} 的 level.json 中应有一个 {key}");
        }
    }
    assert!(!world.join("regions").exists(), "世界目录下没有 regions");
    let world_json = read_json(&world.join("world.json"));
    for key in ["mobs", "drops", "level"] {
        assert!(world_json.get(key).is_none(), "world.json 里没有 {key}");
    }

    let mut r = with.open(&root);
    for (name, at, id) in edits {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            check_block(w, at, id);
        });
    }
    r.close();
}

// level-storage / 每个维度一个目录 / 存了再开
#[test]
fn 两个维度存了再开() {
    let root = Root::new("level-two-roundtrip");
    add_flat_cave(&root);
    let with = With::default();
    let worlds = [(OVERWORLD, IVec3::new(2, -60, 2), block("gold_block"), 3), (CAVE, IVec3::new(8, 2, 8), block("iron_block"), 6)];
    let chest = block("chest");
    let button = world::id_of("stone_button[face=floor,powered=true]").unwrap();
    let mut r = with.open(&root);
    for (name, at, marker, count) in worlds {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            let chest_at = at + IVec3::X;
            let tick_at = at + IVec3::Z;
            set_in(w, at, marker);
            set_in(w, chest_at, chest);
            let mut items = vec![None; level::slot_count(chest)];
            items[0] = Stack::named("cobblestone", 5);
            assert!(items[0].is_some(), "前提：有圆石这种物品");
            g.lv.restore(chest_at, level::kind(chest), BlockEntity { items, ..Default::default() });
            set_in(w, tick_at, button);
            g.lv.schedule(tick_at, 7, 0, false);
            let pos = at.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
            g.mobs.spawn(Kind::Pig, pos, false, false);
            g.drops.spawn_item(pos + DVec3::Z, DVec3::ZERO, Stack::named("cobblestone", count).unwrap(), 10);
        });
    }
    r.g.lv.border.set_size(100.0);
    r.in_level(CAVE, |g, _| {
        g.lv.forceloads.insert((2, 3));
    });
    r.close();

    let mut r = with.open(&root);
    for (name, at, marker, count) in worlds {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            let chest_at = at + IVec3::X;
            let tick_at = at + IVec3::Z;
            check_block(w, at, marker);
            check_block(w, chest_at, chest);
            check_block(w, tick_at, button);
            let items = &g.lv.entities.get(&chest_at).expect("原来的位置应有箱子数据").items;
            assert_eq!(items[0], Stack::named("cobblestone", 5));
            assert_eq!(items.iter().flatten().count(), 1, "箱子里只有这一叠");
            assert_eq!(g.lv.waiting(), [(7, 0, tick_at, false, TICK_VANILLA)], "还差 7 刻的计划刻在原来的位置");
            let pos = at.as_dvec3() + DVec3::new(2.5, 0.0, 0.5);
            let mobs: Vec<_> = g.mobs.list.iter().map(|m| (m.kind, m.pos)).collect();
            assert_eq!(mobs, [(Kind::Pig, pos)], "只有自己世界里原来的那只猪");
            let drops: Vec<_> = g.drops.list.iter().map(|d| (d.pos, d.stack.name(), d.stack.count)).collect();
            assert_eq!(drops, [(pos + DVec3::Z, "cobblestone", count)], "只有自己世界里原来的那叠掉落物");
            if name == OVERWORLD {
                assert_eq!(g.lv.border.size(), 100.0);
                assert!(g.lv.forceloads.is_empty());
            } else {
                assert_eq!(g.lv.border.size(), Border::default().size());
                assert_eq!(g.lv.forceloads.iter().copied().collect::<Vec<_>>(), [(2, 3)]);
            }
        });
    }
    r.close();
}

/// 安装把主世界建筑高度缩到 0～127 的超平坦数据包。
fn pack_short_overworld(root: &Root, settings: Value) -> PathBuf {
    pack_flat_overworld(root, "short-overworld", 0, 128, settings)
}

/// 安装指定建筑高度和地层的主世界超平坦数据包。
fn pack_flat_overworld(root: &Root, name: &str, min_y: i32, height: i32, settings: Value) -> PathBuf {
    let overworld = json!({
        "type": {
            "has_skylight": false, "has_ceiling": true, "has_ender_dragon_fight": false,
            "coordinate_scale": 1.0, "min_y": min_y, "height": height, "logical_height": height,
            "infiniburn": "#minecraft:infiniburn_overworld", "ambient_light": 0.0,
            "monster_spawn_light_level": 7, "monster_spawn_block_light_limit": 0
        },
        "generator": { "type": "minecraft:flat", "settings": settings }
    });
    pack_with_dimensions(&root.world().join("datapacks"), name, &[("minecraft/dimension/overworld.json", overworld)])
}

// level-set / 一局里有哪些世界 / 盖掉主世界的数据包拿掉了（第三轮 F1：熔炉熄火后与临时地形相同）
#[test]
fn 熔炉熄火后与临时地形相同仍保留物品() {
    let root = Root::new("level-short-overworld-furnace-layer");
    let with = With::default();
    let at = IVec3::new(2, 4, 3);
    let lit = world::id_of("furnace[facing=north,lit=true]").unwrap();
    let unlit = world::id_of("furnace[facing=north,lit=false]").unwrap();
    let items = vec![None, None, Some(Stack::named("iron_ingot", 3).unwrap())];

    let mut r = with.open(&root);
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at, world::AIR);
    r.set(at, lit);
    r.g.lv.restore(at, level::kind(lit), BlockEntity { items: items.clone(), data: [1, 20, 0, 0], ..Default::default() });
    r.close();

    // 在默认的四层上加一层熔炉，让熄火后的方块与同层的临时地形相同。
    let mut settings = world::flat::default_settings()["settings"].clone();
    settings["layers"].as_array_mut().unwrap().push(json!({ "block": "minecraft:furnace", "height": 1 }));
    let pack = pack_short_overworld(&root, settings);
    let mut r = with.open(&root);
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at + IVec3::X, unlit);
    check_block(&r.w, at, lit);
    let saved = r.g.lv.entities.get(&at).expect("前提：读回点燃的熔炉数据");
    assert_eq!(saved.items, items);
    assert_eq!(saved.data[0], 1);
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：主世界走了一刻");
    check_block(&r.w, at, unlit);
    r.close();

    let mut r = with.open(&root);
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at, unlit);
    let saved = r.g.lv.entities.get(&at).expect("数据包仍启用时，重开应读回熄火的熔炉数据");
    assert_eq!(saved.items, items);
    assert_eq!(saved.data[0], 0);
    r.close();

    fs::remove_dir_all(pack).unwrap();
    let mut r = with.open(&root);
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at + IVec3::X, world::AIR);
    check_block(&r.w, at, unlit);
    let saved = r.g.lv.entities.get(&at).expect("移除数据包后应读回熄火的熔炉数据");
    assert_eq!(saved.items, items);
    assert_eq!(saved.data[0], 0);
    r.close();
}

// level-set / 一局里有哪些世界 / 需求的说明：同一个 id 以数据包的为准（第四轮 F1、S2：洞穴熔炉）
#[test]
fn 洞穴熔炉熄火后与临时地形相同仍保留物品() {
    let root = Root::new("level-cave-furnace-layer");
    add_flat_cave(&root);
    let with = With::default();
    let at = IVec3::new(2, 2, 3);
    let lit = world::id_of("furnace[facing=north,lit=true]").unwrap();
    let unlit = world::id_of("furnace[facing=north,lit=false]").unwrap();
    let items = vec![None, None, Some(Stack::named("iron_ingot", 3).unwrap())];

    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)), "前提：存下强制加载票，让无人的洞穴也走刻");
        load_origin(g, w);
        check_block(w, at, world::AIR);
        set_in(w, at, lit);
        g.lv.restore(at, level::kind(lit), BlockEntity { items: items.clone(), data: [1, 20, 0, 0], ..Default::default() });
    });
    r.close();

    // 保留原包的维度类型和两层地形，让后来启用的包在上面铺一层熔炉。
    let datapacks = root.world().join("datapacks");
    let dim_file = "rmc_test/dimension/cave.json";
    let mut cave = read_json(&datapacks.join("cave/data").join(dim_file));
    cave["generator"]["settings"]["layers"].as_array_mut().unwrap().push(json!({ "block": "minecraft:furnace", "height": 1 }));
    let pack = pack_with_dimensions(&datapacks, "cave-furnace-override", &[(dim_file, cave)]);
    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.contains(&(0, 0)), "前提：读回洞穴的强制加载票");
        load_origin(g, w);
        check_block(w, at + IVec3::X, unlit);
        check_block(w, at, lit);
        let saved = g.lv.entities.get(&at).expect("前提：读回点燃的熔炉数据");
        assert_eq!(saved.items, items);
        assert_eq!(saved.data[0], 1);
    });
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：从主世界推进了一刻");
    r.in_level(CAVE, |g, w| {
        check_block(w, at, unlit);
        assert_eq!(g.lv.entities[&at].data[0], 0, "洞穴的熔炉应耗尽燃烧时间");
    });
    r.close();

    let reopen = |base: BlockId| {
        let mut r = with.open(&root);
        r.in_level(CAVE, |g, w| {
            load_origin(g, w);
            check_block(w, at + IVec3::X, base);
            check_block(w, at, unlit);
            let saved = g.lv.entities.get(&at).expect("重开洞穴应读回熄火的熔炉数据");
            assert_eq!(saved.items, items);
            assert_eq!(saved.data[0], 0);
        });
        r.close();
    };
    reopen(unlit);
    fs::remove_dir_all(pack).unwrap();
    reopen(world::AIR);
}

/// 漏斗从上方给地形自带的熔炉送一块圆石，再用两种地形读同一份存档。
fn check_generated_furnace_roundtrip(root: &Root, pack: PathBuf, dimension: &str, at: IVec3) {
    let with = With::default();
    let mut r = with.open(root);
    let unlit = world::id_of("furnace[facing=north,lit=false]").unwrap();
    let hopper = world::id_of("minecraft:hopper[facing=down,enabled=true]").expect("前提：有启用的漏斗");
    let cobble = Stack::named("cobblestone", 1).expect("前提：有圆石物品");
    let hopper_at = at + IVec3::Y;
    let neighbor = at + IVec3::X;

    r.in_level(dimension, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)), "前提：让原点列保持加载并走刻");
        load_origin(g, w);
        check_block(w, at, unlit);
        check_block(w, neighbor, unlit);
        check_block(w, hopper_at, world::AIR);
        assert!(g.lv.entities.get(&at).is_none_or(|be| be.items.iter().all(Option::is_none)), "前提：生成的熔炉是空的");

        set_in(w, hopper_at, hopper);
        let mut items = vec![None; level::slot_count(hopper)];
        items[0] = Some(cobble.clone());
        g.lv.restore(hopper_at, level::kind(hopper), BlockEntity { items, ..Default::default() });
        let cell = world::height::cell(at.x, at.y, at.z);
        assert!(!w.store.edits().get(&(0, 0)).is_some_and(|edits| edits.contains_key(&cell)), "前提：熔炉所在格没有方块改动");
    });

    let expected = vec![Some(cobble), None, None];
    let check_furnace = |g: &Game, w: &StoreEdit| {
        check_block(w, at, unlit);
        let furnace = g.lv.entities.get(&at).expect("应有熔炉数据");
        assert_eq!(furnace.items, expected, "只有原料格里有一块圆石");
        assert_eq!(furnace.data[0], 0, "没有燃料，熔炉始终未点燃");
    };

    // 从主世界走一刻，由漏斗自己的方块实体刻送入原料。
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：从主世界推进了一刻");
    r.in_level(dimension, |g, w| {
        check_furnace(g, w);
        assert!(g.lv.entities[&hopper_at].items.iter().all(Option::is_none), "漏斗已送出圆石");
    });
    r.close();

    let reopen = |base: BlockId| {
        let mut r = with.open(root);
        r.in_level(dimension, |g, w| {
            load_origin(g, w);
            check_block(w, neighbor, base);
            check_furnace(g, w);
        });
    };
    // 第一次重开只读，移除数据包后仍从同一次保存恢复。
    reopen(unlit);
    fs::remove_dir_all(pack).unwrap();
    reopen(world::AIR);
}

// level-set / 一局里有哪些世界 / 盖掉主世界的数据包拿掉了（第五轮 F1、S1：熔炉只收到原料）
#[test]
fn 主世界生成的熔炉收到原料后重开仍保留物品() {
    let root = Root::new("level-overworld-generated-furnace");
    let mut settings = world::flat::default_settings()["settings"].clone();
    settings["layers"].as_array_mut().unwrap().push(json!({ "block": "minecraft:furnace", "height": 1 }));
    let pack = pack_short_overworld(&root, settings);
    check_generated_furnace_roundtrip(&root, pack, OVERWORLD, IVec3::new(3, 4, 3));
}

// level-set / 一局里有哪些世界 / 同一个 id 以数据包的为准（第五轮 F1、S1：洞穴熔炉只收到原料）
#[test]
fn 洞穴生成的熔炉收到原料后重开仍保留物品() {
    let root = Root::new("level-cave-generated-furnace");
    add_flat_cave(&root);
    // 移除覆盖包后，原包继续提供洞穴及其两层地形。
    let datapacks = root.world().join("datapacks");
    let dim_file = "rmc_test/dimension/cave.json";
    let mut cave = read_json(&datapacks.join("cave/data").join(dim_file));
    cave["generator"]["settings"]["layers"].as_array_mut().unwrap().push(json!({ "block": "minecraft:furnace", "height": 1 }));
    let pack = pack_with_dimensions(&datapacks, "cave-furnace-override", &[(dim_file, cave)]);
    check_generated_furnace_roundtrip(&root, pack, CAVE, IVec3::new(3, 2, 3));
}

// level-set / 一局里有哪些世界 / 盖掉主世界的数据包拿掉了（熔炉里的物品和燃烧时间）
// S2：高度之外的蜂巢和按钮弹起的计划刻也要保留。
// 第三轮 S1：高度之外的活塞暂停移动，展示框留在墙上并保留所装物品。
#[test]
fn 主世界恢复高度后熔炉里的物品还在() {
    let root = Root::new("level-short-overworld-furnace");
    let with = With::default();
    let at = IVec3::new(2, 150, 3);
    let furnace = world::id_of("furnace[facing=north,lit=true]").expect("前提：有点燃的熔炉");
    let iron = Stack::named("iron_ingot", 3).expect("前提：有铁锭这种物品");
    let items = vec![None, None, Some(iron)];
    let button_at = at + IVec3::X;
    let hive_at = at + IVec3::Z;
    let button = world::id_of("stone_button[face=floor,powered=true]").unwrap();
    let released = world::id_of("stone_button[face=floor,powered=false]").unwrap();
    let nest = block("bee_nest");
    let guest = sim::mob::bee::Guest { ticks: 5, min: 600, nectar: true, health: 10.0, ..Default::default() };
    let moving_at = at + IVec3::X * 4;
    let moving_block = world::id_of("moving_piston[facing=east,type=normal]").unwrap();
    let diamond_block = block("diamond_block");
    let movement = Moving { id: diamond_block, dir: dir_of(IVec3::X), extending: true, source: false, progress: 0.5, old: 0.0, born: 0, ticked: 0 };
    let wall_at = at + IVec3::Z * 4;
    let frame = Frame {
        pos: wall_at + IVec3::X, dir: dir_of(IVec3::X), glow: false,
        item: Some(Stack::named("diamond", 1).unwrap()), rot: 3,
    };

    let mut r = with.open(&root);
    load_origin(&r.g, &mut r.w);
    r.set(at, furnace);
    r.g.lv.restore(at, level::kind(furnace), BlockEntity { items: items.clone(), data: [20, 20, 0, 0], ..Default::default() });
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：主世界走了一刻");
    let data = r.g.lv.entities[&at].data;
    assert_eq!(data[0], 19, "前提：熔炉确实在走刻");
    r.set(button_at - IVec3::Y, world::STONE);
    r.set(button_at, button);
    r.g.lv.schedule(button_at, 20, 0, false);
    r.set(hive_at, nest);
    r.g.mobs.hives.insert(hive_at, sim::mob::bee::Hive { bees: vec![guest] });
    // 写入被活塞推出一半的钻石块和挂在墙上的展示框。
    r.set(moving_at, moving_block);
    r.g.lv.moving.insert(moving_at, movement);
    r.set(wall_at, world::STONE);
    r.g.lv.frames.push(frame.clone());
    assert!(r.g.lv.game_rules.set(Rule::ENTITY_DROPS, 0));
    r.close();
    let world_json = root.world().join("world.json");
    let generation = read_json(&world_json)["saved"].as_u64().expect("前提：原高度的世界已存盘");

    let pack = pack_short_overworld(&root, world::flat::default_settings()["settings"].clone());
    let mut r = with.open(&root);
    let height = r.g.lv.kind.height;
    assert_eq!((height.min_y(), height.max_y()), (0, 127), "前提：数据包把熔炉留在建筑高度之外");
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at, world::AIR);
    check_block(&r.w, button_at, world::AIR);
    check_block(&r.w, hive_at, world::AIR);
    check_block(&r.w, moving_at, world::AIR);
    check_block(&r.w, wall_at, world::AIR);
    assert!(r.g.lv.waiting().contains(&(20, 0, button_at, false, TICK_VANILLA)), "前提：缩小高度后仍读到按钮的计划刻");
    assert_eq!(r.g.mobs.hives[&hive_at].bees, [guest], "前提：缩小高度后仍读到巢里的蜜蜂");
    assert_eq!(r.g.lv.moving.get(&moving_at), Some(&movement), "前提：缩小高度后仍读到移动中的方块");
    assert_eq!(r.g.lv.frames.as_slice(), std::slice::from_ref(&frame), "前提：缩小高度后仍读到展示框和其中的物品");
    assert!(!r.g.lv.game_rules.on(Rule::ENTITY_DROPS), "前提：实体掉落已关闭");
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：熔炉所在的列加载后，主世界走了一刻");
    // 让按钮的计划刻到期，并跨过活塞落定和蜂巢、展示框的支撑检查。
    for _ in 1..20 {
        assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：缩小高度的主世界继续走刻");
    }
    r.close();
    assert_eq!(read_json(&world_json)["saved"].as_u64(), Some(generation + 1), "前提：缩小高度后确实存了一次");
    fs::remove_dir_all(pack).unwrap();

    let mut r = with.open(&root);
    let height = r.g.lv.kind.height;
    assert_eq!((height.min_y(), height.max_y()), (-64, 319));
    load_origin(&r.g, &mut r.w);
    check_block(&r.w, at, furnace);
    let saved = r.g.lv.entities.get(&at).expect("原来的位置应有熔炉数据");
    assert_eq!(saved.items, items, "恢复高度后应读回熔炉里的物品");
    assert_eq!(saved.data, data, "高度之外的熔炉不应消耗燃烧时间");
    check_block(&r.w, hive_at, nest);
    let hive = r.g.mobs.hives.get(&hive_at).expect("恢复高度后应读回原来的蜂巢数据");
    assert_eq!(hive.bees, [guest], "高度之外的蜂巢应保留原来的蜜蜂和巢内时间");
    check_block(&r.w, moving_at, moving_block);
    assert_eq!(r.g.lv.moving.get(&moving_at), Some(&movement), "恢复高度后应读回活塞推动的方块和原来的进度");
    check_block(&r.w, wall_at, world::STONE);
    assert_eq!(r.g.lv.frames.as_slice(), std::slice::from_ref(&frame), "恢复高度后应读回原来的展示框和其中的物品");
    check_block(&r.w, button_at, button);
    assert!(r.g.lv.waiting().contains(&(0, 0, button_at, false, TICK_VANILLA)), "恢复高度后应读回已到期的按钮计划刻");
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：恢复高度的主世界走了一刻");
    check_block(&r.w, button_at, released);
    check_block(&r.w, moving_at, moving_block);
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：恢复高度的主世界又走了一刻");
    check_block(&r.w, moving_at, diamond_block);
    assert!(!r.g.lv.moving.contains_key(&moving_at), "钻石块落定后应清掉移动记录");
}

// level-set / 一局里有哪些世界 / 盖掉主世界的数据包拿掉了（第四轮 F3、S3：抬高底部后的虚空）
#[test]
fn 主世界抬高底部后照常处理虚空中的实体和玩家() {
    let root = Root::new("level-raised-overworld-void");
    let with = With::default();
    let player_at = DVec3::new(2.5, -60.0, 3.5);
    let stand_at = DVec3::new(5.5, -60.0, 6.5);
    let drop_at = DVec3::new(8.5, -60.0, 9.5);
    let diamond = Stack::named("diamond", 1).expect("前提：有钻石这种物品");
    let elytra = Stack::named("elytra", 1).expect("前提：有鞘翅这种装备");
    let gear = [Some(elytra), None, None];

    let mut r = with.open(&root);
    assert_eq!(r.g.lv.kind.height.min_y(), -64, "前提：原来是普通超平坦世界");
    load_origin(&r.g, &mut r.w);
    r.g.place(player_at, 0.0, 0.0);
    r.g.lv.stands.push(Stand { pos: stand_at, old: stand_at, vel: DVec3::ZERO, yaw: 0.0, gear: gear.clone(), hit: 0, on_ground: true, key: 0 });
    r.g.drops.spawn_item(drop_at, DVec3::ZERO, diamond.clone(), 10);
    r.close();

    let pack = pack_flat_overworld(&root, "raised-overworld", 16, 384, world::flat::default_settings()["settings"].clone());
    let mut r = with.open(&root);
    let height = r.g.lv.kind.height;
    assert_eq!((height.min_y(), height.max_y(), height.void()), (16, 399, -48.0), "前提：数据包抬高了建筑底部和虚空界线");
    load_origin(&r.g, &mut r.w);
    let [stand] = r.g.lv.stands.as_slice() else { panic!("前提：走刻前读回了唯一的盔甲架") };
    assert_eq!((stand.pos, &stand.gear), (stand_at, &gear));
    let [drop] = r.g.drops.list.as_slice() else { panic!("前提：走刻前读回了唯一的掉落物") };
    assert_eq!((drop.pos, &drop.stack), (drop_at, &diamond));
    assert_eq!(r.g.player.mode, GameMode::Survival);
    assert_eq!(r.g.player.pos, player_at, "应把玩家读回原来的位置");
    assert_eq!(r.g.player.vitals.health, 20.0, "前提：玩家走刻之前满血");

    // 三者都在虚空界线以下，加载所在列后走一刻。
    assert!(r.g.tick(&mut r.w, &mut NoHost).ran, "前提：抬高底部的主世界走了一刻");
    assert!(r.g.lv.stands.is_empty(), "盔甲架应在虚空中被丢弃");
    assert!(r.g.drops.list.is_empty(), "钻石应被丢弃，盔甲架的装备也不应掉出来");
    assert!(r.g.player.pos.y < height.void(), "玩家仍应在虚空界线以下");
    assert_eq!(r.g.player.vitals.health, 16.0, "生存玩家应受到 4 点虚空伤害");
    let pos = r.g.player.pos;
    r.close();

    fs::remove_dir_all(pack).unwrap();
    let r = with.open(&root);
    assert_eq!(r.g.lv.kind.height.min_y(), -64, "移除数据包后应恢复原来的建筑底部");
    assert!(r.g.lv.stands.is_empty(), "被丢弃的盔甲架及其装备不应重新出现");
    assert!(r.g.drops.list.is_empty(), "被丢弃的钻石不应重新出现");
    assert_eq!(r.g.player.pos, pos, "应读回受伤时存下的位置");
    assert_eq!(r.g.player.vitals.health, 16.0, "应读回受到虚空伤害后的生命值");
    r.close();
}

// reserved-chunks / 划出来的区块不归生成器管 / 改动存得下
#[test]
fn 保留区块的改动存得下() {
    let root = Root::new("level-reserved-roundtrip");
    let with = With::default();
    let from = (10000, 10000);
    let to = (10127, 10127);
    let (cx, cz) = to;
    let stone_at = IVec3::new(cx * 16 + 2, -61, cz * 16 + 3);
    let chest_at = stone_at + IVec3::Y;
    let open = || {
        let mut r = with.open(&root);
        r.w.store.reserve(from, to);
        // 超平坦默认不记生成记录，打开记录后先加载普通列作对照。
        r.w.store.generated.set_current(Vec::new());
        load_origin(&r.g, &mut r.w);
        // 每次打开都重新划区，再点名加载矩形的结束角。
        let mut forced = r.g.lv.forced_columns();
        forced.insert(to);
        r.w.store.set_forced(forced);
        let end = Instant::now() + LONG;
        while !r.w.column_loaded(stone_at.x, stone_at.z) {
            assert!(Instant::now() < end, "保留区块 ({cx}, {cz}) 一直没加载好");
            r.w.update(&[]);
            std::thread::yield_now();
        }
        r
    };

    let mut r = open();
    let stone = block("stone");
    let chest = block("chest");
    let cobblestone = Stack::named("cobblestone", 5).expect("前提：有圆石这种物品");
    r.set(stone_at, stone);
    r.set(chest_at, chest);
    let mut items = vec![None; level::slot_count(chest)];
    items[0] = Some(cobblestone.clone());
    r.g.lv.restore(chest_at, level::kind(chest), BlockEntity { items, ..Default::default() });
    r.close();
    // 模拟缺失生成记录，读档时按玩家改过的列补记，划区后仍不能留下这一列的标记。
    fs::remove_file(root.overworld("generated.json")).unwrap();

    let r = open();
    let height = r.g.lv.kind.height;
    // 把加载回来的整列逐格核对，包括平坦地形本来会填的高度。
    for y in height.min_y()..=height.max_y() {
        for z in cz * 16..(cz + 1) * 16 {
            for x in cx * 16..(cx + 1) * 16 {
                let at = IVec3::new(x, y, z);
                let expected = if at == stone_at {
                    stone
                } else if at == chest_at {
                    chest
                } else {
                    world::AIR
                };
                check_block(&r.w, at, expected);
            }
        }
    }
    let items = &r.g.lv.entities.get(&chest_at).expect("原来的位置应有箱子数据").items;
    assert_eq!(items.first().cloned().flatten(), Some(cobblestone), "第一格应有 5 个圆石");
    assert_eq!(items.iter().flatten().count(), 1, "箱子里只有这一叠");
    r.close();
    let generated = Generated::decode(&bytes(&root.overworld("generated.json"))).expect("应读回生成记录");
    assert!(generated.index_of((0, 0)).is_some(), "普通列应有生成记录");
    assert_eq!(generated.index_of(to), None, "第二次关世界后，保留列仍没有生成记录");
}

// level-storage / 每个维度一个目录 / 命令数据认得别的世界的生物
#[test]
fn 命令数据认得别的世界的生物() {
    let root = Root::new("level-two-tags");
    add_flat_cave(&root);
    let with = With::default();
    let animals = [(OVERWORLD, Kind::Cow, COW, "乙", "甲"), (CAVE, Kind::Pig, DVec3::new(3.5, 2.0, 10.5), "甲", "乙")];
    let mut r = with.open(&root);
    for (name, kind, pos, tag, _) in animals {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            let id = g.mobs.spawn(kind, pos, false, false);
            assert!(g.cmd.engine.add_tag(EntityId::Mob(id), tag), "前提：在 {name} 加上了标签 {tag}");
        });
    }
    r.close();

    let mut r = with.open(&root);
    for (name, kind, pos, tag, other) in animals {
        r.in_level(name, |g, _| {
            let [mob] = g.mobs.list.as_slice() else { panic!("{name} 应只有原来那只生物") };
            assert_eq!((mob.kind, mob.pos), (kind, pos));
            let tags = g.cmd.engine.tags(EntityId::Mob(mob.id)).expect("应读回生物的标签");
            assert!(tags.contains(tag) && !tags.contains(other), "{name} 的生物应有 {tag}，不应有 {other}");
        });
    }
    r.close();
}

// level-storage / 每个维度一个目录 / 一个维度的文件写不了（洞穴的区域文件）
#[test]
fn 洞穴的区域文件写不了() {
    let root = Root::new("level-cave-occupied");
    add_flat_cave(&root);
    let with = With::default();
    let at = IVec3::new(2, 4, 3);
    let (old, new, main) = (block("iron_block"), block("diamond_block"), block("gold_block"));
    let caves = root.world().join("dimensions/rmc_test/cave");
    let region = caves.join("region/r.0.0.bin");
    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        load_origin(g, w);
        set_in(w, at, old);
    });
    r.close();
    let initial = bytes(&region);
    assert!(!root.overworld("region/r.0.0.bin").exists(), "前提：主世界还没有区域文件");

    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        load_origin(g, w);
        check_block(w, at, old);
        set_in(w, at, new);
        g.mobs.spawn(Kind::Pig, DVec3::new(5.5, 2.0, 5.5), false, false);
    });
    r.in_level(OVERWORLD, |g, w| {
        load_origin(g, w);
        set_in(w, at, main);
        g.mobs.spawn(Kind::Cow, COW, false, false);
    });
    r.g.time.set(5000.0);
    r.g.inv.items[0] = Stack::named("diamond", 7);
    assert!(!r.failed(), "前提：还没有写不成的");
    let occupied = Occupied::new(&region);
    r.save();
    let end = Instant::now() + LONG;
    while !r.failed() {
        assert!(Instant::now() < end, "洞穴的区域文件写不成，应报告存档失败");
        std::thread::yield_now();
    }
    assert!(root.overworld("region/r.0.0.bin").is_file(), "主世界的区域文件照常写好");
    assert_eq!(level_json(&root.0, WORLD)["mobs"].as_array().map(Vec::len), Some(1), "主世界的 level.json 写好了");
    assert_eq!(read_json(&caves.join("level.json"))["mobs"].as_array().map(Vec::len), Some(1), "洞穴的 level.json 也写好了");
    assert_eq!(read_json(&root.world().join("world.json"))["time"].as_f64(), Some(5000.0), "共用的 world.json 写好了");
    assert_eq!(host_json(&root.0, WORLD)["items"][0]["id"], json!("minecraft:diamond"), "玩家数据写好了");

    drop(occupied);
    assert_eq!(bytes(&region), initial, "占着时洞穴的区域文件没有写成");
    // 中间没有再改方块；关世界的存档要把上一次欠着的改动写好。
    r.close();
    let mut r = with.open(&root);
    for (name, id) in [(OVERWORLD, main), (CAVE, new)] {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            check_block(w, at, id);
        });
    }
    r.close();
}

// level-storage / 写到一半断电 / 只写了维度的文件（S2：洞穴写失败时主世界的物品转移）
#[test]
fn 洞穴的level_json写失败后钻石不丢不重() {
    let with = With::default();
    let at = IVec3::new(2, -60, 3);
    let chest = block("chest");
    let diamond = Stack::named("diamond", 1).expect("前提：有钻石这种物品");

    for (tag, deposit) in [("level-failed-deposit", true), ("level-failed-withdraw", false)] {
        let root = Root::new(tag);
        add_flat_cave(&root);
        let cave = dimension_dir(&root.world(), Identifier::parse(CAVE).unwrap());
        let path = cave.join("level.json");
        let before = if deposit { (Some(&diamond), None) } else { (None, Some(&diamond)) };
        let after = (before.1, before.0);

        let mut r = with.open(&root);
        load_origin(&r.g, &mut r.w);
        r.set(at, chest);
        r.g.inv.items[0] = before.0.cloned();
        let mut items = vec![None; level::slot_count(chest)];
        items[0] = before.1.cloned();
        r.g.lv.restore(at, level::kind(chest), BlockEntity { items, ..Default::default() });
        r.close();
        let cave_before = bytes(&path);

        let mut r = with.open(&root);
        load_origin(&r.g, &mut r.w);
        check_block(&r.w, at, chest);
        let player_slot = &mut r.g.inv.items[0];
        let chest_slot = &mut r.g.lv.entities.get_mut(&at).expect("前提：读回了主世界的箱子").items[0];
        assert_eq!((player_slot.as_ref(), chest_slot.as_ref()), before, "{tag}：前提是转移前的存档已写好");
        std::mem::swap(player_slot, chest_slot);
        assert_eq!((player_slot.as_ref(), chest_slot.as_ref()), after, "{tag}：前提是钻石已转移");

        // 用非空目录占住临时文件路径，直到最后一次保存的线程结束。
        let tmp = cave.join("level.json.tmp");
        fs::create_dir(&tmp).unwrap();
        let blocker = tmp.join("占着");
        fs::write(&blocker, b"x").unwrap();
        r.save();
        r.save.as_mut().expect("前提：世界在用存档").finish();
        assert!(r.failed(), "{tag}：应报告最后一次保存失败");
        assert_eq!(bytes(&path), cave_before, "{tag}：洞穴的 level.json 没写成");
        drop(r);
        fs::remove_file(blocker).unwrap();
        fs::remove_dir(tmp).unwrap();

        let mut r = with.open(&root);
        load_origin(&r.g, &mut r.w);
        check_block(&r.w, at, chest);
        let chest_items = &r.g.lv.entities.get(&at).expect("应读回主世界的箱子").items;
        let diamonds: u32 = r.g.inv.items.iter().chain(chest_items).flatten().filter(|s| s.id == diamond.id).map(|s| u32::from(s.count)).sum();
        assert_eq!(diamonds, 1, "{tag}：重开后玩家物品栏和箱子合起来应恰好有一颗钻石");
        let restored = (r.g.inv.items[0].as_ref(), chest_items[0].as_ref());
        assert!(restored == before || restored == after, "{tag}：玩家和箱子应一起恢复到同一次保存的状态，实际为 {restored:?}");
    }
}

// level-storage / 每个维度一个目录 / 一个维度的 `level.json` 坏了（洞穴的文件）
#[test]
fn 洞穴的level_json坏了() {
    let root = Root::new("level-cave-garbage");
    add_flat_cave(&root);
    let with = With::default();
    for _ in 0..2 {
        let mut r = with.open(&root);
        r.in_level(CAVE, |_, _| {});
        r.close();
    }
    let caves = root.world().join("dimensions/rmc_test/cave");
    let (level, bak) = (caves.join("level.json"), caves.join("level.json.bak"));
    assert!(level.is_file() && bak.is_file(), "前提：洞穴的 level.json 和备份都已存好");
    fs::write(&level, b"\x00\xff rmc-test cave").unwrap();
    fs::write(&bak, b"{ rmc-test cave backup").unwrap();
    let before = snapshot(&caves);
    let world_json = bytes(&root.world().join("world.json"));

    for _ in 0..2 {
        let why = match with.prepare(&root) {
            Err(why) => why,
            Ok(mut p) => {
                p.save.take().expect("前提：世界在用存档").finish();
                panic!("洞穴的 level.json 和备份都坏了，世界不该打开");
            }
        };
        assert!(slashes(&why).contains("dimensions/rmc_test/cave/level.json"), "原因里要有损坏文件的路径：{why}");
        assert_untouched(&caves, &before, "打开失败后洞穴的文件");
        assert_eq!(bytes(&root.world().join("world.json")), world_json, "打开失败后 world.json 的内容");
    }
}

// ---------------------------------------------------------------- 写到一半断电

const COW: DVec3 = DVec3::new(3.5, -60.0, 10.5);
const PIG: DVec3 = DVec3::new(6.5, -60.0, 2.5);

/// 第一次存档：只有一头牛，有标签 `甲`。返回这时的 `world.json`、`level.json`。
fn first_save(root: &Root) -> [Vec<u8>; 2] {
    let mut r = Rig::open(root);
    let cow = r.spawn(Kind::Cow, COW);
    assert!(r.g.cmd.engine.add_tag(EntityId::Mob(cow), "甲"), "前提：加上了标签");
    assert_eq!(r.mobs(), [(Kind::Cow, COW, true)], "前提：只有一头有标签的牛");
    r.close();
    [bytes(&root.world().join("world.json")), bytes(&root.overworld("level.json"))]
}

/// 第二次存档：在牛前面加一只猪。
fn second_save(root: &Root) {
    let mut r = Rig::open(root);
    assert_eq!(r.mobs(), [(Kind::Cow, COW, true)], "前提：没断电时牛的标签读得回来");
    r.spawn(Kind::Pig, PIG);
    let pig = r.g.mobs.list.pop().expect("刚放了猪");
    r.g.mobs.list.insert(0, pig);
    assert_eq!(r.mobs(), [(Kind::Pig, PIG, false), (Kind::Cow, COW, true)], "前提：猪排在牛前面");
    r.close();
}

/// 断电：`level.json` 写成了，`world.json` 还是第一次的。
fn cut_power(root: &Root, first: &[u8]) {
    let p = root.world().join("world.json");
    assert!(bytes(&p) != first, "前提：后来又写过 world.json");
    fs::write(&p, first).unwrap();
    // 只存过一次时没有备份
    let bak = root.world().join("world.json.bak");
    if bak.exists() {
        fs::remove_file(&bak).unwrap();
    }
}

// level-storage / 写到一半断电 / 只写了维度的文件
#[test]
fn 只写了维度的文件() {
    let root = Root::new("level-cut");
    let [world, level] = first_save(&root);
    second_save(&root);
    cut_power(&root, &world);
    assert_eq!(level_json(&root.0, WORLD)["mobs"].as_array().map(Vec::len), Some(2), "前提：level.json 是第二次的，有猪");
    assert!(bytes(&root.overworld("level.json.bak")) == level, "前提：备份是第一次的");

    let r = Rig::open(&root);
    assert_eq!(r.mobs(), [(Kind::Cow, COW, true)], "只有第一次的牛，标签还是它的");
}

// level-storage / 写到一半断电 / 备份也对不上
#[test]
fn 备份也对不上() {
    let root = Root::new("level-cut-both");
    let [world, level] = first_save(&root);
    second_save(&root);
    // 第三次把猪挪了一格：看得出读的是正式文件，不是备份
    let moved = PIG + DVec3::X;
    let mut r = Rig::open(&root);
    assert_eq!(r.mobs(), [(Kind::Pig, PIG, false), (Kind::Cow, COW, true)], "前提：第二次的存好了");
    r.g.mobs.list[0].pos = moved;
    r.close();
    cut_power(&root, &world);
    let bak = bytes(&root.overworld("level.json.bak"));
    assert!(bak != level && bak != bytes(&root.overworld("level.json")), "前提：备份是第二次的");

    let log = world::log::Capture::start();
    let r = Rig::open(&root);
    assert_eq!(r.mobs(), [(Kind::Pig, moved, false), (Kind::Cow, COW, false)], "生物是 level.json 里的，都没有标签");
    // 并行的测试也在写警告，所以认这个临时目录的路径
    let here = slashes(&root.0.display().to_string());
    let lines = log.lines();
    assert!(lines.iter().any(|l| slashes(l).contains(&here)), "日志里应有一条说这个世界的警告：{lines:?}");
}

// ---------------------------------------------------------------- 旧格式的世界不打开

/// 列表和打开说的是同样的原因：旧格式、要新建世界；什么文件都没有动。返回原因。
#[track_caller]
fn assert_refused_as_old(root: &Root) -> String {
    let before = snapshot(&root.world());
    let listed = broken(root);
    assert_untouched(&root.world(), &before, "列过世界以后");
    assert!(listed.contains("旧格式") && listed.contains("新建世界"), "原因要写明是旧格式的、要新建世界：{listed}");
    assert_eq!(refused(root), listed, "打开时报同样的原因");
    assert_untouched(&root.world(), &before, "打开过以后");
    listed
}

// level-storage / 旧格式的世界不打开 / 单人
#[test]
fn 单人不打开旧格式() {
    let root = Root::with_old("level-old");
    let why = assert_refused_as_old(&root);
    // 路径里可能碰巧有 3，去掉再找
    let plain = slashes(&why).replace(&slashes(&root.0.display().to_string()), "");
    assert!(plain.contains('3'), "原因要写明版本号 3：{why}");
}

// level-storage / 旧格式的世界不打开 / 没写版本号
#[test]
fn 没写版本号() {
    let root = Root::with_old("level-old-bare");
    let p = root.world().join("world.json");
    let mut v = read_json(&p);
    assert!(v.as_object_mut().expect("world.json 是对象").remove("version").is_some(), "前提：去掉了版本号");
    fs::write(&p, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    assert_refused_as_old(&root);
}

// level-storage / 旧格式的世界不打开 / 专用服务器
#[test]
fn 专用服务器不打开旧格式() {
    let root = Root::with_old("level-old-server");
    let properties = ["server-ip=127.0.0.1", "server-port=0", "rmc-websocket-port=0", "online-mode=false", "level-type=minecraft:flat"];
    fs::write(root.0.join("server.properties"), format!("{}\nlevel-name={WORLD}\n", properties.join("\n"))).unwrap();
    let before = snapshot(&root.world());
    // 起不来的原因由程序原样写进日志
    let Err(StartError(why)) = DedicatedServer::start(&root.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()) else { panic!("旧格式的世界不该起得来") };
    assert!(why.contains("旧格式"), "原因要写明是旧格式的：{why}");
    assert_untouched(&root.world(), &before, "服务器没起来以后");
    // 服务器的日志里另写明是哪个世界
    assert_eq!(why, format!("世界 {WORLD} 打不开：{}", broken(&root)), "和世界列表里是同样的原因");
}

// level-storage / 旧格式的世界不打开 / 不拿备份充数
#[test]
fn 不拿备份充数() {
    let root = Root::with_old("level-old-bak");
    fs::write(root.world().join("world.json.bak"), b"\x00\xff rmc-test").unwrap();
    // 里面比过全部文件的名字和内容：两个文件都没有改名
    assert_refused_as_old(&root);
}
