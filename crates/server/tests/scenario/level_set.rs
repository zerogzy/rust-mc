//! 场景测试：一局里有哪些世界（openspec 变更 level-set，`specs/level-set/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；没有对应场景的写「需求的说明」或者 design.md 的哪一条。
//! 在临时目录里真的建世界、存、关、重新打开，走 `session` 的 `prepare`、`restore`、`close`。需要推进的场景走游戏刻。
//! 既检查准备时的维度声明，也检查打开后各维度的方块和生命周期事件。
//! 用到 [`JAR`] 的要官方 26.3 jar，没有就失败。

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use game::{Game, NoHost};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use server::WorldSetup;
use server::world::save::testkit::{block_at, pack_with_dimensions};
use server::world::session::{self, Config, Create, Info, Owner, Place, Prepared};
use server::world::{StoreEdit, save};
use sim::Blocks;
use sim::commands::{EntityId, Me};
use sim::hooks::{Env, LevelLoad, LevelSave, LevelUnload, ModDef, Prio, build};
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::GameMode;
use world::generator::{ChunkGenerator, GeneratorContext, Registry, WorldPreset, set_for_thread};
use world::terrain_gen::{Ground, Terrain};
use world::{AIR, Column, Identifier, LevelHeight};

use crate::level_storage::{Rig, Root, WORLD, assert_untouched, load_origin, read_json, snapshot};

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

pub(crate) const OVERWORLD: &str = "minecraft:overworld";
pub(crate) const CAVE: &str = "rmc_test:cave";
const HILLS: &str = "rmc_test:hills";

// ---------------------------------------------------------------- 数据包

/// 数据包自己的维度类型：高度 0 到 127、没有天空光。
fn cave_type() -> Value {
    json!({
        "has_skylight": false,
        "has_ceiling": true,
        "has_ender_dragon_fight": false,
        "coordinate_scale": 1.0,
        "min_y": 0,
        "height": 128,
        "logical_height": 128,
        "infiniburn": "#minecraft:infiniburn_overworld",
        "ambient_light": 0.0,
        "monster_spawn_light_level": 7,
        "monster_spawn_block_light_limit": 0
    })
}

/// 超平坦的维度，`layers` 从下往上每样一层。
fn flat(ty: impl Into<Value>, layers: &[&str]) -> Value {
    let layers: Vec<Value> = layers.iter().map(|b| json!({ "block": format!("minecraft:{b}"), "height": 1 })).collect();
    let settings = json!({ "biome": "minecraft:plains", "features": false, "lakes": false, "layers": layers, "structure_overrides": [] });
    let ty: Value = ty.into();
    json!({ "type": ty, "generator": { "type": "minecraft:flat", "settings": settings } })
}

/// 用噪声设置 `settings` 的维度。
fn noise(ty: &str, settings: &str) -> Value {
    json!({ "type": ty, "generator": {
        "type": "minecraft:noise",
        "settings": settings,
        "biome_source": { "type": "minecraft:fixed", "biome": "minecraft:plains" }
    } })
}

/// 往世界的 `datapacks` 里放一个包；已经有的盖掉写到的文件。
fn add_pack(root: &Root, name: &str, files: &[(&str, Value)]) -> PathBuf {
    pack_with_dimensions(&root.world().join("datapacks"), name, files)
}

/// 加一个自带维度类型的超平坦洞穴，地表在 y = 1。
pub(crate) fn add_flat_cave(root: &Root) {
    add_pack(root, "cave", &[("rmc_test/dimension/cave.json", flat(CAVE, &["bedrock", "stone"])), ("rmc_test/dimension_type/cave.json", cave_type())]);
}

// ---------------------------------------------------------------- 世界

/// 这一局有哪些世界，主世界另放。
struct Worlds {
    overworld: Arc<Terrain>,
    others: Vec<(Identifier, Value, Arc<Terrain>)>,
}

impl Worlds {
    fn of(p: &Prepared) -> Worlds {
        Worlds { overworld: p.terrain.clone(), others: p.others.iter().map(|o| (o.id, o.json.clone(), o.terrain.clone())).collect() }
    }

    /// 全部世界的 id，照建的次序。
    fn names(&self) -> Vec<&'static str> {
        std::iter::once(OVERWORLD).chain(self.others.iter().map(|o| o.0.as_str())).collect()
    }

    /// 主世界以外的一个：原样的写法和地形。
    #[track_caller]
    fn get(&self, id: &str) -> (&Value, &Terrain) {
        let o = self.others.iter().find(|o| o.0.as_str() == id).unwrap_or_else(|| panic!("没有世界 {id}，只有 {:?}", self.names()));
        (&o.1, o.2.as_ref())
    }
}

/// 怎么打开世界。
#[derive(Default)]
pub(crate) struct With<'a> {
    jar: Option<PathBuf>,
    /// 模组 jar（目录也行）。
    mods: &'a [PathBuf],
    /// 新世界的预设；没写就是超平坦。
    preset: Option<&'a str>,
}

impl With<'_> {
    fn config(&self, root: &Root) -> Config<'_> {
        Config { dir: Some(root.world()), jar: self.jar.clone(), extra_packs: self.mods, hooks: WorldSetup::plain().hooks, debug: None }
    }

    pub(crate) fn prepare(&self, root: &Root) -> Result<Prepared, String> {
        self.prepare_seeded(root, &self.config(root), 7)
    }

    fn prepare_seeded(&self, root: &Root, cfg: &Config<'_>, seed: i64) -> Result<Prepared, String> {
        let preset = self.preset.unwrap_or("minecraft:flat").into();
        let new = Create { name: WORLD.into(), seed, mode: GameMode::Survival, allow_commands: false, difficulty: Default::default(), preset, settings: None };
        let loaded = save::open(&root.0, WORLD)?;
        session::prepare(cfg, Some(loaded), &new, WORLD)
    }

    #[track_caller]
    pub(crate) fn open(&self, root: &Root) -> Rig {
        self.open_with(root, 7, WorldSetup::plain())
    }

    #[track_caller]
    fn open_with(&self, root: &Root, seed: i64, setup: WorldSetup) -> Rig {
        let cfg = Config { hooks: setup.hooks, ..self.config(root) };
        let p = self.prepare_seeded(root, &cfg, seed).unwrap_or_else(|e| panic!("世界应打得开：{e}"));
        Rig::restore(p, cfg, setup.pools)
    }

    /// 打开看有哪些世界，不存。
    #[track_caller]
    fn look(&self, root: &Root) -> Worlds {
        let mut p = self.prepare(root).unwrap_or_else(|e| panic!("世界应打得开：{e}"));
        let worlds = Worlds::of(&p);
        p.save.take().expect("前提：这个世界读写存档").finish();
        worlds
    }

    /// 打不开的原因；打开了就失败。
    #[track_caller]
    fn refused(&self, root: &Root) -> String {
        match self.prepare(root) {
            Err(e) => e,
            Ok(p) => panic!("这个世界不该打得开，却有 {:?}", Worlds::of(&p).names()),
        }
    }

    /// 新建或者打开，存盘，关掉。返回打开时有哪些世界。
    #[track_caller]
    fn play(&self, root: &Root) -> Worlds {
        let cfg = self.config(root);
        let p = self.prepare(root).unwrap_or_else(|e| panic!("世界应打得开：{e}"));
        let worlds = Worlds::of(&p);
        let mut w = StoreEdit::new(p.terrain.clone(), 2, WorldSetup::plain().pools);
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), p.mode);
        let session::Opened { mut save, seed, name, bare, .. } = p.restore(&cfg, Place::Last, None, &mut w.store, &mut g);
        assert!(save.is_some(), "前提：这个世界读写存档");
        session::fire_load(&mut g, &mut w);
        g.set_me(Me::new("甲", 1));
        session::close(&mut save, &mut g, &mut w, Info { name: &name, seed, bare: &bare, owner: Owner::Host });
        assert!(root.world().join("world.json").is_file(), "前提：存好了");
        worlds
    }
}

/// 用 [`with_dimensions`] 的预设新建。
const MODDED: With<'static> = With { jar: None, mods: &[], preset: Some("rmc_test:preset") };

/// 自带的，加一个预设 `rmc_test:preset`：主世界是超平坦，另外带着这些维度。
fn with_dimensions(list: &[(&str, &Value)]) -> Registry {
    let id = |s| Identifier::parse(s).unwrap();
    let mut r = Registry::builtin();
    let overworld = r.preset("minecraft:flat").expect("前提：有超平坦的预设").overworld.clone();
    let dimensions = list.iter().map(|(name, v)| (id(name), (*v).clone())).collect();
    r.add_preset(WorldPreset { id: id("rmc_test:preset"), name: "测试".into(), overworld, dimensions }).unwrap();
    r
}

/// `world.json` 里记着的维度；没写是 null。
fn saved(root: &Root) -> Value {
    read_json(&root.world().join("world.json"))["dimensions"].clone()
}

