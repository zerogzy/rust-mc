//! 场景测试：compat-bridge-block-entities、compat-bridge-menus 的全部场景，compat-bridge-seats 除「起来」以外的场景
//! （openspec 变更 compat-bridge-3，specs/ 下同名的三份，design.md D2～D9）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_menus`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 约定：
//! - 测试方块在 `testmod/rmc_test_menus`，手拿什么右键做什么写在它的 `MenusMod.java` 里；
//!   只要"装好了"的用 [`shared`]，要看启动过程、要多装一个模组的用 [`in_child`]；
//! - 世界用 [`Play`] 包着：开局触发世界打开、丢掉时触发世界关闭（照 client 的 `session.rs`），一个测试留下的座位、
//!   Java 对象不会带进下一个；
//! - 打开界面、画、关上照 client 的先后（[`open`]、[`frame`]、[`close`]）；座位照 client 每刻先 `set_riding`、再触发
//!   玩家每刻事件、再看 `riding`（[`step`]）；
//! - 出错和"没接"的日志同一处整个进程只写一次，所以 `bad_clock`、`bad_move`、`bad_screen`、`odd_screen`、`no_screen`、
//!   `bad_stool`、`mob_stool` 各只在一个测试里用；
//! - 期望值来自规格。

mod common;

use common::*;
use glam::{DVec3, IVec3};
use modapi::client::GuiGraphics;
use modapi::client::menu::{MenuPainter, MenuPart, MenuScreens};
use modjar::Jars;
use modtest::Game;
use sim::behavior::{BlockCtx, Plain};
use sim::block_entity::{self, BlockEntityType, Tag};
use sim::hooks::command::Feedback;
use sim::hooks::{Env, LevelLoad, LevelUnload, ModDef, Registrar};
use sim::components::{Comps, load};
use sim::item::{Name, Slot, Stack, live_data};
use sim::level::{BlockEntity, View, kind};
use sim::menu::{MenuLogic, MenuSlot, MenuTypes, SlotAt};
use sim::place::{Edits, UP, Use};
use sim::uses::{Did, Hand, Menu};
use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::blocks::{BlockProps, reg};
use world::log::Capture;
use world::{AIR, BlockId};

/// 测试模组的 modId。
const MOD: &str = "rmc_test_menus";
/// 装不上的测试模组。
const LONELY: &str = "rmc_test_lonely";

/// 放测试方块的格子（测试世界 y < 64 是石头），离玩家几格远。
const P: IVec3 = IVec3::new(5, 64, 5);
/// 规格里 `stool` 的位置。
const STOOL: IVec3 = IVec3::new(0, 64, 0);

// ---------------- 建局和操作 ----------------

/// 一局游戏：建的时候触发世界打开，丢掉时触发世界关闭。
struct Play(Game);

impl Play {
    fn new(s: &Started) -> Self {
        let mut g = game(s);
        // 不占 (0, 64, 0)
        g.player.pos = DVec3::new(2.5, 64.0, 2.5);
        g.player.old_pos = g.player.pos;
        let Game { world, lv, .. } = &mut g;
        lv.fire_world::<LevelLoad>(&*world, |level| LevelLoad { level });
        Self(g)
    }
}

impl Deref for Play {
    type Target = Game;
    fn deref(&self) -> &Game {
        &self.0
    }
}

impl DerefMut for Play {
    fn deref_mut(&mut self) -> &mut Game {
        &mut self.0
    }
}

impl Drop for Play {
    fn drop(&mut self) {
        let Game { world, lv, .. } = &mut self.0;
        lv.fire_world::<LevelUnload>(&*world, |level| LevelUnload { level });
        jvmbridge::set_riding(None);
    }
}

/// 方块状态，`name` 可以带属性。
fn state(name: &str) -> BlockId {
    reg().parse(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}"))
}

/// 测试模组的方块 `name` 的默认状态。
fn ours(name: &str) -> BlockId {
    state(&format!("{MOD}:{name}"))
}

/// `n` 个 `name`。
fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}"))
}

fn cobble(n: u8) -> Stack {
    stack("minecraft:cobblestone", n)
}

/// 内容随 `n` 变的一份补丁。
fn patched(n: usize) -> Comps {
    load(&format!("{{\"minecraft:custom_data\":{{rmc_test:{n}}}}}"))
}

fn dirt(n: u8) -> Stack {
    stack("minecraft:dirt", n)
}

/// 在一次 `Edits` 里做 `f`，改动写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let Game { world, lv, .. } = g;
    let mut e = Edits::new(&*world, lv);
    let r = f(&mut e);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, b) in changed {
        world.set(IVec3::from(p), b);
    }
    r
}

/// 把 `p` 换成 `b`，确认放上的是这种方块。
fn set(g: &mut Game, p: IVec3, b: BlockId) {
    edit(g, |e| e.set(p, b));
    assert!(reg().same_block(g.world.block(p), b), "前提：{p} 应已放上 {}", reg().full_id(b));
}

/// `p` 的方块实体的格子。
fn items(g: &Game, p: IVec3) -> Vec<Slot> {
    g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 应有方块实体")).items.clone()
}

/// 像界面那样改 `p` 的方块实体的第 `i` 格。
fn put(g: &mut Game, p: IVec3, i: usize, s: Stack) {
    edit(g, |e| {
        e.entity(p).items[i] = Some(s);
        e.inventory_changed(p);
    });
}

/// `n` 格里只有 `list` 写的那几格有东西。
fn only(n: usize, list: &[(usize, Stack)]) -> Vec<Slot> {
    let mut v = vec![None; n];
    for (i, s) in list.iter().cloned() {
        v[i] = Some(s);
    }
    v
}

