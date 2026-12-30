//! 场景测试：村庄箱子里的东西（openspec 变更 vanilla-extra-villages，specs/vanilla-extra-villages/spec.md）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! - 这里是单人那一半：在临时目录里真的建世界、存、关、重新打开（`session` 的 `prepare`、`restore`、`close`），
//!   结构的方块实体数据和客户端一样每次 `update` 以后交给 `Game::settle_structure_data`。专用服务器的在
//!   `dedicated_world/village_loot.rs`。
//! - 用登记处点名 `minecraft:villages` 代替装 `vanilla_extra`（它点的正是这个名字，在 mods/vanilla_extra 的测试里查）。
//! - 箱子由 [`CHEST`] 自己从生成器里挑，位置、战利品表、种子都从生成器来。要本机的官方 26.3 jar，没有就失败。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game};
use glam::{DVec3, IVec3};
use server::WorldSetup;
use server::world::session::{self, Config, Create, Info, Owner, Place};
use server::world::{StoreEdit, save};
use sim::Blocks;
use sim::commands::Me;
use sim::item::Slot;
use sim::player::GameMode;
use sim::uses::Menu;
use world::chunks::Center;
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry, set_for_thread};
use world::height::cell;
use world::{AIR, Identifier, reg};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(120);
const WORLD: &str = "rmc-test-world";
pub const SEED: i64 = 12345;

pub static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 点名启用了村庄的登记处。
fn registry() -> Registry {
    let mut r = Registry::builtin();
    r.enable_structure_set(Identifier::parse("minecraft:villages").unwrap());
    r
}

/// 活着的时候，这个线程建的世界有村庄。
pub struct Villages;

impl Villages {
    pub fn on() -> Villages {
        set_for_thread(Some(Arc::new(registry())));
        Villages
    }
}

impl Drop for Villages {
    fn drop(&mut self) {
        set_for_thread(None);
    }
}

/// 村庄里的一个箱子。
#[derive(Debug)]
pub struct Chest {
    pub pos: IVec3,
    /// 战利品表和 `LootTableSeed`。
    pub loot: (String, i64),
}

/// 种子 [`SEED`] 的新世界里，离原点最近的村庄里的一个单箱子：带村庄的战利品表，上面两格是空的（开得了，也站得下）。
pub static CHEST: LazyLock<Chest> = LazyLock::new(|| {
    let r = registry();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Generated::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    let t = r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    let mut starts: Vec<_> = (-64..64).flat_map(|z| (-64..64).map(move |x| (x, z))).flat_map(|(x, z)| t.structure_starts(x, z)).collect();
    starts.sort_by_key(|s| s.chunk.x * s.chunk.x + s.chunk.z * s.chunk.z);
    for s in &starts {
        let b = s.bounding_box;
        for (cx, cz) in (b.min.z >> 4..=b.max.z >> 4).flat_map(|z| (b.min.x >> 4..=b.max.x >> 4).map(move |x| (x, z))) {
            let Some(baked) = t.structures(cx, cz) else { continue };
            let col = t.column(cx, cz, 0).expect("原版地形不用等数据");
            let block = |[x, y, z]: [i32; 3]| {
                let key = cell(x & 15, y, z & 15);
                baked.blocks.iter().find(|b| b.0 == key).map_or_else(|| col.get((x & 15) as usize, y, (z & 15) as usize), |b| b.1)
            };
            for d in &baked.entities {
                let Some(table) = d.nbt.get("LootTable").and_then(|t| t.as_str()).filter(|t| t.starts_with("minecraft:chests/village/")) else { continue };
                let ([x, y, z], id) = (d.pos, block(d.pos));
                let single = reg().block_ident(id).as_str() == "minecraft:chest" && reg().get(id, "type") == Some("single");
                if single && block([x, y + 1, z]) == AIR && block([x, y + 2, z]) == AIR {
                    let seed = d.loot_seed.expect("带战利品表的箱子要有种子");
                    return Chest { pos: IVec3::new(x, y, z), loot: (table.to_string(), seed) };
                }
            }
        }
    }
    panic!("前提不成立：原点周围 64 个区块以内的 {} 个村庄里没有合适的箱子", starts.len())
});

