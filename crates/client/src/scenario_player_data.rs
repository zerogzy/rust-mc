//! 场景测试：能力 `player-data` 里要真的存档才测得到的部分（openspec 变更 player-data，`specs/player-data/spec.md`）：
//! 一人一份的玩家文件、房主、坏文件，加上“驯服的动物记主人”的“存了还认得”。那条需求的其余场景在
//! `crates/game/tests/scenario/player_data.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//!
//! 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、存、关、重新打开，走 `session` 的 `open`、`save`、`join`、`leave`、
//! `close`，由 [`Rig`] 丢掉时（断言失败也算）删掉。世界是超平坦，不走刻。甲是房主，乙后进来。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, players, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use ::game::{Action, Game, Pointed};
use glam::{DVec3, IVec3};
use protocol::Uuid;
use serde_json::Value;
use sim::commands::Me;
use sim::hooks::{Env, build};
use sim::item::{Slot, Stack};
use sim::mob::{Kind, PLAYER, Tie, flag};
use sim::player::GameMode;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 两个人的 UUID，高低各段都不是 0。
const JIA: u128 = 0x1111_1111_2222_4333_8444_5555_5555_0001;
const YI: u128 = 0x9999_9999_aaaa_4bbb_8ccc_dddd_dddd_0002;

fn me(id: u128) -> Me {
    Me::new(if id == JIA { "甲" } else { "乙" }, id)
}