/// 手拿 `held` 对着 `p` 的顶面右键一次方块（主手）。
fn use_block(g: &mut Game, p: IVec3, held: Slot) -> Did {
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
    let eye = eye(g);
    let mut held = held;
    edit(g, |e| {
        let mut hand = Hand {
            held: &mut held,
            creative: false,
            hungry: true,
            ate: None,
            eye,
            give: Vec::new(),
            hotbar: Some([const { None }; 9]),
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        e.use_block(&u, &mut hand)
    })
}

/// 玩家的眼睛。
fn eye(g: &Game) -> DVec3 {
    g.player.pos + DVec3::new(0.0, 1.62, 0.0)
}

/// 手拿木棍右键 `p`，返回方块说的那一句。
fn ask(g: &mut Game, p: IVec3) -> String {
    let log = Capture::start();
    use_block(g, p, Some(stack("minecraft:stick", 1)));
    let mut lines = said(&log.lines());
    assert_eq!(lines.len(), 1, "木棍右键 {p} 应正好说一句，日志：{:#?}", log.lines());
    lines.remove(0)
}

/// 走 `n` 刻进了几次 JVM。
fn upcalls_in(g: &mut Game, n: u32) -> u64 {
    let before = jvmbridge::upcalls();
    g.tick(n);
    jvmbridge::upcalls() - before
}

/// 什么都没放的世界走 `n` 刻进几次 JVM（基线）。
fn idle_upcalls(s: &Started, n: u32) -> u64 {
    upcalls_in(&mut Play::new(s), n)
}

// ---------------- 打开、画、关上界面 ----------------

/// 开着的一个 Java 菜单。
struct Opened {
    menu: Menu,
    logic: Arc<dyn MenuLogic>,
    painter: Arc<dyn MenuPainter>,
    slots: Vec<MenuSlot>,
    /// 界面的宽高。
    size: (i32, i32),
}

/// 空手右键 `p`，应打开菜单 `rmc_test_menus:<name>`，照 client 的先后把界面打开。
fn open(g: &mut Game, p: IVec3, name: &str) -> Opened {
    let id = format!("{MOD}:{name}");
    let did = use_block(g, p, None);
    let Did::Open(menu @ Menu::Mod(at, key)) = did else { panic!("右键 {p} 应打开菜单 {id}，实际是 {did:?}") };
    assert_eq!(at, p, "菜单应对着右键的那一格");
    let types = MenuTypes::of(&g.hooks);
    assert_eq!(types.id(key).map(|i| i.as_str()), Some(id.as_str()), "打开的菜单类型");
    let logic = types.get(key).and_then(|t| t.logic.clone()).expect("Java 的菜单应带 MenuLogic");
    let painter = MenuScreens::get(&g.hooks, key).and_then(|m| m.painter.clone()).expect("登记过的界面应带 MenuPainter");
    let slots = logic.slots().expect("开着的菜单应给得出格子");
    let size = painter.open().expect("登记过的界面应打得开");
    edit(g, |e| e.view(&menu, true));
    Opened { menu, logic, painter, slots, size }
}

/// 关上界面。
fn close(g: &mut Game, o: Opened) {
    o.painter.close();
    edit(g, |e| e.view(&o.menu, false));
}

/// 菜单 45 个格子现在的东西：前 9 个是 `p` 的容器，后 36 个是玩家的（只有 `player` 写的那几个有东西，编号是菜单里的）。
fn menu_slots(g: &Game, p: IVec3, player: &[(usize, Stack)]) -> Vec<Slot> {
    let mut v = items(g, p);
    assert_eq!(v.len(), 9, "前提：容器是 9 格");
    v.extend([const { None }; 36]);
    for (i, s) in player.iter().cloned() {
        v[i] = Some(s);
    }
    v
}

/// 打开 `P` 的 `bin`，Shift 点菜单第 `index` 个格子，照 client 把容器那几格写回，关上。返回搬完以后的 45 格。
fn shift_bin(g: &mut Game, index: usize, player: &[(usize, Stack)]) -> Vec<Slot> {
    let o = open(g, P, "bin");
    let mut slots = menu_slots(g, P, player);
    o.logic.quick_move(index, &mut slots);
    assert_eq!(slots.len(), 45, "格子数不该变");
    edit(g, |e| {
        e.entity(P).items.clone_from_slice(&slots[..9]);
        e.inventory_changed(P);
    });
    close(g, o);
    assert_eq!(items(g, P), slots[..9], "关上以后引擎里的容器应还是搬完的样子");
    slots
}

/// 记下来的一次画图调用。
#[derive(Clone, Debug, PartialEq)]
enum Call {
    /// 贴图名，(x, y, 宽, 高)，(u, v)，贴图总宽高，颜色。
    Blit(String, [i32; 4], [f32; 2], [i32; 2], u32),
    Sprite(String, [i32; 4], u32),
    /// 文字，(x, y)，颜色，阴影。
    Text(String, [i32; 2], u32, bool),
    /// (x0, y0, x1, y1)，颜色。
    Fill([i32; 4], u32),
    /// 引擎在这里画格子。
    Slots,
}

/// 假的画图接口：窗口 426×240，176×166 的界面居中时左上角在 (125, 37)。译文是"译:"加键，看得出文字是不是翻译过的。
struct Paper(Vec<Call>);

impl GuiGraphics for Paper {
    fn gui_width(&self) -> i32 {
        426
    }
    fn gui_height(&self) -> i32 {
        240
    }
    fn blit(&mut self, texture: &str, x: i32, y: i32, u: f32, v: f32, width: i32, height: i32, texture_width: i32, texture_height: i32, color: u32) {
        self.0.push(Call::Blit(texture.into(), [x, y, width, height], [u, v], [texture_width, texture_height], color));
    }
    fn blit_sprite(&mut self, sprite: &str, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.0.push(Call::Sprite(sprite.into(), [x, y, width, height], color));
    }
    fn text(&mut self, s: &str, x: i32, y: i32, color: u32, shadow: bool) {
        self.0.push(Call::Text(s.into(), [x, y], color, shadow));
    }
    fn text_width(&mut self, s: &str) -> i32 {
        6 * s.chars().count() as i32
    }
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
        self.0.push(Call::Fill([x0, y0, x1, y1], color));
    }
    fn translate(&mut self, key: &str, _args: &[&str]) -> String {
        format!("译:{key}")
    }
}

/// 画一帧：格子下面的 → 引擎的格子 → 格子上面的。
fn frame(o: &Opened) -> Vec<Call> {
    let mut g = Paper(Vec::new());
    o.painter.draw(&mut g, MenuPart::Below { mouse: (0, 0), partial: 0.0 });
    g.0.push(Call::Slots);
    o.painter.draw(&mut g, MenuPart::Above);
    g.0
}

/// 测试模组的界面都先画的背景。
fn background() -> Call {
    Call::Blit(format!("{MOD}:textures/gui/bin.png"), [125, 37, 176, 166], [0.0, 0.0], [256, 256], 0xFFFF_FFFF)
}

// ---------------- 座位 ----------------

/// 空手右键 `p`，应骑上一个实体，返回它的编号。
fn sit(g: &mut Game, p: IVec3) -> i32 {
    match use_block(g, p, None) {
        Did::Ride { entity, pos, at } => {
            assert_eq!(pos, p, "右键的那一格");
            let want = p.as_dvec3() + DVec3::new(0.5, 0.7, 0.5);
            assert!(at.distance(want) < 1e-6, "坐的位置应是 {want}，实际是 {at}");
            entity
        }
        did => panic!("右键 {p} 应骑上实体，实际是 {did:?}"),
    }
}

/// 走一刻，玩家这一刻开始时坐着 `on`；返回走完还坐着哪个。
fn step(g: &mut Game, on: Option<i32>) -> Option<i32> {
    jvmbridge::set_riding(on);
    g.tick(1);
    jvmbridge::riding()
}

// ---------------- 拿到 BlockCtx 的探针模组 ----------------
//
// `MenuLogic::still_valid` 要一个 `BlockCtx`，只有方块行为和方块实体的回调里拿得到。所以另装一个 Rust 写的模组，
// 它的方块 `probe` 每刻把 [`JOB`] 里的事做掉，正好也是 client 每刻问一次的样子。

type Job = Box<dyn FnOnce(&mut BlockCtx)>;

