//! 场景测试：睡着时退出服务器、关闭世界，床都空出来；开着木桶关世界，木桶合上（openspec 变更 village-blocks，
//! `specs/village-blocks/spec.md`）。床的别的场景在 `crates/game/tests/scenario/village_blocks.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 在临时目录里真的建世界、存、关、重新打开，走 `session` 的 `prepare`、`join`、`leave`、`close`。世界是超平坦的，不读官方 jar，
//! 不走刻；睡的一毫秒只是让出处理器给后台生成区块的线程。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use game::Game;
use game::access::EditWorld;
use glam::{DVec3, IVec3};
use server::WorldSetup;
use server::world::session::{self, Config, Create, Info, Owner, Place};
use server::world::{StoreEdit, save};
use sim::Blocks;
use sim::commands::Me;
use sim::mob::PLAYER;
use sim::player::GameMode;
use sim::uses::Menu;
use world::chunks::Center;
use world::{BlockId, reg};

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(60);
/// 世界的目录名。
const WORLD: &str = "rmc-test-world";

/// 存档的根目录，丢掉时删掉（断言失败也算）。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-village-blocks-{}-{n}", std::process::id()));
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

/// 第 `i` 张床的床头，床脚在它南边一格（床朝北）。超平坦的地面是 -61，站在 -60。
fn head(i: i32) -> IVec3 {
    IVec3::new(i * 5, -60, 0)
}