/// 地形的生成器和设置就是 `dimension` 文件里写的。
#[track_caller]
fn assert_generator(t: &Terrain, written: &Value) {
    let mut settings = written["generator"].as_object().expect("前提：写了 generator").clone();
    let ty = settings.remove("type").expect("前提：写了生成器类型");
    assert_eq!(json!(t.stem().generator.as_str()), ty, "生成器类型");
    assert_eq!(t.stem().settings, Value::Object(settings), "生成器的设置");
}

/// 最低一格和总高。
fn heights(t: &Terrain) -> (i32, i32) {
    let h = t.stem().dimension.height;
    (h.min_y(), h.height())
}

/// 活着的时候，这个线程用这份登记处。
struct Registered;

impl Registered {
    fn new(r: Registry) -> Registered {
        set_for_thread(Some(Arc::new(r)));
        Registered
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        set_for_thread(None);
    }
}

/// `gone_mod:gen`：全是空气。
struct Empty(LevelHeight);

impl ChunkGenerator for Empty {
    fn column(&self, _cx: i32, _cz: i32, _open: u128) -> Option<Arc<Column>> {
        Some(Arc::new(Column::with_height(self.0)))
    }

    fn grounds(&self, _x0: i32, _z0: i32, _step: i32, n: usize) -> Option<Vec<Ground>> {
        let low = self.0.min_y() - 1;
        Some(vec![Ground { top: low, id: AIR, fill: AIR, water: low, cover: 0, sea: false }; n * n])
    }
}

fn empty(c: &GeneratorContext, _: &Registry) -> Result<Box<dyn ChunkGenerator>, String> {
    Ok(Box::new(Empty(c.dimension.height)))
}

/// 官方 jar 里的一份 JSON。
fn official(path: &str) -> Value {
    let mut zip = zip::ZipArchive::new(fs::File::open(&*JAR).expect("打不开官方 jar")).expect("官方 jar 不是有效的 zip");
    let mut text = String::new();
    zip.by_name(path).unwrap_or_else(|e| panic!("前提：官方 jar 里有 {path}：{e}")).read_to_string(&mut text).expect("读 jar 里的文件");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{path} 不是 JSON：{e}"))
}

// ---------------------------------------------------------------- 一局里有哪些世界

// level-set / 一局里有哪些世界 / 数据包加一个维度
// 看方块的那一半等能开几个世界以后再补。
#[test]
fn 数据包加一个维度() {
    let root = Root::new("set-add");
    let cave = flat(CAVE, &["bedrock", "stone"]);
    add_pack(&root, "a", &[("rmc_test/dimension/cave.json", cave.clone()), ("rmc_test/dimension_type/cave.json", cave_type())]);

    let w = With::default().look(&root);
    assert_eq!(w.names(), [OVERWORLD, CAVE]);
    let (written, t) = w.get(CAVE);
    assert_eq!(*written, cave, "写法原样留着");
    let kind = &t.stem().dimension;
    assert_eq!(kind.id.as_str(), CAVE, "维度类型");
    assert_eq!((kind.height.min_y(), kind.height.max_y()), (0, 127), "高度");
    assert!(!kind.has_skylight, "没有天空光");
    assert_generator(t, &cave);
    // 主世界照旧是预设的
    assert_eq!(heights(&w.overworld), (-64, 384), "主世界的高度");
    assert_eq!(w.overworld.stem().settings, world::flat::default_settings(), "主世界的层");
}

// level-set / 一局里有哪些世界 / 次序
#[test]
fn 次序() {
    let root = Root::new("set-order");
    let dim = flat(CAVE, &["stone"]);
    add_pack(&root, "a", &[
        ("rmc_test/dimension/b.json", dim.clone()),
        ("minecraft/dimension/the_end.json", dim.clone()),
        ("minecraft/dimension/the_nether.json", dim),
        ("rmc_test/dimension_type/cave.json", cave_type()),
    ]);
    assert_eq!(With::default().look(&root).names(), [OVERWORLD, "minecraft:the_nether", "minecraft:the_end", "rmc_test:b"]);
}

// level-set / 一局里有哪些世界 / 旧世界后来加了数据包
#[test]
fn 旧世界后来加了数据包() {
    let root = Root::new("set-later");
    assert_eq!(With::default().play(&root).names(), [OVERWORLD], "前提：没有别的维度");
    let cave = flat(CAVE, &["bedrock", "stone"]);
    add_pack(&root, "a", &[("rmc_test/dimension/cave.json", cave.clone()), ("rmc_test/dimension_type/cave.json", cave_type())]);

    let w = With::default().look(&root);
    assert_eq!(w.names(), [OVERWORLD, CAVE]);
    assert_generator(w.get(CAVE).1, &cave);
}

// level-set / 一局里有哪些世界 / 数据包拿掉了
// 改过的方块等能开几个世界以后再补。
#[test]
fn 数据包拿掉了() {
    let root = Root::new("set-removed");
    let with = With { jar: Some(JAR.clone()), ..With::default() };
    let cave = flat("minecraft:the_nether", &["bedrock", "stone"]);
    let files = [("rmc_test/dimension/cave.json", cave.clone())];
    let pack = add_pack(&root, "a", &files);
    let there = |w: &Worlds| {
        assert_eq!(w.names(), [OVERWORLD, CAVE], "数据包在，就有这个维度");
        let (written, t) = w.get(CAVE);
        assert_eq!(*written, cave, "原样的写法");
        assert_generator(t, &cave);
        let kind = &t.stem().dimension;
        // 引擎自带的维度类型里没有这样的，只能是官方 jar 里的
        assert_eq!((kind.id.as_str(), heights(t), kind.logical_height), ("minecraft:the_nether", (0, 256), 128));
        assert_eq!((kind.has_skylight, kind.has_ceiling, kind.coordinate_scale), (false, true, 8.0), "天空光、顶、坐标比例");
    };
    there(&with.play(&root));
    assert!(saved(&root).get(CAVE).is_none(), "存档不记数据包加的维度");

    fs::remove_dir_all(&pack).unwrap();
    assert_eq!(with.play(&root).names(), [OVERWORLD], "拿掉以后就没有了");
    add_pack(&root, "a", &files);
    there(&with.look(&root));
}

// level-set / 一局里有哪些世界 / 存档里的维度建不出来
#[test]
fn 存档里的维度建不出来() {
    const GONE: &str = "rmc_test:gone";
    let root = Root::new("set-gone");
    // 维度类型一直在：建不出来只能是因为生成器
    add_pack(&root, "a", &[("rmc_test/dimension_type/cave.json", cave_type())]);
    {
        // 模组还装着的时候建的
        let gone = json!({ "type": CAVE, "generator": { "type": "gone_mod:gen" } });
        let mut r = with_dimensions(&[(GONE, &gone)]);
        r.add_generator(Identifier::parse("gone_mod:gen").unwrap(), empty).unwrap();
        let _mod = Registered::new(r);
        assert_eq!(MODDED.play(&root).names(), [OVERWORLD, GONE], "前提：模组在的时候建得出来");
        assert_eq!(saved(&root)[GONE], gone, "前提：存档记着它");
    }
    assert!(!world::generator::installed().has_generator(Identifier::parse("gone_mod:gen").unwrap()), "前提：模组拿掉了");
    // 别的维度的文件现在还不写，放一个认得出来的
    let dir = root.world().join("dimensions/rmc_test/gone");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("rmc-test.txt"), b"rmc-test").unwrap();
    let before = snapshot(&dir);

    let log = world::log::Capture::start();
    let w = With::default().play(&root);
    assert_eq!(w.names(), [OVERWORLD], "没有建不出来的那个");
    let lines = log.lines();
    assert!(lines.iter().any(|l| l.contains(GONE) && l.contains("gone_mod:gen")), "日志里应有一条写着 {GONE} 和 gone_mod:gen：{lines:?}");
    assert!(dir.is_dir(), "它的存档目录还在");
    assert_untouched(&dir, &before, "打开、存档、关掉以后");
}

// level-set / 一局里有哪些世界 / 数据包里写错了
#[test]
fn 数据包里写错了() {
    let root = Root::new("set-bad");
    add_pack(&root, "a", &[("rmc_test/dimension/bad.json", flat("rmc_test:none", &["stone"]))]);
    let why = With::default().refused(&root);
    assert!(why.contains("rmc_test:bad") && why.contains("rmc_test:none"), "原因里要有维度和维度类型的 id：{why}");
}

// level-set / 一局里有哪些世界 / 数据包里写错了（超平坦层的结构）
#[test]
fn 超平坦层的结构写错了就打不开() {
    let root = Root::new("set-bad-flat-layers");
    add_flat_cave(&root);
    let with = With::default();
    assert_eq!(with.look(&root).names(), [OVERWORLD, CAVE], "前提：完整的超平坦设置能打开");

    // 只改 layers，分别写成字符串和元素不是对象的列表。
    for layers in [json!("bad"), json!(["minecraft:stone"])] {
        let mut cave = flat(CAVE, &["bedrock", "stone"]);
        cave["generator"]["settings"]["layers"] = layers;
        add_pack(&root, "cave", &[("rmc_test/dimension/cave.json", cave)]);
        let why = with.refused(&root);
        assert!(why.contains(CAVE) && why.contains("layers"), "应指出写错的维度和字段：{why}");
    }
}

