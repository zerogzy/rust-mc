//! 模组测试用的辅助（design.md D13），只给 `mods/*` 做 dev-dependency。
//!
//! - [`Flat`]：y < 64 是石头的测试世界（`grass` 为真时 y < 63 是泥土、y = 63 是草方块，自然生成要用），可以写方块、改光照；
//! - [`Game`]：用一组 `ModDef` 和规则目录建好的 `Level` + `Mobs` + `Hooks`，加一个玩家；
//!   挖、放、爆炸、刷怪蛋、自然生成、杀生物走 `Edits` / `Mobs` 的真实入口；
//!   client 触发的几个事件（左键、右键、使用物品、玩家每刻）直接触发，返回 [`Fired`]；
//! - 测试模组 [`TEST_A`]、[`TEST_B`]（`rmc_test_a`、`rmc_test_b`）：[`install_test_mods`] 装进全局注册表，一个测试二进制只装一次；
//!   [`Game::new`]、[`block`]、[`stack`] 会先调它（design.md D3、D13）；
//! - [`RulesDir`]：系统临时目录下的 `rmc-test-<进程号>-<序号>-rules`，drop 时删掉。

/// 测试里要直接用 sim 的类型（`View`、`Kind`、`Event` 这些）时从这里拿：模组的 dev-dependency 只有 modtest。
pub use sim;
pub use modjar;

/// 命名空间 `ns` 里会磨损的物品：名字、打一下掉几点、挖一块石头掉几点，按名字排。
pub fn wearing(ns: &str) -> Vec<(&'static str, u16, u16)> {
    let mut l: Vec<_> = world::reg()
        .items
        .iter()
        .filter(|i| i.durability > 0)
        .filter_map(|i| {
            let s = sim::item::Stack::new(i.id, 1);
            Some((i.name.strip_prefix(ns)?.strip_prefix(':')?, sim::item::damage_per_attack(&s), sim::item::damage_per_block(&s, world::STONE)))
        })
        .filter(|&(_, hit, dig)| (hit, dig) != (0, 0))
        .collect();
    l.sort();
    l
}

/// 窗户模组 jar 的文件名（mod-resources「不随程序分发」）。
pub const WINDOWS_JAR: &str = "mcw-windows-2.4.3-mc26.3neoforge.jar";

/// 本机 `run/mods/` 里窗户 jar 的路径（[`windows_jar_in`] 找 `run/mods`）。
pub fn windows_jar() -> std::path::PathBuf {
    // 本 crate 在 crates/modtest
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("仓库根目录");
    windows_jar_in(&root.join("run").join("mods"))
}

/// 目录 `dir` 里窗户 jar 的路径。jar 不在时 panic，信息里写明缺 [`WINDOWS_JAR`]、要放到 `run/mods`（和找的是哪个目录）。
pub fn windows_jar_in(dir: &std::path::Path) -> std::path::PathBuf {
    let p = dir.join(WINDOWS_JAR);
    if !p.is_file() {
        panic!("缺窗户模组的 jar：把 {WINDOWS_JAR} 放到仓库的 run/mods 目录里（jar 不随程序分发，找的是 {}）", dir.display());
    }
    p
}

pub mod testmod;
pub mod client;
pub mod commandhost;
pub mod testfood;
pub use testfood::{clear_tonic_calls, tonic_calls};
pub use testmod::{COUNTER, Call, SAVES, SCRATCH, calls, clear_calls, counter, saves, scratch, toggle_also_sets, toggle_set_with_limit};

/// 统计翻转方块间接回调的次数、最大嵌套层数和最深最浅两次的栈地址差。
pub fn flip_stats() -> (usize, usize, usize) {
    let (mut count, mut depth, mut peak) = (0usize, 0usize, 0usize);
    let (mut low, mut high) = (usize::MAX, 0usize);
    for call in calls() {
        match call {
            Call::FlipEnter { address, limit } => {
                assert_eq!(limit, sim::behavior::UPDATE_LIMIT - 1);
                count += 1;
                depth += 1;
                peak = peak.max(depth);
                low = low.min(address);
                high = high.max(address);
            }
            Call::FlipExit => depth -= 1,
            _ => {}
        }
    }
    assert_eq!(depth, 0);
    assert!(count > 0);
    (count, peak, high - low)
}
pub mod testbe;
pub mod testfx;
pub use testfx::{FxCall, clear_fx_calls, fx_calls};
pub mod testpotion;
pub mod testmenu;
pub mod testcap;
pub mod testconfig;
pub use testconfig::ConfigDir;
pub mod testaction;
pub mod testai;
pub mod testbench;
pub mod testbrain;
pub mod testtrader;
pub mod testfluid;
pub mod testgen;
pub mod testpoi;
pub mod testwild;