thread_local! {
    static JOB: RefCell<Option<Job>> = const { RefCell::new(None) };
}

static PROBE: ModDef = ModDef { id: "rmc_test_probe", deps: &[], init: init_probe };
/// 放 `probe` 的格子。
const PROBE_AT: IVec3 = IVec3::new(-5, 64, -5);

fn init_probe(r: &mut Registrar) {
    let k = r.block("probe", BlockProps::of(), Plain);
    r.block_entity("probe", BlockEntityType::new(vec![k], 9, "rmc_test_probe.probe").ticker(run_job));
}

fn run_job(c: &mut BlockCtx, _: IVec3, _: BlockId) {
    if let Some(f) = JOB.take() {
        f(c);
    }
}

/// 同 [`start`]，桥装的模组后面再接上 [`PROBE`]，在 `PROBE_AT` 放好探针。
fn start_with_probe(dir: &Path) -> (Started, Play) {
    copy_test_jar(&subdir(dir, "mods"), MOD);
    let log = Capture::start();
    let mut jars = Jars::scan(&dir.join("mods")).expect("扫模组目录");
    let bridged = jvmbridge::load(&mut jars, &[], &options());
    let ids: Vec<&str> = bridged.iter().map(|m| m.id).collect();
    jars.check(&ids, &[]);
    modjar::install(jars).expect("装 jar 表");
    let mut mods = bridged.clone();
    mods.push(&PROBE);
    let hooks = modlist::start_with(Some(&[]), &mods, &Env { rules_dir: subdir(dir, "rules") }).unwrap_or_else(|e| panic!("启动失败：{e}"));
    hooks.load_configs(&subdir(dir, "config")).unwrap_or_else(|e| panic!("加载配置失败：{e}"));
    let s = Started { bridged, hooks: Arc::new(hooks), log: log.lines() };
    let mut g = Play::new(&s);
    set(&mut g, PROBE_AT, state("rmc_test_probe:probe"));
    (s, g)
}

/// 走一刻，在这一刻里问 `o` 还能不能开着。
fn still_valid_next_tick(g: &mut Game, o: &Opened) -> bool {
    let answer = Rc::new(Cell::new(None));
    let (out, logic, eye) = (answer.clone(), o.logic.clone(), eye(g));
    let job: Job = Box::new(move |c: &mut BlockCtx| out.set(Some(logic.still_valid(c, eye, false))));
    JOB.set(Some(job));
    g.tick(1);
    answer.get().expect("前提：探针这一刻应走到")
}

// ================ compat-bridge-block-entities ================

// compat-bridge-block-entities / 方块实体类型 / 注册上
#[test]
fn bin_type_is_registered() {
    let (s, _l) = shared(MOD);
    let t = block_entity::of_state(ours("bin")).unwrap_or_else(|| panic!("bin 应带方块实体，启动日志：{:#?}", s.log));
    assert_eq!(t.id.as_str(), "rmc_test_menus:bin");
    assert_eq!((t.ty.slots, t.ty.title), (9, "rmc_test_menus.container.bin"));
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    assert_eq!(items(&g, P), vec![None; 9], "放下以后应有 9 个空格子");
}

// compat-bridge-block-entities / 方块实体类型 / 列在类型里但不带
#[test]
fn listed_block_without_entity() {
    let (s, _l) = shared(MOD);
    assert!(block_entity::of_state(ours("plain")).is_none(), "plain 不是 EntityBlock，不该带方块实体");
    let mut g = Play::new(s);
    set(&mut g, P, ours("plain"));
    assert!(!g.lv.entities.contains_key(&P), "放下的 plain 不该有方块实体");
}

// compat-bridge-block-entities / 方块实体类型 / 类型没有列出方块
#[test]
fn unlisted_block_skips_the_mod() {
    let stderr = in_child("unlisted_block_skips_the_mod", |dir| {
        let mods = subdir(dir, "mods");
        copy_test_jar(&mods, LONELY);
        copy_test_jar(&mods, MOD);
        let s = start(dir);
        let ids: Vec<&str> = s.bridged.iter().map(|m| m.id).collect();
        assert_eq!(ids, [MOD], "只有 {LONELY} 装不上，日志：{:#?}", s.log);
        assert_eq!(reg().default_of("rmc_test_lonely:listed"), None, "没装上的模组不该留下方块");
        assert!(block_entity::of_state(ours("bin")).is_some(), "别的模组应照常");
        assert_eq!(count_lines(&s.log, &["rmc_test_lonely:lonely"]), 1, "应有一条日志含这个方块的 id：{:#?}", s.log);
    });
    let Some(lines) = stderr else { return };
    let errors = lines.iter().filter(|l| l.starts_with("错误：") && l.contains(LONELY)).count();
    assert_eq!(errors, 1, "应是一条错误，子进程的 stderr：{lines:#?}");
}

// compat-bridge-block-entities / 格子和引擎是同一份 / Java 读到界面放进去的
#[test]
fn java_reads_what_the_screen_put() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    // 先让 Java 看一次空的，后面读到的才不会是第一次抄进去的
    assert_eq!(ask(&mut g, P), "bin");
    put(&mut g, P, 3, cobble(5));
    assert_eq!(ask(&mut g, P), "bin 3:minecraft:cobblestone*5");
}

// compat-bridge-block-entities / 格子和引擎是同一份 / Java 写的引擎看得到
#[test]
fn engine_sees_what_java_wrote() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    put(&mut g, P, 0, cobble(5));
    use_block(&mut g, P, Some(stack("minecraft:bowl", 1)));
    assert_eq!(items(&g, P), only(9, &[(0, cobble(3)), (8, cobble(2))]));
}

// compat-bridge-block-entities / 格子和引擎是同一份 / 起过名字的物品挪一格
// item-data / 兼容桥不留数据 / 从 Java 走一圈
#[test]
fn named_item_keeps_its_name_when_moved() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let sword = Stack { damage: 7, ..stack("minecraft:iron_sword", 1) }.with_title(Name::new("小刀")).with_comps(patched(1));
    // 没动过的格子也要原样不变，包括名字
    let other = cobble(6).with_title(Name::new("别动"));
    put(&mut g, P, 0, sword.clone());
    put(&mut g, P, 5, other.clone());
    use_block(&mut g, P, Some(stack("minecraft:diamond", 1)));
    let now = items(&g, P);
    assert_eq!(now, only(9, &[(1, sword), (5, other)]));
    let moved = now[1].clone().expect("第 1 格应有东西");
    assert_eq!((moved.name(), moved.title().as_str(), moved.damage), ("iron_sword", "小刀", 7));
}