// level-set / 一局里有哪些世界 / 引擎还生成不了的维度
#[test]
fn 引擎还生成不了的维度() {
    const DEEP: &str = "rmc_test:deep";
    let root = Root::new("set-deep");
    // 噪声设置确实有、也写得对，只是引擎不支持
    let settings = official("data/minecraft/worldgen/noise_settings/nether.json");
    let jar = pack_with_dimensions(&root.0, "mod", &[
        ("rmc_test/dimension/deep.json", noise(CAVE, DEEP)),
        ("rmc_test/dimension/cave.json", flat(CAVE, &["stone"])),
        ("rmc_test/dimension_type/cave.json", cave_type()),
        ("rmc_test/worldgen/noise_settings/deep.json", settings),
    ]);
    let log = world::log::Capture::start();
    let w = With { jar: Some(JAR.clone()), mods: &[jar], ..With::default() }.look(&root);
    // 同一个 jar 里建得出来的照建
    assert_eq!(w.names(), [OVERWORLD, CAVE]);
    let lines = log.lines();
    // 一次是哪个维度，一次是原因里说的噪声设置（两个同名）
    assert!(lines.iter().any(|l| l.matches(DEEP).count() >= 2), "日志里应有一条写着 {DEEP} 和原因（没有噪声设置 {DEEP}）：{lines:?}");
}

// level-set / 一局里有哪些世界 / 需求的说明：主世界建不出来，世界就打不开
#[test]
fn 主世界建不出来就打不开() {
    let root = Root::new("set-deep-overworld");
    add_pack(&root, "a", &[("minecraft/dimension/overworld.json", noise(CAVE, "rmc_test:abyss")), ("rmc_test/dimension_type/cave.json", cave_type())]);
    let why = With { jar: Some(JAR.clone()), ..With::default() }.refused(&root);
    assert!(why.contains("rmc_test:abyss"), "原因里要有不支持的噪声设置：{why}");
}

// level-set / 一局里有哪些世界 / 需求的说明：同一个 id 以数据包的为准，盖掉的不记进存档
#[test]
fn 同一个id以数据包的为准() {
    let root = Root::new("set-same-id");
    let (old, new) = (flat(CAVE, &["bedrock"]), flat(CAVE, &["bedrock", "stone", "dirt"]));
    let _mod = Registered::new(with_dimensions(&[(CAVE, &old)]));
    add_pack(&root, "a", &[("rmc_test/dimension_type/cave.json", cave_type())]);
    MODDED.play(&root);
    assert_eq!(saved(&root), json!({ CAVE: old }), "前提：存档记着旧的写法");
    add_pack(&root, "a", &[("rmc_test/dimension/cave.json", new.clone())]);

    let w = MODDED.play(&root);
    assert_eq!(w.names(), [OVERWORLD, CAVE], "只有一个，不重复");
    assert_eq!(*w.get(CAVE).0, new, "用数据包的写法");
    assert_generator(w.get(CAVE).1, &new);
    assert_eq!(saved(&root), json!({ CAVE: old }), "存档记的还是自己的写法");
}

// level-set / 一局里有哪些世界 / 需求的说明：新世界是世界预设里的；先数据包的后预设的；存档记下建好的全部维度
#[test]
fn 预设带的维度() {
    const A: &str = "rmc_test:a";
    const B: &str = "rmc_test:b";
    const Z: &str = "rmc_test:z";
    let root = Root::new("set-preset");
    let (a, b, z) = (flat(CAVE, &["stone"]), flat(CAVE, &["bedrock", "stone"]), flat(CAVE, &["dirt"]));
    // 预设里的 b 和数据包的不一样
    let own_b = flat(CAVE, &["sand"]);
    let pack = add_pack(&root, "a", &[
        ("rmc_test/dimension/b.json", b.clone()),
        ("rmc_test/dimension/z.json", z.clone()),
        ("rmc_test/dimension_type/cave.json", cave_type()),
    ]);
    {
        let _mod = Registered::new(with_dimensions(&[(A, &a), (B, &own_b)]));
        let w = MODDED.play(&root);
        assert_eq!(w.names(), [OVERWORLD, B, Z, A], "先数据包的（按名字排），后预设的");
        for (name, written) in [(A, &a), (B, &b), (Z, &z)] {
            assert_eq!(w.get(name).0, written, "{name} 的写法");
            assert_generator(w.get(name).1, written);
        }
    }
    let list = json!({ A: a, B: own_b });
    assert_eq!(saved(&root), list, "world.json 里是预设带的，写法原样；数据包加的、盖掉的和主世界都不在里面");

    // 预设没了，数据包还在：名单是存档的，再存一次也不变
    assert_eq!(With::default().play(&root).names(), [OVERWORLD, B, Z, A], "先数据包的后存档的");
    assert_eq!(saved(&root), list, "再存一次");

    // 数据包里只剩维度类型：全靠存档里的
    for f in ["b.json", "z.json"] {
        fs::remove_file(pack.join("data/rmc_test/dimension").join(f)).unwrap();
    }
    let w = With::default().look(&root);
    // 只有存档里的时候次序没有规定，这里不管
    let mut names = w.names();
    names.sort_unstable();
    assert_eq!(names, [OVERWORLD, A, B], "预设带的还在，数据包加的没有了");
    assert_generator(w.get(B).1, &own_b);
}

// level-set / design.md D4：读得出来、只是引擎建不出地形的，存档照旧记着；没有官方 jar 时也是
#[test]
fn 这次建不出来的还记着() {
    const DEEP: &str = "rmc_test:deep";
    const HELL: &str = "rmc_test:hell";
    let root = Root::new("set-kept");
    let (deep, hell) = (noise("minecraft:overworld", "rmc_test:deep"), flat("minecraft:the_nether", &["stone"]));
    let list = json!({ DEEP: deep, HELL: hell });
    {
        let _mod = Registered::new(with_dimensions(&[(DEEP, &deep), (HELL, &hell)]));
        assert_eq!(With { jar: Some(JAR.clone()), ..MODDED }.play(&root).names(), [OVERWORLD, HELL]);
    }
    assert_eq!(saved(&root), list);
    assert_eq!(With::default().play(&root).names(), [OVERWORLD], "没有官方 jar，找不到维度类型");
    assert_eq!(saved(&root), list, "没有官方 jar 时开过一次，不能就丢了");
}

// level-set / 一局里有哪些世界 / 需求的说明：先数据包的后存档的
#[test]
fn 数据包的排在存档的前面() {
    let root = Root::new("set-saved-order");
    let dim = flat(CAVE, &["stone"]);
    add_pack(&root, "a", &[("rmc_test/dimension_type/cave.json", cave_type())]);
    {
        let _mod = Registered::new(with_dimensions(&[("rmc_test:a", &dim)]));
        assert_eq!(MODDED.play(&root).names(), [OVERWORLD, "rmc_test:a"], "前提：存档里有 a");
    }
    add_pack(&root, "b", &[("rmc_test/dimension/z.json", dim)]);
    assert_eq!(With::default().look(&root).names(), [OVERWORLD, "rmc_test:z", "rmc_test:a"]);
}

// level-set / 一局里有哪些世界 / 需求的说明：维度类型在模组 jar 里找，也可以直接写内容
#[test]
fn 维度类型写在哪() {
    let root = Root::new("set-types");
    let jar = pack_with_dimensions(&root.0, "mod", &[("rmc_test_mod/dimension_type/low.json", cave_type())]);
    let mut inline = cave_type();
    (inline["min_y"], inline["height"], inline["logical_height"]) = (json!(-32), json!(96), json!(64));
    let inline = flat(inline, &["stone"]);
    add_pack(&root, "a", &[("rmc_test/dimension/by_id.json", flat("rmc_test_mod:low", &["stone"])), ("rmc_test/dimension/inline.json", inline.clone())]);

    let w = With { mods: &[jar], ..With::default() }.look(&root);
    assert_eq!(w.names(), [OVERWORLD, "rmc_test:by_id", "rmc_test:inline"]);
    let t = w.get("rmc_test:by_id").1;
    assert_eq!((t.stem().dimension.id.as_str(), heights(t), t.stem().dimension.has_skylight), ("rmc_test_mod:low", (0, 128), false), "模组 jar 里的");
    let (written, t) = w.get("rmc_test:inline");
    assert_eq!((heights(t), t.stem().dimension.logical_height, t.stem().dimension.has_skylight), ((-32, 96), 64, false), "直接写的");
    assert_eq!(*written, inline, "直接写的内容原样留着");
}