/// 存档的根目录，丢掉时删掉（断言失败也算）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-village-chests-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

/// 打开着的单人世界，人在箱子旁边。字段按这个次序丢：断言失败时先放开存档，再删目录。
pub struct Rig {
    save: Option<save::Save>,
    seed: i64,
    name: String,
    bare: Vec<(i32, i32)>,
    g: Game,
    w: StoreEdit,
    /// 这次打开以后，箱子那一格收到过几份结构的数据。
    given: usize,
    root: TempDir,
}

impl Rig {
    /// 新建一个世界，走到箱子旁边。
    pub fn create() -> Rig {
        Rig::open(TempDir::new())
    }

    fn open(root: TempDir) -> Rig {
        let _villages = Villages::on();
        let at = CHEST.pos;
        let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
        let cfg = Config { dir: Some(root.0.join(WORLD)), jar: Some(JAR.clone()), extra_packs: &[], hooks, debug: None };
        let new = Create { name: WORLD.into(), seed: SEED, mode: GameMode::Survival, allow_commands: true, difficulty: Default::default(), preset: "minecraft:normal".into(), settings: None };
        let loaded = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        let prepared = session::prepare(&cfg, Some(loaded), &new, WORLD).unwrap_or_else(|e| panic!("建不了世界：{e}"));
        assert_eq!(prepared.terrain.structure_sets(), ["minecraft:villages"], "前提：这个世界有村庄");
        let mut w = StoreEdit::new(prepared.terrain.clone(), 2, pools);
        let stand = at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        let mut g = Game::new(stand, prepared.mode);
        let session::Opened { save, seed, name, bare, .. } = prepared.restore(&cfg, Place::At([stand.x, stand.y, stand.z, 0.0, 0.0]), None, &mut w.store, &mut g);
        assert!(save.is_some(), "前提：这个世界读写存档");
        session::fire_load(&mut g, &mut w);
        g.set_me(Me::new("甲", 1));
        let mut r = Rig { save, seed, name, bare, g, w, given: 0, root };
        let end = Instant::now() + LONG;
        while !r.w.column_loaded(at.x, at.z) {
            assert!(Instant::now() < end, "箱子那一列一直没加载好");
            r.w.update(&[Center { col: (at.x >> 4, at.z >> 4), speed: (0.0, 0.0) }]);
            let data = std::mem::take(&mut r.w.store.block_data);
            r.given += data.iter().filter(|d| d.pos == at.to_array()).count();
            r.g.settle_structure_data(&mut r.w, data);
            std::thread::sleep(Duration::from_millis(1));
        }
        let id = r.w.block(at.x, at.y, at.z);
        assert_eq!(reg().block_ident(id).as_str(), "minecraft:chest", "前提：{at} 是箱子");
        r
    }

    fn items(&self, p: IVec3) -> Vec<Slot> {
        self.g.lv.entities.get(&p).map(|b| b.items.clone()).unwrap_or_default()
    }

    fn loot(&self, p: IVec3) -> Option<(String, i64)> {
        self.g.lv.entities.get(&p).and_then(|b| b.loot.clone())
    }

    /// 还没开过：记着表和种子，里面什么都没有。
    #[track_caller]
    fn assert_untouched(&self, what: &str) {
        assert_eq!(self.loot(CHEST.pos).as_ref(), Some(&CHEST.loot), "{what}：箱子该记着战利品表和种子");
        assert!(self.items(CHEST.pos).iter().all(Option::is_none), "{what}：没开过的箱子里不该有东西");
    }

    /// 打开 `p` 的箱子，返回里面的东西。
    fn open_at(&mut self, p: IVec3) -> Vec<Slot> {
        let state = self.w.block(p.x, p.y, p.z);
        self.g.open_menu(Menu::Chest(p, None), state, &mut self.w);
        self.items(p)
    }