// item-data / 兼容桥不留数据 / Java 不用了就释放
#[test]
fn java_lets_go_of_item_data() {
    in_child("java_lets_go_of_item_data", |dir| {
        const BENCH: &str = "rmc_test_bench";
        // 每个 27 格，一共 1026 件
        const CHESTS: usize = 38;
        copy_test_jar(&subdir(dir, "mods"), BENCH);
        let s = start(dir);
        let mut g = Play::new(&s);
        let at = |i: usize| IVec3::new(5 + i as i32 % 8, 64, 5 + i as i32 / 8);
        (0..CHESTS).for_each(|i| set(&mut g, at(i), state(&format!("{BENCH}:chest"))));
        g.tick(2);
        let base = live_data();
        let upcalls = jvmbridge::upcalls();
        for round in 0..3 {
            for (chest, i) in (0..CHESTS).flat_map(|c| (0..27).map(move |i| (c, i))) {
                let n = (round * CHESTS + chest) * 27 + i;
                put(&mut g, at(chest), i, cobble(1).with_title(Name::new(&format!("第 {n} 件"))).with_comps(patched(n)));
            }
            g.tick(3);
            assert!(live_data().data >= base.data + CHESTS * 27, "前提：每件的数据都不一样");
        }
        // 多的一次是测试模组听的 PlayerTickEvent
        assert_eq!(jvmbridge::upcalls() - upcalls, 3 * 3 * (CHESTS as u64 + 1), "前提：每个方块实体每刻读一遍");
        for c in 0..CHESTS {
            edit(&mut g, |e| {
                e.entity(at(c)).items.fill(None);
                e.inventory_changed(at(c));
            });
        }
        g.tick(2);
        let end = Instant::now() + Duration::from_secs(5);
        while live_data() != base && Instant::now() < end {
            use_block(&mut g, at(0), None);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(live_data(), base, "5 秒以内应回到开始之前");
    });
}

// item-data / 兼容桥不留数据 / Java 不用了就释放（引擎拆箱后不再走刻）
#[test]
fn removing_java_chest_releases_item_data() {
    in_child("removing_java_chest_releases_item_data", |dir| {
        const BENCH: &str = "rmc_test_bench";
        copy_test_jar(&subdir(dir, "mods"), BENCH);
        let s = start(dir);
        let mut g = Play::new(&s);
        let chest = state(&format!("{BENCH}:chest"));
        let gc = P - IVec3::X;
        set(&mut g, P, chest);
        set(&mut g, gc, chest);
        let base = live_data();

        put(&mut g, P, 0, cobble(1).with_title(Name::new("拆箱前读过的圆石")));
        assert_eq!(live_data().data, base.data + 1, "前提：箱里的圆石带着一条物品数据");
        let upcalls = jvmbridge::upcalls();
        g.tick(1);
        assert_eq!(jvmbridge::upcalls() - upcalls, 3, "前提：两个箱子各走一刻，外加一次玩家每刻事件");

        set(&mut g, P, AIR);
        assert!(!g.lv.entities.contains_key(&P), "前提：引擎已移除原箱子的方块实体");
        g.lv.events.clear(); // 丢掉拆箱产生的掉落事件持有的物品。

        // 世界保持开启，只用邻格请求回收，不再走刻让 Java 重读原位置。
        let end = Instant::now() + Duration::from_secs(5);
        while live_data() != base && Instant::now() < end {
            use_block(&mut g, gc, None);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(live_data(), base, "引擎拆箱后，Java 缓存应放开物品数据");
    });
}

/// 先让 Java 缓存一只有东西的箱子，再走真正的世界命令入口。
fn command_with_cached_java_chest(line: &str, expected: BlockId) {
    let (s, _l) = shared(MOD);
    let mut t = table::Table::new(s);
    let p = table::AT;
    let chest = "rmc_test_menus:lifecycle_chest";
    t.put(p, chest);
    game::access::edit(&mut t.w, &mut t.g.lv, |e| {
        e.entity(p).items[0] = Some(cobble(5));
    });
    assert_eq!(t.ask(chest), ["箱子读到 5 个，第 1 次"], "前提：Java 已读入箱子里的物品");
    t.g.lv.events.clear();
    t.g.set_world_allow_commands(true);

    let log = Capture::start();
    let feedback = t.g.run_line(line, &mut t.w);
    assert!(matches!(feedback.as_slice(), [Feedback::Success(_)]), "命令应成功：{feedback:?}");
    assert_eq!(t.block(p), expected, "命令应替换原来箱子所在的方块");
    assert!(!t.g.lv.entities.contains_key(&p), "命令应清掉引擎里的箱子方块实体");
    assert!(
        !t.g.lv.events.iter().any(|e| matches!(e, sim::level::Event::Pop { .. } | sim::level::Event::Throw { .. })),
        "箱里的东西不应掉出来",
    );
    assert_eq!(said(&log.lines()), ["箱子已移除"], "命令结束前应通知 Java 移除箱子一次");
}

#[test]
fn strict_setblock_removes_cached_java_chest() {
    command_with_cached_java_chest("/setblock 2 64 2 minecraft:air strict", AIR);
}

#[test]
fn clone_clears_cached_java_chest_at_destination() {
    // 平地的 y=63 是石头，复制到放箱子的那一格。
    command_with_cached_java_chest("/clone 2 63 2 2 63 2 2 64 2", world::STONE);
}

#[test]
fn unavailable_read_keeps_cached_java_chest() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    let chest = ours("lifecycle_chest");
    set(&mut g, P, chest);
    put(&mut g, P, 0, cobble(5));
    let log = Capture::start();
    use_block(&mut g, P, None);
    assert_eq!(said(&log.lines()), ["箱子读到 5 个，第 1 次"], "前提：有读权限的回调能读到箱子");

    set(&mut g, P + IVec3::Y, world::STONE);
    assert_eq!(g.world.block(P), chest, "箱子仍在原地");
    assert_eq!(items(&g, P), only(27, &[(0, cobble(5))]));
    use_block(&mut g, P, None);
    assert_eq!(
        said(&log.lines()),
        ["箱子读到 5 个，第 1 次", "只读回调没有读到箱子", "箱子读到 5 个，第 2 次"],
        "只读回调应返回空，下一次能读时应接着用原来的 Java 对象",
    );
}

#[test]
fn java_replacement_calls_set_removed_once() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("lifecycle_chest"));
    let log = Capture::start();
    // 剪刀回调先读自己的箱子，再从 Java 里换成另一种带方块实体的方块。
    use_block(&mut g, P, Some(stack("minecraft:shears", 1)));
    assert_eq!(g.world.block(P), ours("clock"), "Java 应已换上计时方块");
    assert_eq!(said(&log.lines()), ["箱子已移除"], "同一次替换只应调用旧箱子的 setRemoved 一次");
}

// compat-bridge-block-entities / 格子和引擎是同一份 / 先撒东西再拆方块不会多出来
#[test]
fn drop_contents_then_break_drops_once() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    put(&mut g, P, 2, cobble(5));
    g.lv.events.clear();
    use_block(&mut g, P, Some(stack("minecraft:shears", 1)));
    assert_eq!(g.world.block(P), AIR, "那一格应换成了空气");
    let drops = g.drops();
    let n: u32 = drops.iter().filter(|d| d.id == cobble(1).id).map(|d| d.count as u32).sum();
    assert_eq!(n, 5, "掉出来的圆石一共 5 个，实际掉了 {drops:?}");
}