// level-set / design.md D4 / S4：优先数据包的维度类型读不出来时拒绝打开
#[test]
fn 优先的维度类型太大时不能退回旧定义() {
    const TYPE: &str = "rmc_test:shared";
    const FILE: &str = "rmc_test/dimension_type/shared.json";
    let root = Root::new("set-unreadable-type-override");
    let with = With::default();
    add_pack(&root, "a_base", &[("rmc_test/dimension/cave.json", flat(TYPE, &["stone"])), (FILE, cave_type())]);
    assert_eq!(heights(with.look(&root).get(CAVE).1), (0, 128), "前提：低优先级的类型可用");

    let mut higher = cave_type();
    (higher["height"], higher["logical_height"]) = (json!(256), json!(256));
    let pack = add_pack(&root, "z_override", &[(FILE, higher.clone())]);
    assert_eq!(heights(with.look(&root).get(CAVE).1), (0, 256), "前提：两个包都启用时采用高优先级的类型");

    // 只补 JSON 空白，让同一份定义超过单个条目的读取上限。
    let mut padded = serde_json::to_vec(&higher).unwrap();
    let limit = modjar::pack::MAX_FILE as usize;
    assert!(padded.len() <= limit);
    padded.resize(limit + 1, b' ');
    fs::write(pack.join("data").join(FILE), padded).unwrap();
    let why = with.refused(&root);
    assert!(why.contains(CAVE) && (why.contains(TYPE) || why.contains(FILE)), "应指出受影响的维度和读不出的类型：{why}");
}

// level-set / 一局里有哪些世界 / 盖掉主世界的数据包拿掉了
#[test]
fn 盖掉主世界的数据包拿掉了() {
    let root = Root::new("set-overworld");
    let own = flat(CAVE, &["bedrock", "stone"]);
    let files = [("minecraft/dimension/overworld.json", own.clone()), ("rmc_test/dimension_type/cave.json", cave_type())];
    let pack = add_pack(&root, "a", &files);
    let overridden = |w: Worlds, when: &str| {
        assert_eq!(w.names(), [OVERWORLD], "{when}：主世界不在别的世界里再来一份");
        assert_generator(&w.overworld, &own);
        let kind = &w.overworld.stem().dimension;
        assert_eq!((kind.id.as_str(), heights(&w.overworld), kind.has_skylight), (CAVE, (0, 128), false), "{when}：维度类型整个照数据包的");
    };
    let preset = |w: Worlds, when: &str| {
        let installed = world::generator::installed();
        let own = &installed.preset("minecraft:flat").unwrap().overworld;
        assert_eq!((w.overworld.stem().generator, &w.overworld.stem().settings), (own.generator, &own.settings), "{when}：回到预设的");
        assert_eq!((heights(&w.overworld), w.overworld.stem().dimension.has_skylight), ((-64, 384), true), "{when}");
    };
    overridden(With::default().play(&root), "新世界");
    assert!(saved(&root).get(OVERWORLD).is_none(), "world.json 的 dimensions 里不写主世界");
    fs::remove_dir_all(&pack).unwrap();
    preset(With::default().play(&root), "拿掉以后");
    // 没有数据包时存过的旧世界，后来放进数据包
    add_pack(&root, "a", &files);
    overridden(With::default().play(&root), "旧世界");
    fs::remove_dir_all(&pack).unwrap();
    preset(With::default().look(&root), "又拿掉以后");
}

// level-set / design.md D4：没有数据包盖掉主世界时，存档里主世界记着的高度优先
#[test]
fn 旧世界的主世界高度不变() {
    let root = Root::new("set-overworld-old");
    assert_eq!(heights(&With::default().play(&root).overworld), (-64, 384), "前提：建的时候是 -64 到 319");
    // 只换了维度类型，没有写 dimension/overworld.json
    add_pack(&root, "a", &[("minecraft/dimension_type/overworld.json", cave_type())]);
    assert_eq!(heights(&With::default().look(&root).overworld), (-64, 384), "高度还是存档里记着的");
}

// level-set / design.md D4：自己选了层的超平坦，被 0 到 2047 的数据包盖过一次，层还在
#[test]
fn 盖掉过的超平坦层还在() {
    let root = Root::new("set-overworld-tall");
    let own = flat("rmc:tall", &["bedrock", "sand"]);
    let pack = add_pack(&root, "a", &[("minecraft/dimension/overworld.json", own.clone())]);
    assert_generator(&With::default().play(&root).overworld, &own);
    assert_generator(&With::default().play(&root).overworld, &own);
    fs::remove_dir_all(&pack).unwrap();
    let w = With::default().look(&root);
    assert_eq!(w.overworld.stem().settings, world::generator::installed().preset("minecraft:flat").unwrap().overworld.settings);
}

// level-set / design.md D4：引擎不支持的噪声设置不能悄悄换成主世界的，缺必填字段的算写错
#[test]
fn 噪声设置不对的维度() {
    let ok = noise("minecraft:overworld", "minecraft:overworld");
    let edit = |f: &dyn Fn(&mut serde_json::Map<String, Value>)| {
        let mut v = ok.clone();
        f(v["generator"].as_object_mut().unwrap());
        v
    };
    let with = With { jar: Some(JAR.clone()), ..With::default() };
    for (n, dim) in [ok.clone(), edit(&|g| drop(g.insert("settings".into(), json!({ "sea_level": 0 }))))].into_iter().enumerate() {
        let root = Root::new(&format!("set-noise-{n}"));
        add_pack(&root, "a", &[("rmc_test/dimension/deep.json", dim)]);
        let log = world::log::Capture::start();
        assert_eq!(with.look(&root).names(), [OVERWORLD], "第 {n} 个");
        assert!(log.has("rmc_test:deep"), "第 {n} 个：{:?}", log.lines());
    }
    let mut bad = vec![("settings", edit(&|g| drop(g.remove("settings")))), ("biome_source", edit(&|g| drop(g.remove("biome_source"))))];
    bad.push(("layers", json!({ "type": "rmc:tall", "generator": { "type": "minecraft:flat" } })));
    for (field, dim) in bad {
        let root = Root::new(&format!("set-missing-{field}"));
        add_pack(&root, "a", &[("rmc_test/dimension/deep.json", dim)]);
        let e = with.refused(&root);
        assert!(e.contains("rmc_test:deep") && e.contains(field), "{e}");
    }

    // F5：字段存在但类型不对，也应在读维度声明时拒绝。
    for field in ["biome_source", "settings"] {
        let root = Root::new(&format!("set-null-noise-{field}"));
        let mut dim = ok.clone();
        dim["generator"][field] = Value::Null;
        add_pack(&root, "a", &[("rmc_test/dimension/deep.json", dim)]);
        let why = with.refused(&root);
        assert!(why.contains("rmc_test:deep") && why.contains(field), "应指出写错的维度和字段：{why}");
    }
}

// level-set / design.md D4 / F6：生物群系来源缺必填字段时拒绝打开
#[test]
fn 生物群系来源缺字段就打不开() {
    const DEEP: &str = "rmc_test:biome_source";
    const FILE: &str = "rmc_test/dimension/biome_source.json";
    let with = With { jar: Some(JAR.clone()), ..With::default() };
    for (field, source) in [
        ("biome", json!({ "type": "minecraft:fixed", "biome": "minecraft:plains" })),
        ("preset", json!({ "type": "minecraft:multi_noise", "preset": "minecraft:nether" })),
    ] {
        let root = Root::new(&format!("set-biome-source-{field}"));
        let mut dim = noise(OVERWORLD, OVERWORLD);
        dim["generator"]["biome_source"] = source;
        add_pack(&root, "a", &[(FILE, dim.clone())]);
        {
            // 来源写得对时，只跳过引擎还不支持的维度。
            let log = world::log::Capture::start();
            assert_eq!(with.look(&root).names(), [OVERWORLD]);
            let lines = log.lines();
            let source_type = dim["generator"]["biome_source"]["type"].as_str().unwrap();
            assert!(lines.iter().any(|line| line.contains(DEEP) && line.contains(source_type)), "应警告并跳过 {source_type}：{lines:?}");
        }

        // 保留生成器和噪声设置，只去掉来源自己的必填字段。
        assert!(dim["generator"]["biome_source"].as_object_mut().unwrap().remove(field).is_some());
        add_pack(&root, "a", &[(FILE, dim)]);
        let why = with.refused(&root);
        assert!(why.contains(DEEP) && why.contains("biome_source"), "去掉 {field} 后应指出写错的维度和字段：{why}");
    }
}