use glam::{DVec3, IVec3};
use sim::behavior::Plain;
use sim::hooks::{Actor, Cancel, Cmd, Env, Event, Hooks, LeftClickBlock, ModDef, Moment, PlayerTick, Players, Registrar, TaskCx, UseItem, UseItemOn, build, build_all};
use world::blocks::{BlockProps, ItemProps};
use sim::item::{Slot, Stack};
use sim::level::{Event as Ev, Level, View};
use sim::mob::{Kind, Mobs};
use sim::place::{Edits, Use};
use sim::player::{GameMode, Player};
use std::sync::RwLock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use world::{AIR, BlockId, STONE};

// ---------------- 临时规则目录 ----------------

/// 临时规则目录：`<系统临时目录>/rmc-test-<进程号>-<序号>-rules`，drop 时连同里面的文件删掉。
pub struct RulesDir(PathBuf);

impl RulesDir {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-rules", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时规则目录");
        Self(p)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// 写一个规则文件（例如 `breakevents.json`）。
    pub fn write(&self, name: &str, json: &str) {
        std::fs::write(self.0.join(name), json).expect("写规则文件");
    }
}

impl Default for RulesDir {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for RulesDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------- 测试模组和注册表 ----------------

/// [`Game`] 里只有一个玩家，打不到他。
struct Alone<'a>(&'a sim::player::Player);

impl Players for Alone<'_> {
    fn each<'s>(&'s self, f: &mut dyn FnMut(u32, &'s sim::player::Player)) {
        f(sim::mob::PLAYER, self.0);
    }
    fn shoot(&mut self, _: u32, _: u32, _: &Edits, _: &mut Mobs, _: DVec3, _: f32) -> bool {
        false
    }
}

/// 测试模组 `rmc_test_a`：注册整格方块 `widget`（没有属性）和它的同名方块物品 `rmc_test_a:widget`；还有规格 block-behavior
/// 用的 `toggle`、`keyhole`、`facing`、`picky`、`watcher`、`needs_floor`、`ticker`、`delay`、`tall` 和它们的方块物品（见 [`testmod`]）；
/// 规格 mod-attachments 用的附件类型 [`COUNTER`]（`u32`，默认 0，随存档、死后保留）和 [`SCRATCH`]（`u32`，默认 0，不存档、死后不留）；
/// 规格 mod-events 世界事件用的 [`SAVES`]（`u32`，默认 0，随存档）。
pub static TEST_A: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_a };

/// 测试模组 `rmc_test_b`：注册整格方块 `gadget`（没有属性）和它的同名方块物品 `rmc_test_b:gadget`。
pub static TEST_B: ModDef = ModDef { id: "rmc_test_b", deps: &[], init: init_b };

fn init_a(r: &mut Registrar) {
    let w = r.block("widget", BlockProps::of(), Plain);
    r.block_item(w, ItemProps::of());
    testmod::register(r);
    testfood::register(r);
    testbe::register(r);
    testfx::register(r);
    testpotion::register(r);
    testmenu::register(r);
    testcap::register(r);
    testaction::register(r);
    testpoi::register(r);
}

fn init_b(r: &mut Registrar) {
    let g = r.block("gadget", BlockProps::of(), Plain);
    r.block_item(g, ItemProps::of());
}

/// 用这组模组建事件总线和注册表，装上全局注册表（冻结）。全局注册表已经装过（包括被自动装过）时返回错误，
/// 错误里含有"冻结"。一个测试二进制里只能成功一次。
pub fn install_mods(mods: &[&ModDef]) -> Result<(), String> {
    // 规则目录用临时的：InControl 没有规则文件时会建空文件，不能落在当前目录
    let rules = RulesDir::new();
    build_all(mods, &Env { rules_dir: rules.path().to_path_buf() })?.install().map(|_| ())
}

/// 装上本 crate 的测试模组（见 [`install_test_mods_with`]），一个进程只装一次，再调什么也不做。装不上（这个测试二进制里
/// 先有代码碰了注册表）时 panic，信息里写原因。[`Game::new`]、[`block`]、[`stack`]、[`Flat`] 取方块前都会先调它；
/// 测试里直接用 `world::reg()` 之前要自己先调。
pub fn install_test_mods() {
    install_test_mods_with(&[]);
}

/// 本 crate 的全部测试模组，按装的顺序。自己另建一份注册表、又要和装上的编号一样的（[`testgen::build`]）也用这一组。
pub static OWN_MODS: [&ModDef; 5] = [&TEST_A, &TEST_B, &testai::MOD, &testfluid::MOD, &testgen::MOD];

/// 装过了没有、结果怎样。
static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();