    /// 打开村庄的那个箱子，返回里面的东西。
    pub fn open_chest(&mut self) -> Vec<Slot> {
        let got = self.open_at(CHEST.pos);
        assert_eq!(self.loot(CHEST.pos), None, "打开以后就不再记着战利品表");
        got
    }

    /// 命令放一个写着这个表和种子的箱子，打开它，返回里面的东西。
    fn rolled(&mut self, p: IVec3, table: &str, seed: i64) -> Vec<Slot> {
        let said = self.g.run_line(&format!("setblock {} {} {} chest{{LootTable:\"{table}\",LootTableSeed:{seed}L}}", p.x, p.y, p.z), &mut self.w);
        assert_eq!(self.loot(p), Some((table.to_string(), seed)), "前提：命令放上了箱子：{said:?}");
        self.open_at(p)
    }

    /// 按着 Shift 点开着的箱子的第 `i` 格：拿走整组。
    fn take(&mut self, i: usize) {
        let slot_num = self.g.menu.slots.iter().position(|&s| s == SlotRef::Box(i)).expect("箱子开着") as i16;
        let container_id = self.g.menu.id;
        self.g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::QuickMove }, &mut self.w);
    }

    /// 存盘退出。
    pub fn close(self) {
        self.shut();
    }

    fn shut(self) -> TempDir {
        let Rig { mut save, seed, name, bare, mut g, mut w, root, .. } = self;
        session::close(&mut save, &mut g, &mut w, Info { name: &name, seed, bare: &bare, owner: Owner::Host });
        assert!(save.is_none(), "前提：存档写完、放开了");
        drop((g, w));
        assert!(root.0.join(WORLD).join("world.json").is_file(), "前提：世界存下来了");
        root
    }

    /// 存盘退出，再打开。
    fn reopen(self) -> Rig {
        Rig::open(self.shut())
    }
}

// vanilla-extra-villages / 村庄箱子里的东西 / 第一次打开（单人）
#[test]
fn 第一次打开() {
    let mut a = Rig::create();
    assert_eq!(a.given, 1, "前提：新生成的箱子收到一份结构的数据");
    a.assert_untouched("刚生成");
    let got = a.open_chest();
    assert!(got.iter().any(Option::is_some), "打开以后里面该有东西");

    // 就是这个表和这个种子出的：和命令放的、写着同样两个数的箱子一样；种子差 1 就不一样
    let (table, seed) = &CHEST.loot;
    let spare = CHEST.pos.with_y(250);
    assert_eq!(got, a.rolled(spare, table, *seed), "{table} 用种子 {seed} 该出的东西");
    assert_ne!(got, a.rolled(spare + IVec3::Y * 2, table, seed.wrapping_add(1)), "前提：内容跟着种子变");
    a.close();

    // 同一个种子的另一个新世界
    let mut b = Rig::create();
    b.assert_untouched("另一个新世界");
    assert_eq!(b.open_chest(), got, "同一个种子的另一个新世界里，同一个箱子的东西要一样");
    b.close();
}

// vanilla-extra-villages / 村庄箱子里的东西 / 存盘再开（单人）
#[test]
fn 存盘再开() {
    // 不退出直接打开时的样子
    let mut direct = Rig::create();
    let want = direct.open_chest();
    direct.close();

    let r = Rig::create();
    r.assert_untouched("存盘以前");
    let mut r = r.reopen();
    assert_eq!(r.given, 0, "再打开时结构的数据不会再来一份");
    r.assert_untouched("再打开以后");
    assert_eq!(r.open_chest(), want, "和不退出直接打开时要一样");

    // 拿走一组，存盘再开
    let i = want.iter().position(Option::is_some).expect("前提：箱子里有东西");
    let mut left = want.clone();
    left[i] = None;
    r.take(i);
    assert_eq!(r.items(CHEST.pos), left, "前提：拿走了第 {i} 格");
    let mut r = r.reopen();
    assert_eq!((r.given, r.loot(CHEST.pos)), (0, None), "开过的箱子再打开世界以后不再有战利品表");
    assert_eq!(r.open_chest(), left, "拿走的不会回来，没拿的还在");
    r.close();
}