// level-set / design.md D4：带条件的维度文件跳过，存档里同一个 id 的接着用
#[test]
fn 带条件的维度文件() {
    let root = Root::new("set-conditions");
    let mut dim = flat("absent_mod:none", &["stone"]);
    dim["neoforge:conditions"] = json!([{ "type": "neoforge:mod_loaded", "modid": "absent_mod" }]);
    add_pack(&root, "a", &[("rmc_test/dimension/cave.json", dim), ("rmc_test/dimension_type/cave.json", cave_type())]);
    let log = world::log::Capture::start();
    assert_eq!(With::default().look(&root).names(), [OVERWORLD]);
    assert!(log.lines().iter().any(|l| l.contains(CAVE) && l.contains("neoforge:conditions")), "{:?}", log.lines());
    let own = flat(CAVE, &["sand"]);
    let _mod = Registered::new(with_dimensions(&[(CAVE, &own)]));
    let root = Root::new("set-conditions-preset");
    let mut off = flat(CAVE, &["stone"]);
    off["neoforge:conditions"] = json!([{ "type": "neoforge:false" }]);
    add_pack(&root, "a", &[("rmc_test/dimension/cave.json", off), ("rmc_test/dimension_type/cave.json", cave_type())]);
    assert_generator(MODDED.look(&root).get(CAVE).1, &own);
}

// ---------------------------------------------------------------- 打开后的世界

// level-set / 一局里有哪些世界 / 数据包加一个维度（加载方块）
#[test]
fn 数据包维度的方块() {
    let root = Root::new("set-cave-blocks");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    assert_eq!(r.g.lv.dimension.as_str(), OVERWORLD);
    assert_eq!(r.g.other_levels(), [Identifier::parse(CAVE).unwrap()]);
    r.in_level(CAVE, |g, w| {
        let h = g.lv.kind.height;
        assert_eq!((h.min_y(), h.max_y(), g.lv.kind.has_skylight), (0, 127, false));
        g.lv.forceloads.insert((0, 0));
        load_origin(g, w);
        assert_eq!([0, 1, 2].map(|y| w.block(0, y, 0)), [world::id_of("bedrock").unwrap(), world::STONE, AIR]);
    });
    r.close();
}

// level-set / 一局里有哪些世界 / 数据包拿掉了（存档目录和改过的方块）
#[test]
fn 数据包放回来还有改过的方块() {
    let root = Root::new("set-cave-return");
    let with = With { jar: Some(JAR.clone()), ..With::default() };
    let files = [("rmc_test/dimension/cave.json", flat("minecraft:the_nether", &["bedrock", "stone"]))];
    let pack = add_pack(&root, "cave", &files);
    let at = IVec3::new(3, 1, 4);
    let gold = world::id_of("gold_block").unwrap();
    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        assert_eq!(g.lv.kind.id.as_str(), "minecraft:the_nether");
        load_origin(g, w);
        assert_eq!(w.block(at.x, at.y, at.z), world::STONE, "前提：数据包生成了石头");
        assert!(w.store.set_blocks(&[(at.to_array(), gold)]), "前提：石头换成了金块");
    });
    r.close();
    let dir = root.world().join("dimensions/rmc_test/cave");
    assert!(dir.join("region/r.0.0.bin").is_file(), "前提：洞穴的改动存进了区域文件");
    let before = snapshot(&dir);

    fs::remove_dir_all(&pack).unwrap();
    let r = with.open(&root);
    assert!(r.g.other_levels().is_empty(), "没有数据包时没有洞穴世界");
    r.close();
    assert!(dir.is_dir(), "不开洞穴也应留着它的存档目录");
    assert_untouched(&dir, &before, "没有数据包时打开和存档");

    add_pack(&root, "cave", &files);
    let mut r = with.open(&root);
    r.in_level(CAVE, |g, w| {
        load_origin(g, w);
        assert_eq!(w.block(at.x, at.y, at.z), gold, "数据包放回后读到了原来的改动");
    });
    r.close();
}

/// 噪声维度用普通主世界的群系来源，和普通预设对照。
fn add_hills(root: &Root) {
    let mut hills = noise(OVERWORLD, OVERWORLD);
    hills["generator"]["biome_source"] = json!({"type": "minecraft:multi_noise", "preset": OVERWORLD});
    add_pack(root, "hills", &[("rmc_test/dimension/hills.json", hills)]);
}

// level-set / 每个世界各用各的地形设置 / 两个世界的地形
#[test]
fn 两个世界的地形() {
    const SEED: i64 = 12345;
    let root = Root::new("set-terrain");
    let reference = Root::new("set-terrain-normal");
    add_hills(&root);
    let with = With { jar: Some(JAR.clone()), ..With::default() };
    let mut r = with.open_with(&root, SEED, WorldSetup::plain());
    let normal = With { preset: Some("minecraft:normal"), ..with };
    let mut plain = normal.open_with(&reference, SEED, WorldSetup::plain());
    r.in_level(OVERWORLD, |g, w| {
        load_origin(g, w);
        let layers = ["bedrock", "dirt", "dirt", "grass_block"].map(|name| world::id_of(name).unwrap());
        for x in 0..16 {
            for z in 0..16 {
                assert_eq!([-64, -63, -62, -61].map(|y| w.block(x, y, z)), layers, "主世界 ({x}, {z}) 的超平坦地层");
                for y in -60..=319 {
                    assert_eq!(w.block(x, y, z), AIR, "主世界 ({x}, {y}, {z}) 应是空气");
                }
            }
        }
    });
    plain.in_level(OVERWORLD, |g, w| load_origin(g, w));
    r.in_level(HILLS, |g, w| {
        load_origin(g, w);
        plain.in_level(OVERWORLD, |g_ref, w_ref| {
            let h = g.lv.kind.height;
            assert_eq!((h.min_y(), h.max_y()), (g_ref.lv.kind.height.min_y(), g_ref.lv.kind.height.max_y()));
            for y in h.min_y()..=h.max_y() {
                for x in 0..16 {
                    for z in 0..16 {
                        assert_eq!(w.block(x, y, z), w_ref.block(x, y, z), "同一种子的噪声地形在 ({x}, {y}, {z}) 不同");
                    }
                }
            }
        });
    });
    r.close();
    plain.close();
}

// level-set / 是不是超平坦看主世界 / 主世界是超平坦
#[test]
fn 主世界是超平坦() {
    let root = Root::new("set-flat-flag");
    add_hills(&root);
    let mut r = With { jar: Some(JAR.clone()), ..With::default() }.open(&root);
    for name in [OVERWORLD, HILLS] {
        r.in_level(name, |g, _| assert!(g.lv.flat, "{name} 的 flat 应随主世界"));
    }
    r.close();
}

// level-set / 没人的世界停下来 / 停下和接着走
#[test]
fn 洞穴重新强制加载的当刻掉落物接着走() {
    let root = Root::new("set-reactivate-drop");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    let id = r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)));
        load_origin(g, w);
        let cobble = Stack::named("cobblestone", 5).expect("前提：有圆石这种物品");
        g.drops.spawn_item(DVec3::new(8.5, 2.0, 8.5), DVec3::ZERO, cobble, 10);
        g.drops.list.last().unwrap().id
    });
    let age = |g: &Game| {
        g.drops.list.iter().find(|drop| drop.id == id).expect("洞穴里应还有那叠圆石").age
    };
    let tick = |r: &mut Rig| r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));

    tick(&mut r);
    let before = r.in_level(CAVE, |g, _| age(g));
    assert_eq!(before, 1, "前提：强制加载时圆石的 age 加了 1");
    r.in_level(CAVE, |g, _| assert!(g.lv.forceloads.remove(&(0, 0))));
    for _ in 0..400 {
        tick(&mut r);
    }
    let stopped = r.in_level(CAVE, |g, w| {
        assert!(!w.column_loaded(0, 0), "前提：撤票后洞穴原点已卸载");
        age(g)
    });
    assert!(stopped >= before && stopped - before <= 300, "撤票后 age 从 {before} 变成了 {stopped}");

    // 只恢复强制加载票，让游戏刻自己加载这一列。
    r.in_level(CAVE, |g, _| assert!(g.lv.forceloads.insert((0, 0))));
    for _ in 0..10 {
        tick(&mut r);
    }
    assert_eq!(r.in_level(CAVE, |g, _| age(g)), stopped + 10, "恢复强制加载的当刻起，圆石每刻 age 加 1");
    r.close();
}

#[test]
fn 洞穴里只有方块光没有天空光() {
    let root = Root::new("set-cave-light");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    r.in_level(CAVE, |g, w| {
        assert!(!g.lv.kind.has_skylight);
        assert_eq!(w.lights().light_at(2, 10, 2), (0, 0));
        assert!(g.lv.forceloads.insert((0, 0)));
        g.prepare_beside(w);
        assert!(w.store.set_block(2, 5, 2, world::id_of("lava").unwrap()));
        g.prepare_beside(w);
        assert_eq!(w.lights().light_at(3, 5, 2), (0, 14));
        assert_eq!(w.lights().light_at(3, 120, 2), (0, 0));
        // 客户端上传的是原始列，不经过 light_at。
        let col = w.lights().column(0, 0).unwrap();
        assert_eq!(col.get(3, 5, 2) & 0xff, 14);
        assert_eq!(col.get(3, 120, 2) & 0xff, 0);
    });
    r.close();
}