// compat-bridge-block-entities / 自己的数据和存档 / 存了再读
#[test]
fn data_survives_save_and_load() {
    let (s, _l) = shared(MOD);
    let clock = ours("clock");
    let (items, saved) = {
        let mut g = Play::new(s);
        set(&mut g, P, clock);
        // label 和 more 里的 deep 换成不是默认的值
        use_block(&mut g, P, Some(stack("minecraft:bowl", 1)));
        g.tick(10);
        let be = &g.lv.entities[&P];
        let tag = be.extra.save().expect("调过 setChanged，应有要存的数据");
        // 真的过一遍文字，像写进文件再读出来
        (be.items.clone(), serde_json::to_string(&tag).expect("应写得成 json"))
    };

    // 照 client 的 save.rs 读档：按方块建一份新的数据再读进去
    let mut g = Play::new(s);
    let mut extra = block_entity::fresh_extra(clock);
    extra.load(&serde_json::from_str::<Tag>(&saved).expect("应读得回来"));
    g.world.set(P, clock);
    g.lv.restore(P, kind(clock), BlockEntity { items, extra, ..Default::default() });
    g.lv.adopt(P, clock);
    // loose 不存，是新的
    assert_eq!(ask(&mut g, P), "clock ticks=10 loose=0 label=改过 \"的\" deep=42", "存档内容：{saved}");
    g.tick(1);
    assert_eq!(ask(&mut g, P), "clock ticks=11 loose=1 label=改过 \"的\" deep=42", "读档以后应接着走");
}

// compat-bridge-block-entities / 自己的数据和存档 / 没存的字段接着用
#[test]
fn unsaved_field_lives_with_the_block() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("clock"));
    g.tick(10);
    assert_eq!(ask(&mut g, P), "clock ticks=10 loose=10 label=new deep=0");
}

// compat-bridge-block-entities / 自己的数据和存档 / 挖掉重放
#[test]
fn replaced_block_starts_fresh() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    let clock = ours("clock");
    set(&mut g, P, clock);
    g.tick(10);
    assert_eq!(ask(&mut g, P), "clock ticks=10 loose=10 label=new deep=0", "前提：挖之前 ticks 是 10");
    assert!(g.dig(P), "应挖得掉");
    assert_eq!(g.place(clock, P - IVec3::Y).map(|r| r.0), Some(P), "应放得回同一格");
    g.tick(1);
    assert_eq!(ask(&mut g, P), "clock ticks=1 loose=1 label=new deep=0");
}

// compat-bridge-block-entities / 每刻回调 / 每刻一次
#[test]
fn ticker_runs_once_per_tick() {
    let (s, _l) = shared(MOD);
    let base = idle_upcalls(s, 10);
    let mut g = Play::new(s);
    set(&mut g, P, ours("clock"));
    assert_eq!(upcalls_in(&mut g, 10), base + 10, "每刻应只多进一次 JVM");
    assert_eq!(ask(&mut g, P), "clock ticks=10 loose=10 label=new deep=0");
}

// compat-bridge-block-entities / 每刻回调 / 没有回调的不进
#[test]
fn block_without_ticker_stays_out_of_jvm() {
    let (s, _l) = shared(MOD);
    let base = idle_upcalls(s, 10);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    assert_eq!(upcalls_in(&mut g, 10), base, "bin 没有每刻回调，不该进 JVM");
}

// compat-bridge-block-entities / 物品能力 / 漏斗放进去
#[test]
fn hopper_moves_items() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    let (top, hopper) = (P + IVec3::Y, state("minecraft:hopper[facing=down,enabled=true]"));
    // bin 登记的处理器一格也没有，搬得动说明走的是 Container
    set(&mut g, P, ours("bin"));
    set(&mut g, top, hopper);
    put(&mut g, top, 0, cobble(3));
    g.tick(40);
    let n: u32 = items(&g, P).into_iter().flatten().filter(|i| i.id == cobble(1).id).map(|i| i.count as u32).sum();
    assert_eq!(n, 3, "bin 里应有 3 个圆石：{:?}", items(&g, P));
    assert_eq!(items(&g, top), vec![None; 5], "漏斗应空了");
    let java = ask(&mut g, P);
    assert_eq!(java, "bin 0:minecraft:cobblestone*3", "Java 读到的也应是这些");

    // 需求正文：也能抽出来
    let mut g = Play::new(s);
    set(&mut g, P, hopper);
    set(&mut g, top, ours("bin"));
    put(&mut g, top, 4, dirt(2));
    g.tick(40);
    assert_eq!(items(&g, top), vec![None; 9], "bin 应被抽空了");
    let n: u32 = items(&g, P).into_iter().flatten().map(|i| i.count as u32).sum();
    assert_eq!(n, 2, "漏斗里应有 2 个泥土：{:?}", items(&g, P));
}

// compat-bridge-block-entities / 物品能力 / 不认得的处理器
#[test]
fn unknown_handler_warns() {
    let (s, _l) = shared(MOD);
    assert!(s.bridged.iter().any(|m| m.id == MOD), "模组应装上");
    assert_eq!(count_lines(&s.log, &["rmc_test_menus:clock"]), 1, "应有一条警告含类型 id：{:#?}", s.log);
    // 需求正文：漏斗碰不到它
    let mut g = Play::new(s);
    let top = P + IVec3::Y;
    set(&mut g, P, ours("clock"));
    set(&mut g, top, state("minecraft:hopper[facing=down,enabled=true]"));
    put(&mut g, top, 0, cobble(3));
    g.tick(40);
    assert_eq!(items(&g, top), only(5, &[(0, cobble(3))]), "漏斗里的东西应没动");
}

/// 在 `p` 东边放一个读 `p` 的比较器，再往东放一格红石线；线的信号就是比较器的输出。
fn comparator(g: &mut Game, p: IVec3) {
    set(g, p + IVec3::X, state("minecraft:comparator[facing=west]"));
    set(g, p + IVec3::X * 2, state("minecraft:redstone_wire"));
}

/// [`comparator`] 放的比较器的输出。
fn output(g: &Game, p: IVec3) -> u8 {
    reg().get(g.world.block(p + IVec3::X * 2), "power").expect("比较器东边应是红石线").parse().expect("power 是数字")
}

// compat-bridge-block-entities / 比较器 / 读数来自 Java
#[test]
fn comparator_reads_java() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("meter"));
    comparator(&mut g, P);
    g.tick(5);
    assert_eq!(output(&g, P), 0, "前提：空的时候是 0");
    put(&mut g, P, 0, cobble(7));
    g.tick(5);
    assert_eq!(output(&g, P), 7);
}

// compat-bridge-block-entities / 比较器 / 旧写法读到 0
#[test]
fn old_comparator_signature_reads_zero() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    // 对照：同样摆法的 meter 有输出，下面的 0 才不是比较器没接好
    let other = P + IVec3::Z * 4;
    for (p, name) in [(P, "old_meter"), (other, "meter")] {
        set(&mut g, p, ours(name));
        comparator(&mut g, p);
    }
    for i in 0..9 {
        put(&mut g, P, i, cobble(64));
    }
    put(&mut g, other, 0, cobble(7));
    g.tick(5);
    assert_eq!((output(&g, P), output(&g, other)), (0, 7), "(old_meter, meter)");
}