fn st(name: &str, n: u8) -> Slot {
    let s = Stack::named(name, n);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

// ---------------- 一个人的样子 ----------------

/// 规格里说一人一份的那些（模组附件在 `scenario_mod_attachments.rs`）。
#[derive(Clone, Debug, PartialEq)]
struct Shot {
    pos: DVec3,
    /// 偏航、俯仰。
    look: (f32, f32),
    mode: GameMode,
    items: Vec<Slot>,
    offhand: Slot,
    ender: Vec<Slot>,
    spawn: Option<(IVec3, f32)>,
    spawn_forced: Option<f32>,
    health: f32,
    food: i32,
}

/// 正换在上面的那个人。
fn shot(g: &Game) -> Shot {
    Shot {
        pos: g.player.pos,
        look: (g.player.y_rot, g.player.x_rot),
        mode: g.player.mode,
        items: g.inv.items.to_vec(),
        offhand: g.inv.offhand.clone(),
        ender: g.lv.ender.clone(),
        spawn: g.spawn,
        spawn_forced: g.spawn_forced,
        health: g.player.vitals.health,
        food: g.player.vitals.food,
    }
}

/// 把正换在上面的那个人弄成这样。
fn put(g: &mut Game, s: &Shot) {
    g.player.set_mode(s.mode);
    g.place(s.pos, s.look.0, s.look.1);
    g.inv.items.clone_from_slice(&s.items);
    g.inv.offhand = s.offhand.clone();
    g.lv.ender = s.ender.clone();
    (g.spawn, g.spawn_forced) = (s.spawn, s.spawn_forced);
    (g.player.vitals.health, g.player.vitals.food) = (s.health, s.food);
    assert_eq!(shot(g), *s, "前提：摆好了");
}

/// `n` 格里只有几格有东西。
fn slots(n: usize, some: &[(usize, Slot)]) -> Vec<Slot> {
    let mut v = vec![None; n];
    for (i, s) in some.iter().cloned() {
        v[i] = s;
    }
    v
}

/// 甲：生存模式，睡过床。
fn jia() -> Shot {
    Shot {
        pos: DVec3::new(1234.5, 90.0, -40.25),
        look: (30.0, 10.0),
        mode: GameMode::Survival,
        items: slots(36, &[(0, st("diamond", 3)), (20, st("stone", 17))]),
        offhand: st("torch", 9),
        ender: slots(27, &[(4, st("emerald", 5))]),
        spawn: Some((IVec3::new(11, 64, 12), 90.0)),
        spawn_forced: None,
        health: 13.0,
        food: 15,
    }
}

/// 乙：创造模式，重生点是命令定的（有俯仰）。每一样都和甲不同。
fn yi() -> Shot {
    Shot {
        pos: DVec3::new(-777.5, 80.0, 55.75),
        look: (-120.0, -20.0),
        mode: GameMode::Creative,
        items: slots(36, &[(1, st("gold_ingot", 7)), (35, st("dirt", 64))]),
        offhand: st("bread", 2),
        ender: slots(27, &[(26, st("lapis_lazuli", 8))]),
        spawn: Some((IVec3::new(-21, 70, 22), 45.0)),
        spawn_forced: Some(25.0),
        health: 7.0,
        food: 9,
    }
}

// ---------------- 存档 ----------------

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
            hooks: Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        }
    }

    /// 打开世界，房主是 `host`（和 `main.rs` 一样，开好了再说他是谁）。
    fn open(&mut self, new: Option<&NewWorld>, host: u128) {
        assert!(self.o.is_none(), "已经有打开的世界");
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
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
        let mut o = session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        o.camera.game.set_me(me(host));
        self.o = Some(o);
    }

    /// 新建一个超平坦世界并打开：默认模式是生存，房主是甲。
    fn create(&mut self) {
        self.open(Some(&NewWorld { name: WORLD.into(), seed: 7, creative: false, allow_commands: true, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None }), JIA);
        assert_eq!(self.game().lv.default_mode, GameMode::Survival, "前提：默认模式是生存");
    }

    fn reopen(&mut self, host: u128) {
        self.open(None, host);
    }

    /// 存一次，世界还开着。
    fn save(&mut self) {
        let o = self.opened();
        let info = Info { name: &o.name, seed: o.seed, bare: &o.bare };
        session::save(o.save.as_mut().expect("应读写存档"), &mut o.streamer, &o.lod, &mut o.camera, info);
    }

    /// 保存并关闭，等写完。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    fn opened(&mut self) -> &mut Opened {
        self.o.as_mut().expect("世界没打开")
    }

    fn game(&mut self) -> &mut Game {
        &mut self.opened().camera.game
    }

    fn try_join(&mut self, id: u128) -> Result<u32, String> {
        let o = self.opened();
        session::join(o.save.as_ref(), &mut o.camera.game, me(id))
    }

    fn join(&mut self, id: u128) -> u32 {
        self.try_join(id).unwrap_or_else(|e| panic!("应进得来：{e}"))
    }

    fn leave(&mut self, who: u32) {
        let o = self.opened();
        session::leave(o.save.as_mut(), &mut o.camera.game, who, &mut crate::WorldEdit(&mut o.streamer, &o.lod));
        assert!(o.camera.game.body_of(who).is_none(), "应已离开");
    }

    /// 换到这个人身上做点什么；他得在场。
    fn on<R>(&mut self, who: u32, f: impl FnOnce(&mut Game) -> R) -> R {
        self.game().as_player(who, f).unwrap_or_else(|| panic!("{who} 应在场"))
    }

    fn shot(&mut self, who: u32) -> Shot {
        self.on(who, |g| shot(g))
    }

    /// 这个人右键点一只动物，手里拿着 `held`。
    fn click(&mut self, who: u32, mob: u32, held: Slot) {
        let o = self.opened();
        let mut w = crate::WorldEdit(&mut o.streamer, &o.lod);
        let done = o.camera.game.as_player(who, |g| {
            g.inv.items[g.inv.selected] = held;
            g.act(Action::Interact { entity: Pointed::Mob(mob), location: DVec3::ZERO }, &mut w);
            g.inv.items[g.inv.selected] = None;
        });
        assert!(done.is_some(), "{who} 应在场");
    }

    /// 等 `p` 那一列加载好。
    fn load(&mut self, p: IVec3) {
        let o = self.opened();
        let start = Instant::now();
        while !o.streamer.column_loaded(p.x, p.z) {
            o.streamer.update((p.x >> 4, p.z >> 4), (0.0, 0.0));
            assert!(start.elapsed() < Duration::from_secs(60), "60 秒了 {p} 那一列还没加载好");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 照游戏每帧的做法等这个人落脚。
    fn settle(&mut self, who: u32) {
        let o = self.opened();
        let start = Instant::now();
        loop {
            let at = o.camera.game.body_of(who).expect("应在场").pos.floor().as_ivec3();
            o.streamer.update((at.x >> 4, at.z >> 4), (0.0, 0.0));
            let w = crate::WorldEdit(&mut o.streamer, &o.lod);
            if o.camera.game.as_player(who, |g| g.ready(&w)) == Some(true) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "60 秒了还没落脚，在 {at}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// 这个人应在世界出生点 `spawn` 附近，落脚以后也是。
    fn assert_at_spawn(&mut self, who: u32, spawn: IVec3) {
        // 规则 respawn_radius 默认 10，再算上格子中心的半格
        let near = |p: DVec3| (p.x - spawn.x as f64).abs() <= 11.0 && (p.z - spawn.z as f64).abs() <= 11.0;
        let at = self.shot(who).pos;
        assert!(near(at), "应在世界出生点 {spawn} 附近，在 {at}");
        self.settle(who);
        let at = self.shot(who).pos;
        assert!(near(at), "落脚以后应在世界出生点 {spawn} 附近，在 {at}");
        let below = (at - DVec3::Y * 0.5).floor().as_ivec3();
        let ground = self.opened().streamer.block(below.x, below.y, below.z);
        assert!(ground.is_some_and(|b| b != world::AIR), "应站在地上，在 {at}，脚下是 {ground:?}");
    }

    fn world(&self) -> PathBuf {
        self.root.join(WORLD)
    }

    fn file(&self, id: u128) -> PathBuf {
        players::path(&self.world(), Uuid(id))
    }

    fn bak(&self, id: u128) -> PathBuf {
        let mut p = self.file(id).into_os_string();
        p.push(".bak");
        p.into()
    }

    /// 盘上这个人的样子；没有他的文件是 None。
    fn stored(&self, id: u128) -> Option<Shot> {
        let f = players::read_one(&self.world(), Uuid(id)).unwrap_or_else(|e| panic!("玩家文件应读得了：{e}"))?;
        let mut g = Game::new(DVec3::ZERO, f.data.game_mode());
        f.place(&mut g);
        Some(shot(&g))
    }

    fn world_json(&self) -> Value {
        serde_json::from_slice(&fs::read(self.world().join("world.json")).expect("应有 world.json")).expect("world.json 应是 JSON")
    }

    /// 主世界的 `level.json`。
    fn level_json(&self) -> Value {
        save::testkit::level_json(&self.root, WORLD)
    }

    /// 甲存过两次的世界，关着：正式文件里是 `now`，备份里是 `before`。
    fn saved_twice(&mut self, before: &Shot, now: &Shot) {
        self.create();
        put(self.game(), before);
        self.close();
        self.reopen(JIA);
        put(self.game(), now);
        self.close();
        assert!(self.file(JIA).exists() && self.bak(JIA).exists(), "前提：有正式文件，也有备份");
        assert_eq!(self.stored(JIA).as_ref(), Some(now), "前提：正式文件里是后一次的");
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

fn read(p: &Path) -> Vec<u8> {
    fs::read(p).unwrap_or_else(|e| panic!("应读得了 {}：{e}", p.display()))
}

/// 这个文件所在的目录里有没有哪个文件的内容正好是 `bytes`。
fn kept(p: &Path, bytes: &[u8]) -> bool {
    fs::read_dir(p.parent().unwrap()).expect("应有玩家文件的目录").flatten().any(|e| read(&e.path()) == bytes)
}

// ---------------- 一个玩家一份存档 ----------------

// player-data / 一个玩家一份存档 / 两个人各存各的
#[test]
fn two_players_keep_their_own() {
    let mut r = Rig::new("pd-two");
    r.create();
    let b = r.join(YI);
    put(r.game(), &jia());
    r.on(b, |g| put(g, &yi()));
    assert_eq!((r.shot(PLAYER), r.shot(b)), (jia(), yi()), "前提：两个人在一个世界里，各是各的样子");
    r.close();

    let mut names: Vec<_> = fs::read_dir(r.world().join("players/data")).expect("应有 players/data").flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, [format!("{}.json", Uuid(JIA)), format!("{}.json", Uuid(YI))], "一人一个文件");
    // world.json、主世界的 level.json 里没有这些，只记房主是谁
    let (v, level) = (r.world_json(), r.level_json());
    assert_eq!(v["singleplayer_uuid"], Uuid(JIA).to_string());
    assert!(v["player"].is_null() && v["spawn_forced"].is_null(), "world.json 里不该有玩家和重生点");
    assert!(level["level"].is_object(), "前提：level.json 里有 level");
    assert!(level["level"]["spawn"].is_null(), "level.json 里不该有重生点");
    let (world, own) = (format!("{v}{level}"), [JIA, YI].map(|id| String::from_utf8(read(&r.file(id))).unwrap()).concat());
    for s in ["diamond", "emerald", "gold_ingot", "lapis_lazuli"] {
        assert!(own.contains(s), "前提：玩家文件里写着 {s}");
        assert!(!world.contains(s), "world.json 和 level.json 里不该有 {s}");
    }

    r.reopen(JIA);
    assert_eq!(r.game().crowd(), 1, "前提：只有房主在");
    assert_eq!(r.shot(PLAYER), jia(), "房主是存档时的样子");
    let b = r.join(YI);
    assert_ne!(b, PLAYER);
    assert_eq!(r.shot(b), yi(), "乙是存档时的样子");
    assert_eq!(r.shot(PLAYER), jia(), "乙进来不影响甲");
}

// player-data / 一个玩家一份存档 / 离开时就写
#[test]
fn leaving_writes_at_once() {
    let mut r = Rig::new("pd-leave");
    r.create();
    let b = r.join(YI);
    r.on(b, |g| put(g, &yi()));
    assert!(!r.file(YI).exists(), "前提：乙还没有文件");
    r.leave(b);
    // 只等后台线程把交给它的写完，不存世界
    r.opened().save.as_mut().unwrap().finish();
    assert!(!r.world().join("world.json").exists(), "前提：世界没有存过档");
    assert_eq!(r.stored(YI), Some(yi()), "文件里是离开时的样子");
}

// vanilla-extra-shields / 盾牌的耐久 / 挨了打马上离开：还没写回物品栏的耐久也存进去（头盔走的是同一条路）
#[test]
fn wear_is_saved_before_the_next_tick() {
    use sim::blocking::Hit;
    use sim::vitals::Cause;
    // 盔甲是 vanilla_extra 的
    let m = modlist::ALL.iter().copied().find(|m| m.id == "vanilla_extra").expect("模组列表里应有它");
    crate::testkit::with_mods(concat!(module_path!(), "::wear_is_saved_before_the_next_tick"), &[m], || {
        let mut r = Rig::new("pd-wear");
        r.create();
        let b = r.join(YI);
        let batter = |g: &mut Game| {
            // 只剩 1 点耐久，挨一下就坏
            g.inv.armor[3] = Some(Stack { damage: 164, ..Stack::named("iron_helmet", 1).unwrap() });
            g.player.vitals.worn.update([None, None, None, None, None, g.inv.armor[3].clone()], &Default::default());
            // 不走刻：上一下的无敌时间还在
            g.player.vitals.cooldown = 0;
            assert!(g.player.hurt_by(&|_: IVec3| world::AIR, Hit::new(Cause::Mob(Kind::Wolf), 4.0)).hit, "前提：打着了");
            assert!(g.inv.armor[3].is_some(), "前提：还没写回去");
        };
        batter(r.game());
        r.on(b, batter);
        r.save();
        assert!(r.game().inv.armor[3].is_none(), "存世界：房主的坏了");
        assert!(r.on(b, |g| g.inv.armor[3].is_none()), "存世界：乙的坏了");
        r.on(b, batter);
        r.leave(b);
        let b = r.join(YI);
        assert!(r.on(b, |g| g.inv.armor[3].is_none()), "离开再进来，坏了的不会回来");
    });
}

// player-data / 一个玩家一份存档 / 离开马上又进来
#[test]
fn leave_and_come_right_back() {
    let mut r = Rig::new("pd-back");
    r.create();
    let b = r.join(YI);
    // 先存一次没有石头的：读到旧的就看得出来
    assert!(r.shot(b).items.iter().all(|s| s.is_none()), "前提：乙空着手");
    r.save();
    r.on(b, |g| g.inv.items[g.inv.selected] = st("stone", 64));
    r.leave(b);
    let b = r.join(YI);
    assert_eq!(r.on(b, |g| g.inv.items[g.inv.selected].clone()), st("stone", 64), "手里还是那组石头");
    assert_eq!(r.shot(b).items.iter().flatten().count(), 1, "只有这一组");
}

// player-data / 一个玩家一份存档 / 没来过的人
#[test]
fn newcomer_starts_at_world_spawn() {
    let mut r = Rig::new("pd-new");
    r.create();
    // 房主在别处、是创造模式、身上有东西：新来的不照他的
    let spawn = IVec3::new(300, 70, -200);
    r.game().world_spawn = Some(spawn);
    put(r.game(), &Shot { mode: GameMode::Creative, ..jia() });
    assert!(!r.file(YI).exists(), "前提：乙没有文件");
    let b = r.join(YI);
    let s = r.shot(b);
    assert_eq!(s.mode, GameMode::Survival, "世界的默认模式");
    assert!(s.items.iter().chain(&s.ender).chain([&s.offhand]).all(|s| s.is_none()), "物品栏、末影箱是空的：{s:?}");
    assert_eq!((s.spawn, s.spawn_forced), (None, None), "没有自己的重生点");
    assert_eq!((s.health, s.food), (20.0, 20));
    r.assert_at_spawn(b, spawn);
}

// ---------------- 房主认上次的那一份 ----------------

// player-data / 房主认上次的那一份 / 换了账号
#[test]
fn host_changes_account() {
    let mut r = Rig::new("pd-account");
    r.create();
    put(r.game(), &jia());
    r.close();
    assert_eq!(r.world_json()["singleplayer_uuid"], Uuid(JIA).to_string(), "前提：房主是甲");
    assert!(r.file(JIA).exists() && !r.file(YI).exists(), "前提：只有甲的文件");

    r.reopen(YI);
    assert_eq!(r.shot(PLAYER), jia(), "换了账号东西还在");
    r.close();
    assert_eq!(r.world_json()["singleplayer_uuid"], Uuid(YI).to_string(), "房主改成乙");
    assert_eq!(r.stored(YI), Some(jia()), "乙的文件里有这些");
    assert_eq!(r.stored(JIA), Some(jia()), "甲的文件还在");
}

// ---------------- 玩家文件坏了世界照样能开 ----------------

const JUNK: &[u8] = b"{ rmc-test junk";
const JUNK_BAK: &[u8] = b"rmc-test junk too";

// player-data / 玩家文件坏了世界照样能开 / 用备份
#[test]
fn broken_file_falls_back_to_backup() {
    let mut r = Rig::new("pd-bak");
    let before = Shot { items: slots(36, &[(0, st("iron_ingot", 6))]), health: 11.0, ..jia() };
    r.saved_twice(&before, &jia());
    fs::write(r.file(JIA), JUNK).unwrap();
    r.reopen(JIA);
    assert_eq!(r.shot(PLAYER), before, "房主是备份里的样子");
}

// player-data / 玩家文件坏了世界照样能开 / 都坏了
#[test]
fn both_broken_still_opens() {
    let mut r = Rig::new("pd-junk");
    let (spawn, gold) = (IVec3::new(300, 70, -200), IVec3::new(5, 100, 6));
    let gold_block = world::id_of("gold_block").expect("应有金块");
    r.create();
    r.game().world_spawn = Some(spawn);
    r.load(gold);
    assert!(r.opened().streamer.set_blocks(&[(gold.to_array(), gold_block)]), "前提：放上了金块");
    r.close();
    // 再存一次，才有备份
    r.reopen(JIA);
    put(r.game(), &jia());
    r.close();
    assert!(r.bak(JIA).exists(), "前提：有备份");
    fs::write(r.file(JIA), JUNK).unwrap();
    fs::write(r.bak(JIA), JUNK_BAK).unwrap();

    let log = world::log::Capture::start();
    r.reopen(JIA);
    assert!(log.has(&Uuid(JIA).to_string()), "应有一条警告说是哪个文件：{:?}", log.lines());
    assert!(kept(&r.file(JIA), JUNK) && kept(&r.file(JIA), JUNK_BAK), "坏文件还在目录里");
    let s = r.shot(PLAYER);
    assert!(s.items.iter().chain(&s.ender).all(|s| s.is_none()) && s.spawn.is_none(), "当他是新来的：{s:?}");
    assert_eq!(s.mode, GameMode::Survival, "世界的默认模式");
    r.assert_at_spawn(PLAYER, spawn);
    r.load(gold);
    assert_eq!(r.opened().streamer.block(gold.x, gold.y, gold.z), Some(gold_block), "方块都在");
    // 再存档也不盖掉坏文件
    // 存两次：第一次只是把它挪成备份，第二次才会盖掉
    r.close();
    r.reopen(JIA);
    r.close();
    assert!(kept(&r.file(JIA), JUNK), "存过档坏文件还在");
    assert!(r.stored(JIA).is_some(), "新的写好了");
}

// player-data / 玩家文件坏了世界照样能开（需求正文：当他是新来的，用世界的默认模式）
#[test]
fn lost_host_gets_the_default_mode() {
    let mut r = Rig::new("pd-lost");
    r.create();
    r.game().lv.default_mode = GameMode::Creative;
    put(r.game(), &jia());
    r.close();
    fs::remove_file(r.file(JIA)).unwrap();
    r.reopen(JIA);
    let s = r.shot(PLAYER);
    assert!(s.items.iter().all(|s| s.is_none()), "前提：当他是新来的");
    assert_eq!(s.mode, GameMode::Creative, "世界的默认模式是创造");
}

/// 把这个人的文件改成版本是 `NEWER` 的，返回改完的内容。
fn make_newer(r: &Rig, id: u128) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(&read(&r.file(id))).expect("玩家文件应是 JSON");
    assert!(v["version"].as_u64().is_some_and(|n| n < NEWER), "前提：文件里写着版本，是 {}", v["version"]);
    v["version"] = NEWER.into();
    fs::write(r.file(id), v.to_string()).unwrap();
    read(&r.file(id))
}

const NEWER: u64 = 987_654;

// player-data / 玩家文件坏了世界照样能开 / 版本太新
#[test]
fn newer_file_refuses_to_open() {
    let mut r = Rig::new("pd-newer");
    // 有好的备份也不用
    r.saved_twice(&Shot { health: 11.0, ..jia() }, &jia());
    let now = make_newer(&r, JIA);
    let (bak, world) = (read(&r.bak(JIA)), read(&r.world().join("world.json")));
    let e = save::open(&r.root, WORLD).err().expect("世界不该打得开");
    assert!(e.contains(&NEWER.to_string()), "报错里应有那个版本号：{e}");
    assert_eq!(read(&r.file(JIA)), now, "文件不动");
    assert_eq!((read(&r.bak(JIA)), read(&r.world().join("world.json"))), (bak, world), "备份、world.json 也不动");
}

// player-data / 玩家文件坏了世界照样能开（需求正文：版本比程序新的拒绝；别人的这样他进不来，design.md D5）
#[test]
fn newer_file_keeps_guest_out() {
    let mut r = Rig::new("pd-guest");
    r.create();
    let b = r.join(YI);
    r.on(b, |g| put(g, &yi()));
    r.close();
    let now = make_newer(&r, YI);
    r.reopen(JIA);
    let e = r.try_join(YI).expect_err("乙不该进得来");
    assert!(e.contains(&NEWER.to_string()), "报错里应有那个版本号：{e}");
    assert_eq!(r.game().crowd(), 1, "只有房主在");
    r.close();
    assert_eq!(read(&r.file(YI)), now, "文件不动，存过档也不动");
}

// ---------------- 驯服的动物记主人 ----------------

// player-data / 一个玩家一份存档（design.md D8：乙牵着的绳子再打开不会到了房主手里）
#[test]
fn others_lead_is_not_the_hosts() {
    let mut r = Rig::new("pd-lead");
    r.create();
    let b = r.join(YI);
    for (who, x) in [(PLAYER, 2.5), (b, 4.5)] {
        let id = r.game().mobs.spawn(Kind::Cow, DVec3::new(x, 64.0, 0.5), false, false);
        let i = r.game().mobs.find(id).unwrap();
        r.game().mobs.list[i].leash = Some(Tie::Hand(who));
    }
    r.close();
    r.reopen(JIA);
    let mut cows: Vec<(f64, Option<Tie>)> = r.game().mobs.list.iter().filter(|m| m.kind == Kind::Cow).map(|m| (m.pos.x, m.leash)).collect();
    cows.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(cows[0].1, Some(Tie::Hand(PLAYER)), "房主牵的还在手里");
    assert!(matches!(cows[1].1, Some(Tie::Hand(w)) if w != PLAYER), "乙牵的不在房主手里：{:?}", cows[1].1);
}

// player-data / 驯服的动物记主人 / 存了还认得
#[test]
fn wolf_knows_owner_after_reopen() {
    let mut r = Rig::new("pd-wolf");
    r.create();
    let b = r.join(YI);
    let id = r.game().mobs.spawn(Kind::Wolf, DVec3::new(2.5, 64.0, 0.5), false, false);
    // 一次三分之一，200 次还不成是不可能的
    for _ in 0..200 {
        if r.game().mobs.get(id).unwrap().has(flag::TAME) {
            break;
        }
        r.click(b, id, st("bone", 1));
    }
    let m = r.game().mobs.get(id).unwrap();
    assert!(m.has(flag::TAME) && m.has(flag::SIT), "前提：乙驯服了狼，它坐着");
    assert_eq!(m.owner, Some(me(YI).uuid), "前提：狼是乙的");
    r.close();

    r.reopen(JIA);
    let b = r.join(YI);
    let wolves: Vec<u32> = r.game().mobs.list.iter().filter(|m| m.kind == Kind::Wolf).map(|m| m.id).collect();
    let [id] = wolves[..] else { panic!("应正好一只狼：{wolves:?}") };
    let sits = |r: &mut Rig| r.game().mobs.get(id).unwrap().has(flag::SIT);
    assert_eq!(r.game().mobs.get(id).unwrap().owner, Some(me(YI).uuid), "狼还是乙的");
    assert!(sits(&mut r), "前提：还坐着");
    r.click(PLAYER, id, None);
    assert!(sits(&mut r), "甲叫不动");
    r.click(b, id, None);
    assert!(!sits(&mut r), "乙叫得动");
}

// net-mounts / 坐骑跟着骑手走 / 骑着时保存，再从存档打开（openspec 变更 acceptance-ride）
#[test]
fn 骑着时保存坐骑不多不少() {
    let mut r = Rig::new("mounts");
    r.create();
    let host = r.game().ids()[0];
    let guest = r.join(YI);
    let at = DVec3::new(0.5, 64.0, 0.5);
    let mount = sim::mob::Kind::Cow;
    // 前面、中间各夹一只没人骑的，次序不能乱
    let kinds = [sim::mob::Kind::Sheep, mount, sim::mob::Kind::Pig, mount];
    let ids = kinds.map(|k| r.game().mobs.spawn(k, at, false, false));
    r.on(host, |g| g.ride = Some(ids[1]));
    r.on(guest, |g| g.ride = Some(ids[3]));
    r.save();
    assert_eq!(r.game().mobs.list.iter().map(|m| m.id).collect::<Vec<_>>(), ids, "存完世界里照旧");
    r.close();
    let mobs = r.level_json()["mobs"].as_array().unwrap().iter().map(|m| m["kind"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(mobs, [sim::mob::Kind::Sheep, sim::mob::Kind::Pig].map(|k| k.spec().name), "世界里只写没人骑的");

    r.reopen(JIA);
    let count = |r: &mut Rig| r.game().mobs.list.iter().filter(|m| m.kind == mount).count();
    assert_eq!(count(&mut r), 1, "房主的那只");
    let host = r.game().ids()[0];
    let mine = r.on(host, |g| g.ride).expect("房主骑着");
    let guest = r.join(YI);
    let theirs = r.on(guest, |g| g.ride).expect("来客骑着");
    assert_ne!(mine, theirs);
    assert_eq!(count(&mut r), 2);
    r.close();
}

// enchantment-loot / 精准采集的别的作用 / 带着蜜蜂搬走（对照：放下就退出，没等到下一刻，蜜蜂照样存下来；命令写坏的血量不弄坏存档）
#[test]
fn 刚放下蜂巢就存盘() {
    let mut r = Rig::new("pd-hive");
    r.create();
    let p = IVec3::new(0, 64, 0);
    let bee = |health: &str| format!(r#"{{"entity_data":{{"id":"minecraft:bee","Health":{health}}},"ticks_in_hive":0,"min_ticks_in_hive":600}}"#);
    let bees = [bee("10.0"), bee("1e300")].join(",");
    let comps = sim::components::try_load(&format!(r#"{{"minecraft:bees":[{bees}]}}"#), usize::MAX).expect("读得懂");
    let nest = Stack::named("bee_nest", 1).expect("物品表里应有蜂巢").with_comps(comps);
    let o = r.opened();
    let world = crate::WorldEdit(&mut o.streamer, &o.lod);
    let sight = ::game::access::Sight(&world);
    let mut e = sim::place::Edits::new(&sight, &mut o.camera.game.lv);
    e.set(p, world::blocks::reg().default_of("bee_nest").expect("方块表里应有蜂巢"));
    e.unpack(p, nest);
    e.flush();
    e.finish();
    drop(e);
    assert!(!r.game().mobs.hives.contains_key(&p), "前提：还没走一刻，蜜蜂还没住进去");
    r.close();

    r.reopen(JIA);
    let home: Vec<_> = r.game().mobs.hives.get(&p).expect("蜂巢应存下来").bees.iter().map(|b| b.health).collect();
    assert_eq!(home, [10.0, 10.0]);
    r.close();
}