// level-set / 没人的世界停下来 / F2、S2：未加载列的岩浆不能烧掉掉落物
#[test]
fn 洞穴未加载列里的钻石不会被岩浆烧掉() {
    const LOADED: IVec3 = IVec3::new(0, 2, 0);
    const UNLOADED: IVec3 = IVec3::new(32, 2, 0);
    static STEP: AtomicUsize = AtomicUsize::new(0);
    static MOD: ModDef = ModDef {
        id: "rmc_test_cave_drop_lava",
        deps: &[],
        init: |r| {
            let cave = Identifier::parse(CAVE).unwrap();
            let lava = world::id_of("lava").expect("前提：有岩浆方块");
            r.on_level_tick(move |ev| {
                if ev.dimension() != cave {
                    return;
                }
                let block = match STEP.fetch_add(1, Ordering::Relaxed) {
                    1 => lava,
                    2 => AIR,
                    _ => return,
                };
                for at in [LOADED, UNLOADED] {
                    ev.edits.set(at, block);
                }
            });
        },
    };
    let root = Root::new("set-unloaded-drop-lava");
    add_flat_cave(&root);
    let hooks = Arc::new(build(&[&MOD], &Env::default()).unwrap());
    let mut r = With::default().open_with(&root, 7, WorldSetup { hooks, ..WorldSetup::plain() });
    let tick = |r: &mut Rig| r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    let lava = world::id_of("lava").unwrap();
    let diamond = Stack::named("diamond", 1).expect("前提：有钻石物品");
    let pos = |p: IVec3| p.as_dvec3() + DVec3::splat(0.5);
    r.in_level(CAVE, |g, _| {
        assert!(g.lv.forceloads.insert((0, 0)));
        assert!(g.lv.forceloads.insert((2, 0)));
    });
    tick(&mut r);
    let [loaded_id, unloaded_id] = r.in_level(CAVE, |g, w| {
        let ids = [LOADED, UNLOADED].map(|p| {
            assert!(w.column_loaded(p.x, p.z), "前提：两列最初都已加载");
            assert_eq!(w.block(p.x, p.y, p.z), AIR);
            g.drops.spawn_item(pos(p), DVec3::ZERO, diamond.clone(), 0);
            g.drops.list.last().unwrap().id
        });
        assert!(g.lv.forceloads.remove(&(2, 0)));
        ids
    });

    // 处理器在刻末写岩浆，下一刻先判定烧毁，再由处理器清除岩浆。
    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(w.column_loaded(LOADED.x, LOADED.z));
        assert!(!w.column_loaded(UNLOADED.x, UNLOADED.z), "前提：远列已撤票卸载");
        for p in [LOADED, UNLOADED] {
            assert_eq!(w.block(p.x, p.y, p.z), lava, "前提：处理器已写入岩浆");
        }
        for (id, at) in [(loaded_id, LOADED), (unloaded_id, UNLOADED)] {
            let drop = g.drops.list.iter().find(|d| d.id == id).expect("前提：伤害判定前钻石还在");
            assert_eq!(drop.pos.floor().as_ivec3(), at, "前提：这一刻钻石和岩浆在同一格");
        }
    });
    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(!g.drops.list.iter().any(|d| d.id == loaded_id), "已加载列里的钻石应被岩浆烧掉");
        assert!(!w.column_loaded(UNLOADED.x, UNLOADED.z));
        assert_eq!(w.block(UNLOADED.x, UNLOADED.y, UNLOADED.z), AIR, "恢复加载前岩浆已清除");
        assert!(g.lv.forceloads.insert((2, 0)));
    });
    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(w.column_loaded(UNLOADED.x, UNLOADED.z));
        assert_eq!(w.block(UNLOADED.x, UNLOADED.y, UNLOADED.z), AIR);
        let drop = g.drops.list.iter().find(|d| d.id == unloaded_id).expect("远列重新加载后应还有原来的钻石");
        assert_eq!((&drop.stack, drop.age, drop.picked), (&diamond, 1, None));
    });
    r.close();
}

// level-set / 没人的世界停下来 / F5、S5：漏斗不能吸相邻未加载列里的掉落物
#[test]
fn 洞穴漏斗只能吸已加载列里的掉落物() {
    const EDGE: IVec3 = IVec3::new(15, 5, 8);
    const CONTROL: IVec3 = IVec3::new(15, 5, 12);
    const ACROSS: DVec3 = DVec3::new(16.0625, 6.0, 8.5);

    let root = Root::new("set-unloaded-drop-hopper");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    let tick = |r: &mut Rig| r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    let hopper = world::id_of("minecraft:hopper[facing=down,enabled=true]").expect("前提：有启用的漏斗");
    let diamond = Stack::named("diamond", 3).expect("前提：有钻石物品");
    let cobble = Stack::named("cobblestone", 2).expect("前提：有圆石物品");
    let contents = |g: &Game, at| {
        g.lv.entities.get(&at).expect("漏斗应有方块实体").items.iter().flatten().cloned().collect::<Vec<_>>()
    };

    let [across_id, control_id] = r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)));
        assert!(g.lv.forceloads.insert((1, 0)));
        g.prepare_beside(w);
        assert!(w.column_loaded(15, 8) && w.column_loaded(16, 8), "前提：两列最初都已加载");
        for at in [EDGE, CONTROL] {
            assert!(w.store.set_block(at.x, at.y, at.z, hopper));
            g.lv.restore(at, sim::level::kind(hopper), sim::level::BlockEntity { items: vec![None; 5], ..Default::default() });
        }
        // 钻石中心在邻列，但宽 0.25 的碰撞箱伸进漏斗上方。先放钻石，再放同列对照的圆石。
        let ids = [(ACROSS, &diamond), (DVec3::new(15.9375, 6.0, 12.5), &cobble)].map(|(pos, stack)| {
            g.drops.spawn_item(pos, DVec3::ZERO, stack.clone(), 0);
            g.drops.list.last().unwrap().id
        });
        assert!(g.lv.forceloads.remove(&(1, 0)));
        ids
    });

    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(w.column_loaded(15, 8) && !w.column_loaded(16, 8), "前提：漏斗列仍加载，钻石所在列已卸载");
        assert_eq!(contents(g, CONTROL).as_slice(), std::slice::from_ref(&cobble), "对照漏斗应吸到同列的圆石");
        assert!(!g.drops.list.iter().any(|d| d.id == control_id), "圆石应从掉落物列表移除");
        assert!(contents(g, EDGE).is_empty(), "边界漏斗不能吸未加载列里的钻石");
        let drop = g.drops.list.iter().find(|d| d.id == across_id).expect("未加载列里应保留原来的钻石");
        assert_eq!((drop.pos, &drop.stack, drop.age, drop.picked), (ACROSS, &diamond, 0, None));
        assert!(g.lv.forceloads.insert((1, 0)));
    });

    // 只恢复邻列的票，原来的钻石在重新加载的当刻就能被吸走。
    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(w.column_loaded(16, 8), "前提：邻列已重新加载");
        assert_eq!(contents(g, EDGE).as_slice(), std::slice::from_ref(&diamond), "边界漏斗应吸到原来整叠钻石");
        assert!(!g.drops.list.iter().any(|d| d.id == across_id), "钻石应从掉落物列表移除");
        assert_eq!(contents(g, CONTROL).as_slice(), std::slice::from_ref(&cobble), "对照漏斗里的圆石仍在");
    });
    r.close();
}

// level-set / 没人的世界停下来 / S2：强制加载列里的生物不能捡相邻未加载列的物品
#[test]
fn 洞穴生物只能捡已加载列里的面包() {
    use sim::mob::types::{self, AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};

    // 只注册会捡面包的测试生物，走游戏自己的掉落物快照和生物拾取流程。
    static MOD: ModDef = ModDef {
        id: "rmc_test_cave_pickup",
        deps: &[],
        init: |r| {
            let class = EntityClass::animal().picks_up(|_, stack| stack.name() == "bread", |_, stack| stack.count);
            let key = r.entity_type("collector", EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.6, 1.8));
            r.entity_attributes(key, AttributeSupplier::animal());
        },
    };
    let built = sim::hooks::build_all(&[&MOD], &Env::default()).unwrap();
    types::install(built.entities).unwrap();
    let kind = Kind::named("rmc_test_cave_pickup:collector").expect("前提：会捡面包的生物已登记");
    let root = Root::new("set-unloaded-drop-pickup");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    let tick = |r: &mut Rig| r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    let bread = Stack::named("bread", 1).expect("前提：有面包物品");
    let [near, across] = r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)));
        g.prepare_beside(w);
        assert!(w.column_loaded(15, 0));
        assert!(!w.column_loaded(16, 0));
        let mob = g.mobs.spawn(kind, DVec3::new(15.5, 2.0, 0.5), false, false);
        g.mobs.get_mut(mob).unwrap().set(sim::mob::flag::NO_AI, true);
        [15.25, 16.25].map(|x| {
            g.drops.spawn_item(DVec3::new(x, 2.0, 0.5), DVec3::ZERO, bread.clone(), 0);
            g.drops.list.last().unwrap().id
        })
    });

    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(!w.column_loaded(16, 0));
        assert!(!g.drops.list.iter().any(|d| d.id == near), "前提：生物这一刻确实捡走了同列的面包");
        let drop = g.drops.list.iter().find(|d| d.id == across).expect("相邻未加载列的面包应还在");
        assert_eq!((&drop.stack, drop.age, drop.picked), (&bread, 0, None));
        assert!(g.lv.forceloads.insert((1, 0)));
    });
    tick(&mut r);
    r.in_level(CAVE, |g, w| {
        assert!(w.column_loaded(16, 0));
        assert!(!g.drops.list.iter().any(|d| d.id == across), "相邻列加载后，生物应能捡走同一份面包");
    });
    r.close();
}