// compat-bridge-block-entities / 方块实体出错 / 每刻都抛
#[test]
fn throwing_ticker_logs_once_and_keeps_items() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bad_clock"));
    put(&mut g, P, 0, cobble(10));
    let log = Capture::start();
    g.tick(5);
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_menus:bad_clock", "IllegalStateException"]), 1, "应只有一条错误：{lines:#?}");
    // 抛之前挪的照样写回，每刻挪一个，总数不变
    assert_eq!(items(&g, P), only(9, &[(0, cobble(5)), (1, cobble(5))]));
}

// compat-bridge-block-entities / 方块实体出错 /（自查：写回格子时抛了异常，以后照样从引擎重抄）
#[test]
fn throwing_write_back_does_not_freeze_the_copy() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bad_items"));
    let log = Capture::start();
    use_block(&mut g, P, None);
    assert_eq!(count_lines(&log.lines(), &["IllegalStateException"]), 1, "前提：写回时应抛一次");
    drop(log);
    put(&mut g, P, 0, cobble(5));
    assert_eq!(ask(&mut g, P), "bad_items 5", "Java 应看到引擎后来放进去的");
}

// ================ compat-bridge-menus ================

// compat-bridge-menus / 打开菜单 / 箱子菜单
#[test]
fn chest_menu_opens_the_engine_chest_screen() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    let krate = ours("crate");
    set(&mut g, P, krate);
    let menu = Menu::Chest(P, None);
    assert_eq!(use_block(&mut g, P, None), Did::Open(menu), "应打开对着这一格的箱子界面");
    // 箱子界面的排数、标题都来自类型
    let t = block_entity::of_state(krate).expect("crate 应带方块实体");
    assert_eq!((t.ty.slots, t.ty.title), (27, "rmc_test_menus.container.crate"), "三排，标题是方块实体的标题");
    edit(&mut g, |e| e.view(&menu, true));
    edit(&mut g, |e| e.view(&menu, false));
}

// compat-bridge-menus / 打开菜单 / 自己的菜单
#[test]
fn own_menu_opens_with_its_slots() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let o = open(&mut g, P, "bin");
    assert_eq!(o.slots.len(), 45, "格子数");
    let at = |i: usize| (o.slots[i].at, o.slots[i].x, o.slots[i].y);
    assert_eq!(at(0), (SlotAt::Container(0), 62, 17));
    assert_eq!(at(9), (SlotAt::Player(9), 8, 84));
    assert_eq!(at(36), (SlotAt::Player(0), 8, 142));
    // Purpose：3×3、间距 18，背包 27 格，快捷栏 9 格
    assert_eq!(at(8), (SlotAt::Container(8), 98, 53));
    assert_eq!(at(35), (SlotAt::Player(35), 152, 120));
    assert_eq!(at(44), (SlotAt::Player(8), 152, 142));
    close(&mut g, o);
}

// compat-bridge-menus / 打开菜单 / 返回 null
#[test]
fn null_menu_opens_nothing() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("no_menu"));
    let log = Capture::start();
    // 方块自己返回 SUCCESS
    assert_eq!(use_block(&mut g, P, None), Did::Done, "没有界面打开");
    assert_eq!(log.lines(), Vec::<String>::new(), "日志里不该有错误");
}

// compat-bridge-menus / 打开菜单 /（需求正文：菜单类型没有登记过界面）
#[test]
fn menu_without_screen_warns() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("no_screen"));
    let log = Capture::start();
    let did = use_block(&mut g, P, None);
    assert!(!matches!(did, Did::Open(_)), "没有登记界面的菜单不该打开：{did:?}");
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_menus:no_screen"]), 1, "应有一条警告含菜单类型 id：{lines:#?}");
}

// compat-bridge-menus / 格子的规则跑 Java / 收不收
#[test]
fn may_place_is_decided_by_java() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let o = open(&mut g, P, "bin");
    assert!(!o.logic.may_place(8, &dirt(1)), "第 8 格不收泥土");
    assert!(o.logic.may_place(8, &cobble(1)), "第 8 格收圆石");
    assert!(o.logic.may_place(0, &dirt(1)), "别的格子收泥土");
    close(&mut g, o);
}

// compat-bridge-menus / 格子的规则跑 Java / 每格上限
#[test]
fn max_stack_size_is_decided_by_java() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let o = open(&mut g, P, "bin");
    assert_eq!((o.logic.max(7, &cobble(1)), o.logic.max(0, &cobble(1))), (1, 64), "第 7 格和第 0 格");
    close(&mut g, o);
}

// compat-bridge-menus / Shift 点击跑 Java / 容器搬到玩家
#[test]
fn quick_move_from_container_to_player() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    put(&mut g, P, 0, dirt(5));
    // 菜单第 44 个格子是玩家物品栏第 8 格
    assert_eq!(shift_bin(&mut g, 0, &[]), only(45, &[(44, dirt(5))]));
}

// compat-bridge-menus / Shift 点击跑 Java / 先补满再放空格
#[test]
fn quick_move_fills_stacks_first() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    put(&mut g, P, 2, cobble(60));
    assert_eq!(shift_bin(&mut g, 39, &[(39, cobble(10))]), only(45, &[(0, cobble(6)), (2, cobble(64))]));
}

// compat-bridge-menus / Shift 点击跑 Java / 搬不动
#[test]
fn quick_move_with_no_room_changes_nothing() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    for i in 0..7 {
        put(&mut g, P, i, stack("minecraft:stone", 64));
    }
    put(&mut g, P, 7, stack("minecraft:stone", 1));
    let hand = [(36, dirt(5))];
    let before = menu_slots(&g, P, &hand);
    assert_eq!(shift_bin(&mut g, 36, &hand), before);
}

// item-data / 兼容桥不留数据 / 从 Java 走一圈
#[test]
fn shift_click_keeps_item_data() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let sword = Stack { damage: 7, ..stack("minecraft:iron_sword", 1) }.with_title(Name::new("小刀")).with_comps(patched(2));
    put(&mut g, P, 0, sword.clone());
    let after = shift_bin(&mut g, 0, &[]);
    assert_eq!(after.into_iter().flatten().collect::<Vec<_>>(), [sword]);
}