fn halves(i: i32) -> [(IVec3, &'static str); 2] {
    [(head(i), "head"), (head(i) + IVec3::Z, "foot")]
}

/// 第 `i` 个木桶在哪。
fn barrel(i: i32) -> IVec3 {
    IVec3::new(i * 2, -60, 5)
}

/// 打开着的世界。字段按这个次序丢：断言失败时先放开存档，再删目录。
struct Rig {
    save: Option<save::Save>,
    seed: i64,
    name: String,
    bare: Vec<(i32, i32)>,
    g: Game,
    w: StoreEdit,
    root: TempDir,
}

impl Rig {
    /// 新建（目录是空的）或者打开存过的，等床那几列加载好。时刻是夜里，甲坐 0 号位。
    fn open(root: TempDir) -> Rig {
        let WorldSetup { hooks, pools, .. } = WorldSetup::plain();
        let cfg = Config { dir: Some(root.0.join(WORLD)), jar: None, extra_packs: &[], hooks, debug: None };
        let new = Create { name: WORLD.into(), seed: 7, mode: GameMode::Survival, allow_commands: false, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None };
        let loaded = save::open(&root.0, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        let prepared = session::prepare(&cfg, Some(loaded), &new, WORLD).unwrap_or_else(|e| panic!("建不了世界：{e}"));
        let mut w = StoreEdit::new(prepared.terrain.clone(), 2, pools);
        let mut g = Game::new(DVec3::new(2.5, -60.0, 0.5), prepared.mode);
        let session::Opened { save, seed, name, bare, .. } = prepared.restore(&cfg, Place::At([2.5, -60.0, 0.5, 0.0, 0.0]), None, &mut w.store, &mut g);
        assert!(save.is_some(), "前提：这个世界读写存档");
        session::fire_load(&mut g, &mut w);
        g.set_me(Me::new("甲", 1));
        g.time.set(15000.0);
        g.lv.day = 15000.0;
        assert!(g.lv.is_night(), "前提：夜里");
        let end = Instant::now() + LONG;
        while !(0..3).flat_map(halves).all(|(p, _)| w.column_loaded(p.x, p.z)) {
            assert!(Instant::now() < end, "床那几列一直没加载好");
            w.update(&[Center { col: (0, 0), speed: (0.0, 0.0) }]);
            std::thread::sleep(Duration::from_millis(1));
        }
        Rig { save, seed, name, bare, g, w, root }
    }

    /// 新建一个世界，摆好 0、1 两张没人的床。
    fn create() -> Rig {
        let mut r = Rig::open(TempDir::new());
        (0..2).for_each(|i| r.make_bed(i, false));
        r
    }

    fn make_bed(&mut self, i: i32, occupied: bool) {
        let r = reg();
        let bed = r.default_of("red_bed").expect("应有红床");
        let list = halves(i).map(|(p, part)| {
            let props = [("facing", "north"), ("part", part), ("occupied", if occupied { "true" } else { "false" })];
            (p.to_array(), props.into_iter().fold(bed, |id, (k, v)| r.with(id, k, v)))
        });
        self.w.apply(&list);
        self.assert_bed(i, occupied, "前提：床摆好了");
    }

    /// 第 `i` 张床的两半都在，`occupied` 都是 `want`。
    #[track_caller]
    fn assert_bed(&self, i: i32, want: bool, what: &str) {
        for (p, part) in halves(i) {
            let id: BlockId = self.w.block(p.x, p.y, p.z);
            assert_eq!(reg().get(id, "part"), Some(part), "{what}：{p} 应是床的 {part}");
            assert_eq!(reg().get(id, "occupied"), Some(if want { "true" } else { "false" }), "{what}：第 {i} 张床 {part} 的 occupied");
        }
    }

    /// 第 `i` 个木桶开没开着。
    fn barrel_open(&self, i: i32) -> Option<&'static str> {
        let p = barrel(i);
        reg().get(self.w.block(p.x, p.y, p.z), "open")
    }

    /// 进来一个人。
    fn join(&mut self, name: &str, uuid: u128) -> u32 {
        session::join(self.save.as_ref(), &mut self.g, Me::new(name, uuid)).unwrap_or_else(|e| panic!("应进得来：{e}"))
    }

    /// `who` 在第 `i` 张床上睡下。
    fn sleep(&mut self, who: u32, i: i32) {
        let w = &mut self.w;
        let done = self.g.as_player(who, |g| {
            g.place(head(i).as_dvec3() + DVec3::new(2.0, 0.0, 0.5), 0.0, 0.0);
            g.lie_down(head(i), w);
            assert!(g.sleep.is_some(), "前提：{who} 睡下了");
            g.settle_beds(w);
        });
        assert!(done.is_some(), "前提：{who} 在场");
        self.assert_bed(i, true, "睡着时");
    }

    /// 关闭世界（存一次，等写完），再打开。
    fn reopen(self) -> Rig {
        let Rig { mut save, seed, name, bare, mut g, mut w, root } = self;
        session::close(&mut save, &mut g, &mut w, Info { name: &name, seed, bare: &bare, owner: Owner::Host });
        assert!(save.is_none(), "前提：存档写完、放开了");
        drop((g, w));
        assert!(root.0.join(WORLD).join("world.json").is_file(), "前提：世界存下来了");
        Rig::open(root)
    }
}

// village-blocks / 床有没有人 / 睡着时离开（退出服务器）
#[test]
fn 睡着时退出服务器() {
    let mut r = Rig::create();
    let yi = r.join("乙", 2);
    r.sleep(PLAYER, 0);
    r.sleep(yi, 1);
    session::leave(r.save.as_mut(), &mut r.g, yi, &mut r.w);
    assert!(r.g.body_of(yi).is_none(), "前提：乙走了");
    r.assert_bed(1, false, "乙退出以后");
    r.assert_bed(0, true, "甲还睡着");
    // 乙再进来不躺着，床还是空的
    let yi = r.join("乙", 2);
    assert_eq!(r.g.as_player(yi, |g| g.sleep.is_some()), Some(false), "再进来是起来的");
    r.assert_bed(1, false, "乙再进来以后");
    // 关掉，让存档线程写完再删目录
    session::close(&mut r.save, &mut r.g, &mut r.w, Info { name: &r.name, seed: r.seed, bare: &r.bare, owner: Owner::Host });
}

// village-blocks / 床有没有人 / 睡着时离开（世界关闭再打开；房主和来客都睡着）
#[test]
fn 睡着时世界关闭再打开() {
    let mut r = Rig::create();
    // 对照：没有人躺、但写着有人的床，存了还是有人，说明这个属性是存得下来的
    r.make_bed(2, true);
    let yi = r.join("乙", 2);
    r.sleep(PLAYER, 0);
    r.sleep(yi, 1);
    let r = r.reopen();
    r.assert_bed(2, true, "对照：没人管的床照原样存下来");
    r.assert_bed(0, false, "再打开以后，甲的床");
    r.assert_bed(1, false, "再打开以后，乙的床");
    assert!(r.g.sleep.is_none(), "甲不躺着");
}

// village-blocks / 几个人开同一个箱子（正文：关世界算关上；房主和来客各开着一个木桶）
#[test]
fn 开着木桶时关世界() {
    let mut r = Rig::create();
    let closed = reg().with(reg().default_of("barrel").expect("应有木桶"), "open", "false");
    let open = reg().with(closed, "open", "true");
    // 第 2 个是对照：没有人开、但写着开着的，存了还是开着，说明这个属性是存得下来的
    r.w.apply(&[(barrel(0).to_array(), closed), (barrel(1).to_array(), closed), (barrel(2).to_array(), open)]);
    assert_eq!([0, 1, 2].map(|i| r.barrel_open(i)), [Some("false"), Some("false"), Some("true")], "前提：木桶摆好了");
    let yi = r.join("乙", 2);
    for (who, i) in [(PLAYER, 0), (yi, 1)] {
        let w = &mut r.w;
        let done = r.g.as_player(who, |g| {
            g.place(barrel(i).as_dvec3() + DVec3::new(0.5, 0.0, 2.0), 0.0, 0.0);
            g.open_menu(Menu::Chest(barrel(i), None), closed, w);
        });
        assert!(done.is_some(), "前提：{who} 在场");
        assert_eq!(r.barrel_open(i), Some("true"), "前提：{who} 开着木桶");
    }
    let r = r.reopen();
    assert_eq!(r.barrel_open(2), Some("true"), "对照：没人管的木桶照原样存下来");
    assert_eq!([0, 1].map(|i| r.barrel_open(i)), [Some("false"); 2], "再打开以后，两个木桶都关着");
}