// level-set / 世界事件每个世界一次 / 开和关
#[test]
fn 开和关() {
    static SEEN: Mutex<Vec<(&str, Identifier)>> = Mutex::new(Vec::new());
    static MOD: ModDef = ModDef {
        id: "rmc_test_level_lifecycle",
        deps: &[],
        init: |r| {
            r.on::<LevelLoad>(Prio::Normal, |_, cx| SEEN.lock().unwrap().push(("加载", cx.dimension())));
            r.on::<LevelSave>(Prio::Normal, |_, cx| SEEN.lock().unwrap().push(("保存", cx.dimension())));
            r.on::<LevelUnload>(Prio::Normal, |_, cx| SEEN.lock().unwrap().push(("卸载", cx.dimension())));
        },
    };
    let root = Root::new("set-lifecycle");
    add_flat_cave(&root);
    let hooks = Arc::new(build(&[&MOD], &Env::default()).unwrap());
    let mut r = With::default().open_with(&root, 7, WorldSetup { hooks, ..WorldSetup::plain() });
    let [main, cave] = [OVERWORLD, CAVE].map(|name| Identifier::parse(name).unwrap());
    let loaded = [("加载", main), ("加载", cave)];
    let saved = [("保存", main), ("保存", cave)];
    assert_eq!(SEEN.lock().unwrap().as_slice(), loaded);
    r.save();
    assert_eq!(SEEN.lock().unwrap().as_slice(), [loaded, saved].concat(), "显式存档每个世界一次");
    r.close();
    assert_eq!(SEEN.lock().unwrap().as_slice(), [loaded, saved, saved, [("卸载", main), ("卸载", cave)]].concat(), "关世界时先最后保存，再依次卸载");
}

// level-set / 世界事件每个世界一次 / 处理器改方块
#[test]
fn 洞穴第一刻写入未加载的方块能存下来() {
    const AT: IVec3 = IVec3::new(0, 5, 0);
    static WROTE: AtomicBool = AtomicBool::new(false);
    static MOD: ModDef = ModDef {
        id: "rmc_test_first_cave_tick",
        deps: &[],
        init: |r| {
            let cave = Identifier::parse(CAVE).unwrap();
            r.on_level_tick(move |ev| {
                if ev.dimension() == cave && !WROTE.swap(true, Ordering::Relaxed) {
                    ev.edits.set(AT, world::id_of("gold_block").unwrap());
                }
            });
        },
    };
    let root = Root::new("set-first-cave-tick");
    add_flat_cave(&root);
    let hooks = Arc::new(build(&[&MOD], &Env::default()).unwrap());
    let with = With::default();
    let mut r = with.open_with(&root, 7, WorldSetup { hooks, ..WorldSetup::plain() });
    r.in_level(CAVE, |g, w| {
        assert!(g.lv.forced_columns().is_empty(), "前提：洞穴没有强制加载票");
        assert!(!w.column_loaded(AT.x, AT.z), "前提：洞穴原点还没加载");
    });
    r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    assert!(WROTE.load(Ordering::Relaxed), "洞穴第一刻应触发处理器");
    r.close();

    // 不装处理器重新打开，直接读仓库从存档恢复的方块改动。
    let mut r = with.open(&root);
    let gold = world::id_of("gold_block").unwrap();
    assert_eq!(r.in_level(CAVE, |_, w| block_at(w.store.edits(), AT)), Some(gold), "洞穴第一刻写的金块应存下来");
    assert_eq!(r.in_level(OVERWORLD, |_, w| block_at(w.store.edits(), AT)), None, "主世界的同一位置应没有改动");
    r.close();
}

// level-set / 世界事件每个世界一次 / 处理器改方块（跨刻读、替换和清除）
#[test]
fn 洞穴未加载的方块能跨刻替换和清除() {
    const AT: IVec3 = IVec3::new(0, 5, 0);
    static STEP: AtomicUsize = AtomicUsize::new(0);
    static MOD: ModDef = ModDef {
        id: "rmc_test_deferred_cave_edits",
        deps: &[],
        init: |r| {
            let cave = Identifier::parse(CAVE).unwrap();
            let gold = world::id_of("gold_block").unwrap();
            let iron = world::id_of("iron_block").unwrap();
            r.on_level_tick(move |ev| {
                if ev.dimension() != cave {
                    return;
                }
                match STEP.fetch_add(1, Ordering::Relaxed) {
                    0 => {
                        assert_eq!(ev.edits.get(AT), AIR, "前提：洞穴这一格原本是空气");
                        ev.edits.set(AT, gold);
                    }
                    1 => {
                        assert_eq!(ev.edits.get(AT), gold, "第二刻应读到上一刻写的金块");
                        ev.edits.set(AT, iron);
                    }
                    2 => {
                        assert_eq!(ev.edits.get(AT), iron, "第三刻应读到上一刻换上的铁块");
                        ev.edits.set(AT, AIR);
                    }
                    _ => unreachable!("只推进三刻"),
                }
            });
        },
    };
    let root = Root::new("set-deferred-cave-edits");
    add_flat_cave(&root);
    let hooks = Arc::new(build(&[&MOD], &Env::default()).unwrap());
    let mut r = With::default().open_with(&root, 7, WorldSetup { hooks, ..WorldSetup::plain() });
    r.in_level(CAVE, |g, w| {
        assert!(g.lv.forced_columns().is_empty(), "前提：洞穴没有强制加载票");
        assert!(!w.column_loaded(AT.x, AT.z), "前提：洞穴原点还没加载");
    });
    for step in 1..=3 {
        r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
        assert_eq!(STEP.load(Ordering::Relaxed), step, "每刻应触发一次洞穴处理器");
        r.in_level(CAVE, |_, w| assert!(!w.column_loaded(AT.x, AT.z), "处理器读写时不应加载这一列"));
    }
    r.in_level(CAVE, |g, w| {
        load_origin(g, w);
        assert_eq!(w.block(AT.x, AT.y, AT.z), AIR, "加载后不应出现已经清掉的方块");
    });
    r.close();
}

// level-set / 没人的世界停下来 / S2：水不能覆盖相邻未加载列的原生石头
#[test]
fn 洞穴水流不覆盖相邻未加载列的石头() {
    const SOURCE: IVec3 = IVec3::new(15, 1, 8);
    const ACROSS: IVec3 = IVec3::new(16, 1, 8);
    const OPEN: IVec3 = IVec3::new(14, 1, 8);
    let water = world::id_of("minecraft:water[level=0]").expect("前提：有水源");
    let flowing = world::id_of("minecraft:water[level=1]").expect("前提：有流动的水");
    let with = With::default();

    for (tag, adjacent_loaded) in [("set-fluid-loaded-stone", true), ("set-fluid-unloaded-stone", false)] {
        let root = Root::new(tag);
        add_flat_cave(&root);
        let mut r = with.open(&root);
        let delay = r.in_level(CAVE, |g, w| {
            assert!(g.lv.forceloads.insert((0, 0)));
            if adjacent_loaded {
                assert!(g.lv.forceloads.insert((1, 0)));
            }
            g.prepare_beside(w);
            assert!(w.column_loaded(SOURCE.x, SOURCE.z));
            assert_eq!(w.column_loaded(ACROSS.x, ACROSS.z), adjacent_loaded);
            assert_eq!(w.block(SOURCE.x, SOURCE.y, SOURCE.z), world::STONE);
            assert_eq!(block_at(w.store.edits(), ACROSS), None, "前提：邻列这格是原生地形");
            if adjacent_loaded {
                assert_eq!(w.block(ACROSS.x, ACROSS.y, ACROSS.z), world::STONE);
            }

            // 同列挖一个坑作为水流对照。即使未加载列被误认为是坑，水也会往同列流。
            game::access::edit(w, &mut g.lv, |e| {
                e.set(OPEN, AIR);
                e.set(OPEN - IVec3::Y, AIR);
                e.set(SOURCE, water);
            });
            g.lv.waiting().into_iter().find(|&(_, _, pos, fluid, _)| pos == SOURCE && fluid)
                .expect("放入水源应排计划刻").0
        });

        for _ in 0..delay {
            r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
        }
        r.in_level(CAVE, |_, w| {
            assert_eq!(w.column_loaded(ACROSS.x, ACROSS.z), adjacent_loaded, "邻列保存前应保持原加载状态");
            assert_eq!(w.block(OPEN.x, OPEN.y, OPEN.z), flowing, "同列的坑应已流进水");
            if adjacent_loaded {
                assert_eq!(w.block(ACROSS.x, ACROSS.y, ACROSS.z), world::STONE, "已加载的石头应挡住水流");
            }
        });
        r.close();

        // 在未加载的对照里，存档前一直不给邻列加票，读档后才加载并检查石头。
        let mut r = with.open(&root);
        r.in_level(CAVE, |g, w| {
            assert_eq!(w.column_loaded(ACROSS.x, ACROSS.z), adjacent_loaded);
            if !adjacent_loaded {
                assert!(g.lv.forceloads.insert((1, 0)));
                g.prepare_beside(w);
            }
            assert!(w.column_loaded(ACROSS.x, ACROSS.z));
            assert_eq!(w.block(ACROSS.x, ACROSS.y, ACROSS.z), world::STONE, "读档后邻列的原生石头应仍在");
            assert_eq!(w.block(OPEN.x, OPEN.y, OPEN.z), flowing, "读档后同列的流水应仍在");
        });
        r.close();
    }
}