// item-data / 兼容桥不留数据 / Shift 搬走后释放数据
#[test]
fn shift_click_releases_item_data() {
    in_child("shift_click_releases_item_data", |dir| {
        const BENCH: &str = "rmc_test_bench";
        let mods = subdir(dir, "mods");
        copy_test_jar(&mods, MOD);
        copy_test_jar(&mods, BENCH);
        let s = start(dir);
        let mut g = Play::new(&s);
        set(&mut g, P, ours("bin"));
        let gc = P - IVec3::X;
        set(&mut g, gc, state(&format!("{BENCH}:chest")));
        let base = live_data();

        let sword = stack("minecraft:iron_sword", 1).with_title(Name::new("搬走的剑")).with_comps(patched(3));
        put(&mut g, P, 0, sword.clone());
        assert_eq!(live_data().data, base.data + 1, "前提：剑带着一条物品数据");
        let after = shift_bin(&mut g, 0, &[]);
        assert_eq!(after, only(45, &[(44, sword)]), "前提：剑已从容器搬到玩家那边");
        drop(after);

        // 用邻格请求回收，保持世界开启，也不重读或移除刚关上的容器。
        let end = Instant::now() + Duration::from_secs(5);
        while live_data() != base && Instant::now() < end {
            use_block(&mut g, gc, None);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(live_data(), base, "Shift 搬走并丢弃剑后，容器的 Java 缓存应已放开物品数据");
    });
}

// compat-bridge-menus / 还能不能开着 / 方块没了
#[test]
fn still_valid_fails_when_block_is_gone() {
    in_child("still_valid_fails_when_block_is_gone", |dir| {
        let (_s, mut g) = start_with_probe(dir);
        set(&mut g, P, ours("bin"));
        let o = open(&mut g, P, "bin");
        assert!(still_valid_next_tick(&mut g, &o), "前提：方块还在、离得近时应能开着");
        set(&mut g, P, state("minecraft:stone"));
        assert!(!still_valid_next_tick(&mut g, &o), "换成石头以后下一刻应是假");
        close(&mut g, o);
    });
}

// compat-bridge-menus / 还能不能开着 / 走远了
#[test]
fn still_valid_fails_when_player_is_far() {
    in_child("still_valid_fails_when_player_is_far", |dir| {
        let (_s, mut g) = start_with_probe(dir);
        set(&mut g, P, ours("bin"));
        let o = open(&mut g, P, "bin");
        assert!(still_valid_next_tick(&mut g, &o), "前提：离得近时应能开着");
        g.player.pos = P.as_dvec3() + DVec3::new(20.5, 0.0, 0.5);
        assert!(!still_valid_next_tick(&mut g, &o), "离 20 格时下一刻应是假");
        close(&mut g, o);
    });
}

// compat-bridge-menus / 还能不能开着 / 开关各一次
#[test]
fn open_and_close_are_counted_once() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let log = Capture::start();
    let o = open(&mut g, P, "bin");
    assert_eq!(said(&log.lines()), ["bin open"], "打开以后");
    close(&mut g, o);
    g.tick(2);
    assert_eq!(said(&log.lines()), ["bin open", "bin close"], "关上以后");
}

// compat-bridge-menus / 界面由 Java 画 / 画的内容对得上
#[test]
fn screen_is_painted_by_java() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    let o = open(&mut g, P, "bin");
    assert_eq!(o.size, (176, 166), "界面的宽高");
    let before = jvmbridge::upcalls();
    let calls = frame(&o);
    let n = jvmbridge::upcalls() - before;
    let want = [
        background(),
        Call::Text("译:rmc_test_menus.container.bin".into(), [133, 43], 0xFF40_4040, false),
        Call::Slots,
        Call::Fill([135, 107, 155, 112], 0xFF11_2233),
    ];
    assert_eq!(calls, want);
    // 需求正文：每帧进一次 JVM
    assert_eq!(n, 1, "画一帧进 JVM 的次数");
    close(&mut g, o);
}

// compat-bridge-threads / 两条线程不互相挡（design.md D9：客户端另有一个菜单）
#[test]
fn the_client_has_its_own_menu() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bin"));
    put(&mut g, P, 0, cobble(3));
    let o = open(&mut g, P, "bin");
    let same = format!("{:?}", o.slots);
    let (menu, logic, painter) = (o.menu, o.logic.clone(), o.painter.clone());
    let before = menu_slots(&g, P, &[]);
    let mut here = before.clone();
    o.logic.quick_move(0, &mut here);
    assert_ne!(here, before, "前提：搬得动");
    let there = std::thread::spawn(move || {
        jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
        // 引擎开一次界面问两遍格子，一遍在造好界面以后
        assert_eq!(format!("{:?}", logic.slots().expect("客户端应造得出菜单")), same, "两边的格子一样");
        let size = painter.open().expect("客户端应打得开界面");
        let slots = logic.slots().expect("还是那个菜单");
        let o = Opened { menu, logic, painter, slots, size };
        let title = Call::Text("译:rmc_test_menus.container.bin".into(), [133, 43], 0xFF40_4040, false);
        assert!(frame(&o).contains(&title), "标题是服务端那边给的");
        let mut there = before;
        o.logic.quick_move(0, &mut there);
        o.painter.close();
        assert_eq!(frame(&o), [Call::Slots], "关上以后不画了");
        there
    });
    assert_eq!(there.join().expect("客户端线程不该出错"), here, "Shift 点击两边搬得一样");
    assert!(frame(&o).contains(&background()), "客户端关上，服务端的还开着");
    let log = Capture::start();
    close(&mut g, o);
    g.tick(2);
    assert_eq!(said(&log.lines()), ["bin close"], "服务端的到这时才关");
}

// compat-bridge-threads / 两条线程不互相挡（design.md D9：客户端预测里改了方块实体不写回引擎）
#[test]
fn a_predicted_change_to_a_block_entity_is_not_written_back() {
    let (s, _l) = shared(MOD);
    // 拿着碗右键：模组从第 0 格取 2 个放进第 8 格，不看是哪一边
    let click = |client: bool| {
        let mut g = Play::new(s);
        set(&mut g, P, ours("bin"));
        put(&mut g, P, 0, cobble(3));
        let _side = client.then(jvmbridge::predicting);
        use_block(&mut g, P, Some(stack("minecraft:bowl", 1)));
        items(&g, P)
    };
    let there = std::thread::scope(|scope| {
        let t = scope.spawn(|| {
            jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
            click(true)
        });
        t.join().expect("客户端线程不该出错")
    });
    assert_eq!(there, only(9, &[(0, cobble(3))]), "客户端的不动引擎里的格子");
    assert_eq!(click(false), only(9, &[(0, cobble(1)), (8, cobble(2))]), "前提：服务端那一遍真的搬了");
}

// compat-bridge-menus / 界面由 Java 画 / 透明的文字不画
// compat-bridge-menus / 界面由 Java 画 / 没接的画法
//
// 两个场景都要画 odd_screen，"没接"的警告整个进程只写一次，所以放在一个测试里。
#[test]
fn transparent_text_and_missing_calls_are_skipped() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("odd_screen"));
    let o = open(&mut g, P, "odd_screen");
    let log = Capture::start();
    // 用 4210752 画的 "ghost" 不在里面，同一处用不透明的颜色画的 "solid" 在
    let want = [background(), Call::Text("solid".into(), [133, 53], 0xFFFF_FFFF, false), Call::Slots];
    for i in 1..=2 {
        assert_eq!(frame(&o), want, "第 {i} 帧");
    }
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["item"]), 1, "应只有一条警告含画法的名字 item：{lines:#?}");
    close(&mut g, o);
}