/// 装上 [`TEST_A`]、[`TEST_B`] 再加 `extra`（按这个顺序），一个进程只装一次：第一个调用的说了算，之后再调（含
/// [`install_test_mods`]）什么也不做（mod-entities design.md D14）。装不上时 panic，信息里写原因。
///
/// `extra` 里只有本 crate 的 [`testai::MOD`]、[`testfluid::MOD`]、[`testgen::MOD`]（或者是空的）时，总是装整组 [`OWN_MODS`]：
/// 一个 crate 的场景测试编成一个程序，谁先调都要装出同一份注册表。带了别的模组时只装给的，这样的测试要单独成一个程序，
/// 除非整个程序的测试给的都一样。
pub fn install_test_mods_with(extra: &[&ModDef]) {
    let r = DONE.get_or_init(|| {
        if extra.iter().all(|e| OWN_MODS.iter().any(|o| std::ptr::eq(*e, *o))) {
            return install_mods(&OWN_MODS);
        }
        let mut mods: Vec<&ModDef> = vec![&TEST_A, &TEST_B];
        mods.extend_from_slice(extra);
        install_mods(&mods)
    });
    if let Err(e) = r {
        panic!("装不上测试模组 rmc_test_a、rmc_test_b 和给的模组：{e}");
    }
}

// ---------------- 测试世界 ----------------

/// 测试世界：y < 64 是石头，其余空气；改过的格子和光照记在表里。
#[derive(Default)]
pub struct Flat {
    over: RwLock<HashMap<IVec3, BlockId>>,
    light: HashMap<IVec3, [u8; 2]>,
    /// 哪些区段里有会随机刻的方块（[`View::growing`]，按列、按位）；[`Game::fill_section`] 填。
    grow: HashMap<(i32, i32), u128>,
    /// 地面换成草地：y < 63 是泥土，y = 63 是草方块（动物自然生成要站在草上）。
    pub grass: bool,
}

impl Flat {
    pub fn set(&self, p: IVec3, b: BlockId) {
        self.over.write().unwrap().insert(p, b);
    }

    /// 改某一格的光照（天空光, 方块光）；没改过的是 (15, 0)。
    pub fn set_light(&mut self, p: IVec3, l: [u8; 2]) {
        self.light.insert(p, l);
    }

    fn write(&self, l: Vec<([i32; 3], BlockId)>) {
        self.over.write().unwrap().extend(l.into_iter().map(|(p, b)| (IVec3::from(p), b)));
    }
}

impl View for Flat {
    fn block(&self, p: IVec3) -> BlockId {
        if let Some(&b) = self.over.read().unwrap().get(&p) {
            return b;
        }
        match p.y {
            ..63 if self.grass => block("dirt"),
            63 if self.grass => block("grass_block"),
            ..64 => STONE,
            _ => AIR,
        }
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.light.get(&p).copied().unwrap_or([15, 0])
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.grow.get(&(cx, cz)).copied().unwrap_or(0)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        let over = self.over.read().unwrap();
        let top = over.iter().filter(|(p, b)| p.x == x && p.z == z && **b != AIR).map(|(p, _)| p.y + 1).max();
        top.map_or(64, |t| t.max(64))
    }
    fn blocks_in(&self, cx: i32, cz: i32, want: &dyn Fn(BlockId) -> bool) -> Vec<(IVec3, BlockId)> {
        self.over.read().unwrap().iter().filter(|(p, b)| (p.x >> 4, p.z >> 4) == (cx, cz) && want(**b)).map(|(p, b)| (*p, *b)).collect()
    }
}

/// 物理和射线（`Player::tick`、`sim::collide::pick_block`）看到的测试世界，和 [`View`] 一样。
impl sim::Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        View::block(self, IVec3::new(x, y, z))
    }
    fn column_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
}