// level-set / 没人的世界停下来 / 第五轮复核：只剩一个出口，邻列加载后要接着流。
#[test]
fn 洞穴水流等邻列加载后流进空气() {
    check_air_outlet(false);
    check_air_outlet(true);
}

fn check_air_outlet(reopen: bool) {
    const SOURCE: IVec3 = IVec3::new(15, 2, 8);
    const ACROSS: IVec3 = IVec3::new(16, 2, 8);
    let water = world::id_of("minecraft:water[level=0]").unwrap();
    let flowing = world::id_of("minecraft:water[level=1]").unwrap();
    let root = Root::new("set-fluid-open-outlet");
    add_flat_cave(&root);
    let mut r = With::default().open(&root);
    let tick = |r: &mut Rig| r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    let delay = r.in_level(CAVE, |g, w| {
        assert!(g.lv.forceloads.insert((0, 0)));
        g.prepare_beside(w);
        assert!(w.column_loaded(15, 8) && !w.column_loaded(16, 8));
        assert_eq!(w.block(15, 1, 8), world::STONE);
        game::access::edit(w, &mut g.lv, |e| {
            for side in [-IVec3::X, IVec3::Z, -IVec3::Z] {
                e.set(SOURCE + side, world::STONE);
            }
            e.set(SOURCE, water);
        });
        g.lv.waiting().into_iter().find(|&(_, _, pos, fluid, _)| pos == SOURCE && fluid).unwrap().0
    });
    assert!(delay > 0);
    for _ in 0..=delay {
        tick(&mut r);
    }
    r.in_level(CAVE, |_, w| {
        assert_eq!(w.block(15, 2, 8), water);
        assert!(!w.column_loaded(16, 8));
        assert_eq!(block_at(w.store.edits(), ACROSS), None, "不能预先把未加载列当空气写入");
    });
    if reopen {
        r.close();
        r = With::default().open(&root);
        // 重开时出口仍未加载，先让读回的计划刻再次遇到边界。
        tick(&mut r);
    }
    r.in_level(CAVE, |g, w| {
        assert!(!w.column_loaded(16, 8));
        assert!(g.lv.forceloads.insert((1, 0)));
        g.prepare_beside(w);
        assert_eq!(w.block(16, 2, 8), AIR, "前提：出口确实是原生空气");
    });
    // 只加票，不在水源旁更新方块。
    for _ in 0..=delay {
        tick(&mut r);
    }
    r.in_level(CAVE, |_, w| {
        assert_eq!(w.block(16, 2, 8), flowing, "加载邻列后水应流进唯一的出口");
    });
    r.close();
}

// level-set / 世界事件每个世界一次 / F3：直接清除未加载列的原生石头
#[test]
fn 洞穴未加载的原生石头能清除并存档() {
    const AT: IVec3 = IVec3::new(0, 1, 0);
    static WROTE: AtomicBool = AtomicBool::new(false);
    static MOD: ModDef = ModDef {
        id: "rmc_test_clear_cave_terrain",
        deps: &[],
        init: |r| {
            let cave = Identifier::parse(CAVE).unwrap();
            r.on_level_tick(move |ev| {
                if ev.dimension() == cave && !WROTE.swap(true, Ordering::Relaxed) {
                    ev.edits.set(AT, AIR);
                }
            });
        },
    };
    let root = Root::new("set-clear-unloaded-stone");
    add_flat_cave(&root);
    let with = With::default();
    let hooks = Arc::new(build(&[&MOD], &Env::default()).unwrap());
    let mut r = with.open_with(&root, 7, WorldSetup { hooks, ..WorldSetup::plain() });
    r.in_level(CAVE, |g, w| {
        assert!(g.lv.forced_columns().is_empty());
        assert!(!w.column_loaded(AT.x, AT.z));
        assert_eq!(block_at(w.store.edits(), AT), None, "前提：这一格从未改过");
    });
    r.in_level(OVERWORLD, |g, w| assert!(g.tick(w, &mut NoHost).ran));
    assert!(WROTE.load(Ordering::Relaxed), "洞穴处理器应已请求清除原生方块");

    let check = |r: &mut Rig| {
        r.in_level(CAVE, |g, w| {
            assert!(!w.column_loaded(AT.x, AT.z));
            assert!(g.lv.forceloads.insert((0, 0)));
            g.prepare_beside(w);
            assert!(w.column_loaded(AT.x, AT.z));
            assert_eq!(w.block(AT.x + 1, AT.y, AT.z), world::STONE, "同一层未改动的邻格仍应是石头");
            assert_eq!(w.block(AT.x, AT.y, AT.z), AIR, "显式清除的原生石头加载后应是空气");
            assert!(g.lv.forceloads.remove(&(0, 0)));
            g.prepare_beside(w);
        });
    };
    check(&mut r);
    r.close();

    // 重新打开时不装处理器，由仓库恢复上次写入的空气。
    let mut r = with.open(&root);
    check(&mut r);
    r.close();
}

// level-set / design.md D6：命令数据的维度分段表写错时不能串号
#[test]
fn 命令数据的维度分段写错了不会串标签() {
    let root = Root::new("set-bad-command-spans");
    add_flat_cave(&root);
    let with = With::default();
    let animals = [(OVERWORLD, Kind::Cow, "main_cow", "cave_pig"), (CAVE, Kind::Pig, "cave_pig", "main_cow")];
    let mut r = with.open(&root);
    for (name, kind, tag, _) in animals {
        r.in_level(name, |g, w| {
            load_origin(g, w);
            let id = g.mobs.spawn(kind, DVec3::new(3.5, 5.0, 10.5), false, false);
            assert!(g.cmd.engine.add_tag(EntityId::Mob(id), tag), "前提：给 {name} 的生物加了标签");
        });
    }
    r.close();

    let path = root.world().join("world.json");
    let valid = read_json(&path);
    assert_eq!(valid["commands"]["levels"], json!([[OVERWORLD, 1, 0], [CAVE, 1, 0]]));
    let check = |r: &mut Rig, intact: bool| {
        for (name, kind, own, other) in animals {
            r.in_level(name, |g, _| {
                let [mob] = g.mobs.list.as_slice() else { panic!("{name} 应只有存档里的那只生物") };
                assert_eq!(mob.kind, kind);
                let tags = g.cmd.engine.tags(EntityId::Mob(mob.id));
                if intact {
                    assert!(tags.is_some_and(|t| t.contains(own)), "正常存档应恢复 {name} 的标签 {own}");
                    assert!(!tags.is_some_and(|t| t.contains(other)), "{name} 的生物不应拿到另一个维度的标签 {other}");
                } else {
                    assert!(tags.is_none(), "分段表无效时不应给 {name} 的生物恢复任何标签：{tags:?}");
                }
            });
        }
    };
    let mut r = with.open(&root);
    check(&mut r, true);
    drop(r);

    // 保留实体数量和存档序号，分别制造维度名重复和首段不是主世界的情况。
    for names in [[OVERWORLD, OVERWORLD], [CAVE, OVERWORLD]] {
        let mut broken = valid.clone();
        broken["commands"]["levels"][0][0] = json!(names[0]);
        broken["commands"]["levels"][1][0] = json!(names[1]);
        fs::write(&path, serde_json::to_vec_pretty(&broken).unwrap()).unwrap();
        let mut r = with.open(&root);
        check(&mut r, false);
    }
}