// compat-bridge-menus / 菜单和界面出错 / Shift 点击抛异常
#[test]
fn throwing_quick_move_changes_nothing() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bad_move"));
    put(&mut g, P, 0, dirt(5));
    let o = open(&mut g, P, "bad_move");
    let before = menu_slots(&g, P, &[(36, cobble(3))]);
    let log = Capture::start();
    for i in 1..=2 {
        let mut slots = before.clone();
        o.logic.quick_move(0, &mut slots);
        assert_eq!(slots, before, "第 {i} 次点击以后");
    }
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_menus:bad_move", "quickMoveStack", "IllegalStateException"]), 1, "应只有一条错误：{lines:#?}");
    // Java 那边清掉的也不能在后面的回调里写回引擎
    close(&mut g, o);
    assert_eq!(items(&g, P), only(9, &[(0, dirt(5))]), "引擎里的格子应不变");
}

// compat-bridge-menus / 菜单和界面出错 / 画界面抛异常
#[test]
fn throwing_screen_keeps_what_was_painted() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, P, ours("bad_screen"));
    let o = open(&mut g, P, "bad_screen");
    let log = Capture::start();
    for i in 1..=2 {
        assert_eq!(frame(&o), [background(), Call::Slots], "第 {i} 帧应还有背景，而且在格子下面");
    }
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_menus:bad_screen", "IllegalStateException"]), 1, "应有一条错误：{lines:#?}");
    assert_eq!(count_lines(&lines, &["IllegalStateException"]), 1, "只有这一条：{lines:#?}");
    close(&mut g, o);
}

// ================ compat-bridge-seats ================

// compat-bridge-seats / 坐到 Java 的实体上 / 坐下
#[test]
fn right_click_rides_the_seat() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    // sit 里比了位置：(0.5, 64.7, 0.5)
    let seat = sit(&mut g, STOOL);
    assert_eq!(ask(&mut g, STOOL), "seats=1 passengers=1", "实体应在，玩家是它的乘客");
    assert_eq!(step(&mut g, Some(seat)), Some(seat), "走一刻以后应还坐着");
}

// compat-bridge-seats / 坐到 Java 的实体上 / 已经有人坐的不再加
#[test]
fn occupied_stool_adds_no_second_seat() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    let seat = sit(&mut g, STOOL);
    assert_eq!(step(&mut g, Some(seat)), Some(seat));
    assert_eq!(use_block(&mut g, STOOL, None), Did::Done, "再右键的结果应是成功，不再骑一次");
    assert_eq!(ask(&mut g, STOOL), "seats=1 passengers=1", "座位实体还是一个");
}

// compat-bridge-seats / 坐到 Java 的实体上 /（需求正文：LivingEntity 的子类加不进去）
#[test]
fn living_entity_is_refused() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("mob_stool"));
    // 先查一次实体，查找本身要是有只写一次的提示，不算在下面
    assert_eq!(ask(&mut g, STOOL), "seats=0 passengers=0");
    let log = Capture::start();
    assert_eq!(use_block(&mut g, STOOL, None), Did::Done, "加不进去就不该骑上");
    let lines = log.lines();
    assert_eq!(lines.len(), 1, "应正好有一条警告：{lines:#?}");
}

// compat-bridge-seats / 每刻和消失 / 起来以后消失
#[test]
fn seat_disappears_after_getting_up() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    let seat = sit(&mut g, STOOL);
    for i in 1..=5 {
        assert_eq!(step(&mut g, Some(seat)), Some(seat), "第 {i} 刻应还坐着");
        assert_eq!(ask(&mut g, STOOL), "seats=1 passengers=1", "第 {i} 刻实体应在");
    }
    assert_eq!(step(&mut g, None), None);
    assert_eq!(ask(&mut g, STOOL), "seats=0 passengers=0", "起来以后走一刻，实体应没有了");
}

// compat-bridge-seats / 每刻和消失 / 方块没了
#[test]
fn seat_disappears_with_its_block() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    let seat = sit(&mut g, STOOL);
    assert_eq!(step(&mut g, Some(seat)), Some(seat), "前提：方块在时坐得住");
    set(&mut g, STOOL, AIR);
    assert_eq!(step(&mut g, Some(seat)), None, "下一刻玩家应不再坐着");
    // 放回去才问得到这一格里还有没有实体
    set(&mut g, STOOL, ours("stool"));
    assert_eq!(ask(&mut g, STOOL), "seats=0 passengers=0", "实体应没有了");
}

// compat-bridge-seats / 每刻和消失 / 没有实体不进 JVM
#[test]
fn no_seats_no_upcalls() {
    let (s, _l) = shared(MOD);
    let base = idle_upcalls(s, 10);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    assert_eq!(upcalls_in(&mut g, 10), base, "没有座位实体时不该多进");

    // 对照：有实体时每刻多一次，上面的"没多"才算数
    let seat = sit(&mut g, STOOL);
    let before = jvmbridge::upcalls();
    for i in 1..=10 {
        assert_eq!(step(&mut g, Some(seat)), Some(seat), "前提：第 {i} 刻还坐着");
    }
    assert_eq!(jvmbridge::upcalls() - before, base + 10, "有一个实体时每刻一次");

    // 起来、消失以后又不进了
    assert_eq!(step(&mut g, None), None);
    assert_eq!(upcalls_in(&mut g, 10), base, "实体没了以后不该再进");
}

// compat-bridge-seats / 每刻和消失 /（需求正文：换世界时全部清掉）
#[test]
fn seats_are_cleared_with_the_world() {
    let (s, _l) = shared(MOD);
    {
        let mut g = Play::new(s);
        set(&mut g, STOOL, ours("stool"));
        sit(&mut g, STOOL);
        assert_eq!(ask(&mut g, STOOL), "seats=1 passengers=1", "前提：旧世界里有实体");
    }
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("stool"));
    // 一刻都没走，不是实体自己移除的
    assert_eq!(ask(&mut g, STOOL), "seats=0 passengers=0", "新世界里不该有旧世界的实体");
}

// compat-bridge-seats / 实体出错 / tick 抛异常
#[test]
fn throwing_seat_is_removed() {
    let (s, _l) = shared(MOD);
    let mut g = Play::new(s);
    set(&mut g, STOOL, ours("bad_stool"));
    let seat = sit(&mut g, STOOL);
    let log = Capture::start();
    let mut on = Some(seat);
    for _ in 0..3 {
        on = step(&mut g, on);
    }
    let lines = log.lines();
    assert_eq!(on, None, "实体没了，玩家应不再坐着");
    assert_eq!(count_lines(&lines, &["rmc_test_menus:bad_seat", "IllegalStateException"]), 1, "应有一条错误：{lines:#?}");
    assert_eq!(count_lines(&lines, &["rmc_test_menus:bad_seat"]), 1, "只有这一条：{lines:#?}");
    assert_eq!(ask(&mut g, STOOL), "seats=0 passengers=0", "实体应移除了");
}