/// 按名字取方块的默认状态。
pub fn block(name: &str) -> BlockId {
    install_test_mods();
    world::blocks::reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 按名字取物品。
pub fn stack(name: &str, n: u8) -> Stack {
    install_test_mods();
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

// ---------------- 游戏 ----------------

/// client 那几个事件的触发结果。
#[derive(Debug)]
pub struct Fired {
    pub cancelled: bool,
    pub cmds: Vec<Cmd>,
}

/// 建好的一局：世界、`Level`、`Mobs`、事件总线和一个玩家（站在 (0.5, 64, 0.5)，生存模式，手上身上什么也没有）。
pub struct Game {
    pub world: Flat,
    pub lv: Level,
    pub mobs: Mobs,
    pub hooks: Arc<Hooks>,
    pub player: Player,
    pub held: Slot,
    pub offhand: Slot,
    pub armor: [Slot; 4],
    /// 玩家在潜行（[`Game::sneak`]）。
    pub sneaking: bool,
    /// 受伤、死亡、重生事件的每刻分发用（mod-interaction-events design.md D6）：[`Self::tick`] 每刻分发一次，
    /// [`Self::respawn`] 记下旧玩家。
    pub life: sim::hooks::Life,
    /// 玩家打得着（像 client 里的生存模式，`mob::Env::prey`）。默认 false：生物不会来打。
    pub prey: bool,
    /// 生物打中玩家的记录：(谁, 伤害, 从哪打来的)，[`Self::mob_ticks`] 每刻取走 `mobs.out.hits` 记进来，也照样让玩家受伤。
    pub struck: Vec<(Kind, f32, DVec3)>,
    /// 射中玩家的记录：(原因, 伤害, 从哪打来的)，同 [`Self::struck`]。
    pub shot: Vec<(sim::vitals::Cause, f32, DVec3)>,
}

impl Game {
    /// 用这组模组和规则目录建一局（种子 1）。模组列表通不过启动检查时返回出错信息。
    pub fn new(mods: &[&ModDef], rules: &Path) -> Result<Self, String> {
        Self::with_seed(mods, rules, 1)
    }

    pub fn with_seed(mods: &[&ModDef], rules: &Path, seed: u64) -> Result<Self, String> {
        install_test_mods();
        Ok(Self::start(Arc::new(build(mods, &Env { rules_dir: rules.to_path_buf() })?), seed))
    }

    /// 用调用方自己装好的一套建一局：`hooks` 是装全局注册表那次（`Builder::install`）得到的，不再装测试模组。
    /// 在本 crate 别的取方块的函数之前调（compat-bridge design.md D10）。
    pub fn with_hooks(hooks: Arc<Hooks>, seed: u64) -> Self {
        let _ = DONE.set(Ok(()));
        Self::start(hooks, seed)
    }

    fn start(hooks: Arc<Hooks>, seed: u64) -> Self {
        // 规则整个进程只装一次，别的测试可能在给官方 jar 之前就装好了
        sim::mob::brain_ai::schedule::load();
        let mut lv = Level::new(seed);
        lv.set_hooks(hooks.clone());
        lv.clock = 6000;
        let mut mobs = Mobs::new(seed);
        mobs.set_hooks(hooks.clone());
        let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        Self { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [const { None }; 4], sneaking: false, life: Default::default(), prey: false, struck: Vec::new(), shot: Vec::new() }
    }

    /// 事件里的玩家。
    pub fn actor(&self) -> Actor<'_> {
        Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() }
    }

    /// 生物那边的"玩家这一刻的样子"（位置、手上的东西、天气和时刻取自 `lv`）。
    pub fn env(&self) -> sim::mob::Env {
        let pos = self.player.pos;
        let name = |s: Slot| s.map(|s| s.name());
        sim::mob::Env {
            who: sim::mob::PLAYER,
            pos,
            eye: pos + DVec3::new(0.0, 1.62, 0.0),
            bbox: sim::Aabb::at_feet(pos, 0.6, 1.8),
            seen: true,
            prey: self.prey,
            sneaking: false,
            held: name(self.held.clone()),
            off: name(self.offhand.clone()),
            worn: self.armor.clone().map(name),
            look: self.player.look_vector().as_dvec3(),
            aim: None,
            day: self.lv.clock.rem_euclid(24000) as f64,
            radius: 4,
            rain: self.lv.weather.is_raining(),
            thunder: self.lv.weather.is_thundering(),
            clock: self.lv.clock,
            time: self.lv.time,
        }
    }

    /// 像 client 每刻开始时那样：数一遍生物写进 `lv.census`。
    pub fn census(&mut self) {
        self.mobs.take_census(&mut self.lv);
    }

    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits, &Actor) -> R) -> R {
        let who = Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
        let mut e = Edits::new(&self.world, &mut self.lv);
        let r = f(&mut e, &who);
        e.flush();
        let l = e.finish();
        drop(e);
        self.world.write(l);
        r
    }

    /// 玩家挖掉一格（`Edits::dig`）。被取消是 false。
    pub fn dig(&mut self, p: IVec3) -> bool {
        // 像 `Game::mob_tick`：蜂巢里有谁，挖之前抄给 `Level`
        self.mobs.lend_hives(&mut self.lv, &[self.player.pos, p.as_dvec3()]);
        let dug = self.edit(|e, who| e.dig(p, who));
        self.mobs.take_hives(&mut self.lv);
        dug
    }

    /// 玩家对着 `on` 的顶面放这一叠，物品带着的也还原（`Edits::place_as`、`Edits::unpack`）。
    pub fn place_stack(&mut self, s: Stack, on: IVec3) -> Option<(IVec3, BlockId)> {
        let (p, _) = self.place(s.id, on)?;
        self.edit(|e, _| e.unpack(p, s));
        self.mobs.take_hives(&mut self.lv);
        Some((p, self.world.block(p)))
    }

    /// 玩家对着 `on` 的顶面放 `item`（`Edits::place_as`）。被取消或放不下是 None。
    pub fn place(&mut self, item: BlockId, on: IVec3) -> Option<(IVec3, BlockId)> {
        let u = Use { pos: on, face: sim::place::UP, point: on.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
        self.edit(|e, who| e.place_as(item, u, who))
    }

    /// 爆炸（`Edits::explode`）。
    pub fn explode(&mut self, c: DVec3, power: f32) {
        self.edit(|e, _| e.explode(c, power));
    }

    /// 玩家用刷怪蛋放一只（`Mobs::spawn_egg`）。被取消是 None，否则是生物编号。
    pub fn spawn_egg(&mut self, kind: Kind, pos: DVec3) -> Option<u32> {
        let env = self.env();
        let who = Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
        self.mobs.spawn_egg(&self.world, &env, &who, kind, pos, false)
    }

    /// 生物走 `n` 刻（包括自然生成）。
    pub fn mob_ticks(&mut self, n: u32) {
        for _ in 0..n {
            let env = self.env();
            // 像 client：这一刻的规则和难度先抄给生物（commands-rules D1）
            self.lv.brief_mobs(&mut self.mobs);
            let [feet, legs, chest, head] = self.armor.clone();
            self.mobs.gear = [(sim::mob::PLAYER, [self.held.clone(), self.offhand.clone(), feet, legs, chest, head])].into();
            // 像 client：处理器交出的生物拿走、放回在生物更新之前（mod-interaction-events D11）
            self.mobs.run_level_cmds(&mut self.lv);
            self.mobs.run_effect_cmds(&self.world, &env, &mut self.lv);
            self.mobs.tick(&self.world, &env);
            // 像 `Game::mob_tick`：生物要改世界的当场做（扔东西、炸开、死时起作用的效果）
            let edits = std::mem::take(&mut self.mobs.out.edits);
            if !edits.is_empty() {
                self.edit(|e, _| edits.into_iter().for_each(|f| f(e)));
            }
            // 像 client 的 Camera：打中玩家的在这里结算
            let [hit_effects, shot_effects] = [std::mem::take(&mut self.mobs.out.hit_effects), std::mem::take(&mut self.mobs.out.shot_effects)];
            let mut hit_sounds = std::mem::take(&mut self.mobs.out.hit_sounds);
            let hit_lifts = std::mem::take(&mut self.mobs.out.hit_lifts);
            let (hit_by, shot_by) = (std::mem::take(&mut self.mobs.out.hit_by), std::mem::take(&mut self.mobs.out.shot_by));
            let ignite = std::mem::take(&mut self.mobs.out.ignite);
            self.mobs.out.shot_back.clear();
            for (n, hit) in std::mem::take(&mut self.mobs.out.hits).into_iter().enumerate() {
                if self.hurt_player(sim::vitals::Cause::Mob(hit.0), hit.1) {
                    hit_effects.iter().filter(|e| e.0 == n).for_each(|e| self.player.add_effect(e.1));
                    hit_lifts.iter().filter(|l| l.0 == n).for_each(|l| self.player.throw_up(l.1));
                    self.mobs.out.events.extend(hit_sounds.extract_if(.., |e| e.0 == n).map(|e| e.1));
                    hit_by.iter().filter(|b| b.0 == n).for_each(|b| self.mobs.landed(hit.3, b.1));
                    ignite.iter().filter(|e| e.0 == n).for_each(|e| self.player.ignite(e.1));
                }
                self.struck.push((hit.0, hit.1, hit.2));
            }
            for (n, (cause, damage, from, who)) in std::mem::take(&mut self.mobs.out.shot).into_iter().enumerate() {
                if self.hurt_player(cause, damage) {
                    shot_effects.iter().filter(|e| e.0 == n).for_each(|e| self.player.add_effect(e.1));
                    shot_by.iter().filter(|b| b.0 == n && b.1.owner != 0).for_each(|b| self.mobs.quarrel(who, b.1.owner));
                }
                self.shot.push((cause, damage, from));
            }
        }
    }

    /// 玩家受伤（`Player::hurt_in`，看得到这局的世界）：先同步事件总线。处理器交出的命令在下一次 [`Self::tick`] 里执行。
    pub fn hurt_player(&mut self, cause: sim::vitals::Cause, damage: f32) -> bool {
        self.lv.brief(&mut self.player);
        self.player.sync_bus(&self.lv, self.held.clone(), self.offhand.clone(), self.armor.clone());
        self.player.hurt_in(&self.world, cause, damage)
    }

    /// 杀死编号 `id` 的生物（`by_player` = 玩家杀的），返回掉出来的东西。没有这只时返回空。
    pub fn kill(&mut self, id: u32, by_player: bool) -> Vec<Stack> {
        let Some(i) = self.mobs.find(id) else { return Vec::new() };
        let by = if by_player { sim::mob::PLAYER } else { 0 };
        let from = self.mobs.out.events.len();
        self.mobs.hurt(&self.world, i, f32::MAX, by, None, 0.0);
        let mut out = Vec::new();
        let mut i = from;
        while i < self.mobs.out.events.len() {
            if let Ev::Throw { .. } | Ev::Pop { .. } = self.mobs.out.events[i] {
                match self.mobs.out.events.remove(i) {
                    Ev::Throw { stack, .. } | Ev::Pop { stack, .. } => out.push(stack),
                    _ => unreachable!(),
                }
            } else {
                i += 1;
            }
        }
        out
    }

    fn fire<E: Event>(&mut self, make: impl for<'a> FnOnce(&'a Actor<'a>) -> E::Of<'a>) -> Fired {
        let who = Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
        let mut ev = make(&who);
        let cmds = self.lv.fire::<E>(&self.world, &mut ev);
        Fired { cancelled: ev.cancelled(), cmds }
    }

    /// 左键方块事件（client 在开始挖时触发）。
    pub fn left_click(&mut self, p: IVec3) -> Fired {
        let state = self.world.block(p);
        self.fire::<LeftClickBlock>(|actor| LeftClickBlock { pos: p, state, actor, cancel: false })
    }

    /// 只触发右键方块事件（client 在两只手之前触发），不走后面的方块反应和物品使用。
    pub fn use_item_on_event(&mut self, p: IVec3, face: IVec3) -> Fired {
        let state = self.world.block(p);
        // 点在面的正中间
        let point = p.as_dvec3() + 0.5 + face.as_dvec3() * 0.5;
        self.fire::<UseItemOn>(|actor| UseItemOn { pos: p, state, face, point, inside: false, actor, cancel: false })
    }

    /// 走完整个右键（design.md D13，照 client 的右键和 26.3 `ServerPlayerGameMode#useItemOn`）：右键方块事件 →
    /// （没潜行或两手空）方块的 `use_item_on` → （交给空手处理且是主手）`use_without_item` → 手里物品自己的使用
    /// （比如放方块）。主手、副手各走一遍。`face` 是点到的面（`sim::place` 的方向编号），`point` 是点到的点。
    /// 右键方块事件交出的命令在走完右键以后（事件被取消时就在取消后）用 [`Self::apply`] 执行（像 client 那样），也照样放在返回的
    /// [`Fired`] 里。
    /// 返回右键方块事件的结果。
    pub fn right_click(&mut self, pos: IVec3, face: usize, point: DVec3) -> Fired {
        use sim::uses::{Did, Hand};
        let state = self.world.block(pos);
        let fired = self.fire::<UseItemOn>(|actor| UseItemOn { pos, state, face: sim::place::vec(face), point, inside: false, actor, cancel: false });
        if fired.cancelled {
            // client 的 hooks::fire：取消时处理器交出的命令照样执行
            self.apply(fired.cmds.clone());
            return fired;
        }
        let shift = self.sneaking;
        let u = Use { pos, face, point, inside: false, yaw: self.player.y_rot, pitch: self.player.x_rot, shift };
        // MultiPlayerGameMode.performUseItemOn：潜行且手里有东西时不理会方块自己的反应
        let skip = shift && (self.held.is_some() || self.offhand.is_some());
        let eye = self.player.pos + DVec3::new(0.0, 1.62, 0.0);
        for off in [false, true] {
            let mut held = if off { self.offhand.clone() } else { self.held.clone() };
            let done = self.edit(|e, who| {
                let mut hand = Hand {
                    held: &mut held,
                    creative: false,
                    hungry: true,
                    ate: None,
                    eye,
                    give: Vec::new(),
                    hotbar: (!off).then_some([const { None }; 9]),
                    seated: false,
                    meal: None,
                    bag: None,
                    shift,
                    say: None,
                    hurt: (sim::vitals::Cause::InFire, 0.0),
                    sel: usize::MAX,
                    effects: Vec::new(),
                };
                if !skip && (!off || hand.held.is_some()) && e.use_block(&u, &mut hand) != Did::Pass {
                    return true;
                }
                let Some(s) = hand.held.clone() else { return false };
                if e.use_item_on(&u, &mut hand) != Did::Pass {
                    return true;
                }
                // BlockItem.useOn：放方块；放不下也不再轮到副手（返回 FAIL）
                if world::blocks::reg().as_block(s.id).is_some() {
                    if e.place_as(s.id, u, who).is_some() {
                        hand.spend();
                    }
                    return true;
                }
                false
            });
            if off { self.offhand = held } else { self.held = held }
            if done {
                break;
            }
        }
        // client 把事件交出的命令放进 lv.events，这一刻里执行
        self.apply(fired.cmds.clone());
        fired
    }

    /// 开关潜行（影响 [`Self::right_click`] 和放置）。
    pub fn sneak(&mut self, on: bool) {
        self.sneaking = on;
    }

    /// 世界走 `n` 刻（`Level::tick`：计划刻、随机刻、方块实体……），改动写回测试世界。随机刻在玩家所在区块周围 2 个区块内。
    /// 每刻开头像 client 那样：受伤、死亡、重生事件 → 客户端消息送达 → 玩家每刻事件（mod-interaction-events D6、D12）。
    /// 每刻的四个点（[`Moment`]）和 `game::Game::tick_all` 的先后一样。
    pub fn tick(&mut self, n: u32) {
        for _ in 0..n {
            self.moment(Moment::ServerPre);
            self.before_world();
            self.lv.begin_tick();
            self.moment(Moment::LevelPre);
            self.tick_world();
            self.moment(Moment::LevelPost);
            self.moment(Moment::ServerPost);
        }
    }

    /// 走到一刻里的 `at`。对玩家做的命令照每刻事件的样子放进 `lv.events`，用 [`Self::take_cmds`] 取。
    fn moment(&mut self, at: Moment) {
        let hooks = self.lv.hooks.clone();
        if !hooks.has_moments() {
            return;
        }
        let mut e = Edits::new(&self.world, &mut self.lv);
        let mut players = Alone(&self.player);
        let mut cx = TaskCx { edits: &mut e, mobs: &mut self.mobs, players: &mut players, cmds: Vec::new() };
        hooks.fire_moment(at, &mut cx);
        let cmds = cx.cmds;
        e.flush();
        let l = e.finish();
        drop(e);
        self.world.write(l);
        self.lv.events.extend(cmds.into_iter().map(|(_, c)| Ev::Cmd(c)));
    }

    /// 一刻里 `Level::begin_tick` 之前的事。
    pub(crate) fn before_world(&mut self) {
        self.lv.brief(&mut self.player);
        self.lv.brief_mobs(&mut self.mobs);
        // 像 client 的 hooks::life_tick：这一刻开始时分发受伤、死亡、重生事件（mod-interaction-events D6）
        let hurts = std::mem::take(&mut self.player.hurts);
        let mut cmds = self.player.take_bus_cmds();
        cmds.extend({
            let who = Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
            sim::hooks::life_events(&mut self.lv, &self.world, &mut self.life, &who, hurts)
        });
        self.apply(cmds);
        // 再像 client 那样送达客户端消息（D12）、触发玩家每刻事件；交出的命令照 client 的路子以 Event::Cmd 放进
        // lv.events（Game 没有物品栏，测试用 take_cmds 取、要执行的自己 apply）
        let cmds = {
            let who = Actor { player: &self.player, held: self.held.clone(), offhand: self.offhand.clone(), armor: self.armor.clone() };
            sim::hooks::deliver_payloads(&mut self.lv, &self.world, &who)
        };
        self.lv.events.extend(cmds.into_iter().map(Ev::Cmd));
        let f = self.player_tick(self.lv.time);
        self.lv.events.extend(f.cmds.into_iter().map(Ev::Cmd));
        // 生物命令最迟在下一刻的生物更新之前生效；tick 不走生物更新，在这里做掉（mod-interaction-events D11）
        self.mobs.run_level_cmds(&mut self.lv);
        let env = self.env();
        self.mobs.run_effect_cmds(&self.world, &env, &mut self.lv);
    }

    /// 一刻里 `Level::begin_tick` 之后的事。
    pub(crate) fn tick_world(&mut self) {
        let center = self.player.pos.floor().as_ivec3();
        let l = self.lv.tick_world(&self.world, &[center], 2);
        self.world.write(l);
    }

    /// 把区段 `section`（区段坐标：x、y、z 各除以 16）的 16×16×16 格全部填成 `state`；这个区段算作有随机刻的方块。
    pub fn fill_section(&mut self, section: IVec3, state: BlockId) {
        let o = section * 16;
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    self.world.set(o + IVec3::new(x, y, z), state);
                }
            }
        }
        *self.world.grow.entry((section.x, section.z)).or_default() |= 1u128 << section.y;
    }

    /// 玩家按着 `keys` 走 `n` 刻（`Player::tick` 的移动和碰撞，在测试世界里），朝向用 `player.y_rot`。
    pub fn walk(&mut self, keys: sim::player::Keys, n: u32) {
        let opts = sim::player::Options::default();
        for _ in 0..n {
            self.lv.brief(&mut self.player);
            self.player.tick(&self.world, keys, &opts);
        }
    }

    /// `lv.events` 里到现在为止发出的声音：(声音名, 位置)。
    pub fn sounds(&self) -> Vec<(String, DVec3)> {
        self.lv.events.iter().filter_map(|e| if let Ev::Sound { name, pos, .. } = e { Some((name.clone(), *pos)) } else { None }).collect()
    }

    /// 使用物品事件（没指着方块时右键）。手里没东西时返回 None。
    pub fn use_item(&mut self, off: bool) -> Option<Fired> {
        let item = if off { self.offhand.clone() } else { self.held.clone() }?;
        Some(self.fire::<UseItem>(|actor| UseItem { off, item, actor, cancel: false }))
    }

    /// 玩家每刻事件。
    pub fn player_tick(&mut self, tick: u64) -> Fired {
        self.fire::<PlayerTick>(|actor| PlayerTick { actor, tick })
    }

    /// 取出 sim 里触发的事件交给玩家的命令（`lv.events` 和 `mobs.out.events` 里的 `Event::Cmd`），其余事件留着。
    pub fn take_cmds(&mut self) -> Vec<Cmd> {
        let mut out = Vec::new();
        for list in [&mut self.lv.events, &mut self.mobs.out.events] {
            let mut rest = Vec::new();
            for e in std::mem::take(list) {
                match e {
                    Ev::Cmd(c) => out.push(c),
                    e => rest.push(e),
                }
            }
            *list = rest;
        }
        out
    }

    /// 像 client 的 `hooks::apply` 那样按顺序执行命令：方块命令和世界、方块实体的 `SetData` 交给 `Edits::run`，
    /// 玩家的 `SetData` 改 [`Self::player`] 的附件，去掉效果、挥手照 client 做；别的玩家命令（给物品、扣血……）不做。
    pub fn apply(&mut self, cmds: Vec<Cmd>) {
        let mut blocks = Vec::new();
        for c in cmds {
            if !c.for_player() {
                blocks.push(c);
                continue;
            }
            if !blocks.is_empty() {
                let list = std::mem::take(&mut blocks);
                self.edit(|e, _| e.run(list));
            }
            match c {
                Cmd::SetData { holder: sim::hooks::Holder::Player, key, value } => {
                    self.player.attachments.set_any(key, &*value.0);
                }
                // 像 client 的 hooks::apply（mod-interaction-events D10）
                Cmd::RemoveEffect(e) => self.player.remove_effect(e),
                Cmd::Swing { offhand } => self.lv.events.push(Ev::Swing { offhand, ticks: 6 }),
                // mod-effects-particles D4、D8
                Cmd::Potion(e, ticks, amp) => self.player.affect(e, ticks, amp),
                Cmd::AddEffect(e) => self.player.add_effect(e),
                Cmd::InstantEffect { effect, amplifier, scale } => self.player.apply_instant(effect, amplifier, scale),
                Cmd::Freeze(n) => self.player.vitals.frozen = n,
                _ => {}
            }
        }
        if !blocks.is_empty() {
            self.edit(|e, _| e.run(blocks));
        }
    }

    /// 玩家死亡后重生（像 client 的 `Camera::respawn`）：换一副新身体站在 (0.5, 64, 0.5)，附件只留标了死后保留的。
    pub fn respawn(&mut self) {
        let mut keep = std::mem::take(&mut self.player.attachments);
        // 重生事件：筛之前留一份旧位置和旧附件，下一刻 tick 触发（mod-interaction-events D6）
        self.lv.forget_player_cmds();
        self.life.respawned(self.player.pos, keep.clone());
        keep.on_death();
        self.player = Player::new(DVec3::new(0.5, 64.0, 0.5), self.player.mode);
        self.player.attachments = keep;
    }

    /// `lv.events` 里掉出来的东西（`Pop` 和 `Throw`）。
    pub fn drops(&self) -> Vec<Stack> {
        self.lv.events.iter().filter_map(|e| if let Ev::Pop { stack, .. } | Ev::Throw { stack, .. } = e { Some(stack.clone()) } else { None }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_dir_removed_on_drop() {
        let d = RulesDir::new();
        let p = d.path().to_path_buf();
        assert!(p.file_name().unwrap().to_str().unwrap().starts_with("rmc-test-"));
        d.write("breakevents.json", "[]");
        assert!(p.join("breakevents.json").exists());
        drop(d);
        assert!(!p.exists());
    }

    #[test]
    fn test_mods_installed() {
        let w = block("rmc_test_a:widget");
        let g = block("rmc_test_b:gadget");
        assert!(w < g, "rmc_test_a 排在 rmc_test_b 前面");
        assert_eq!(stack("rmc_test_a:widget", 1).id, w);
    }

    #[test]
    fn grass_ground() {
        let w = Flat { grass: true, ..Default::default() };
        assert_eq!(w.block(IVec3::new(3, 63, -2)), block("grass_block"));
        assert_eq!(w.block(IVec3::new(3, 62, -2)), block("dirt"));
        assert_eq!(w.block(IVec3::new(3, 64, -2)), AIR);
    }

    #[test]
    fn no_mods_dig_stone_drops_cobblestone() {
        let d = RulesDir::new();
        let mut g = Game::new(&[], d.path()).unwrap();
        g.held = Some(stack("wooden_pickaxe", 1));
        assert!(g.dig(IVec3::new(0, 63, 0)));
        assert_eq!(g.world.block(IVec3::new(0, 63, 0)), AIR);
        let d = g.drops();
        assert_eq!(d.iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>(), [("cobblestone", 1)]);
    }
}
