//! 场景测试：world-access 里"去掉效果""放声音""生物的拿走和放回"三条需求（openspec 变更 mod-interaction-events，
//! specs/world-access/spec.md；设计见 design.md D10、D11）。
//!
//! 照 design.md D14：用 `modtest::Game`，测试模组是本文件里的 `ModDef` 常量。命令走真实的执行路径：
//! - 去掉效果：处理器在玩家每刻事件（`Game::player_tick`）里交出 `Cmd::RemoveEffect`，交给 `Game::apply`（像 client 的
//!   `hooks::apply`）执行。
//! - 放声音：处理器在右键方块事件里交出 `Cmd::PlaySound`，`Game::right_click` 走完右键后用 `Game::apply` →
//!   `Edits::run` → `Edits::exec` → `Level::sound_at` 执行，声音落在 `lv.events`。
//! - 生物的拿走和放回：右键实体事件在 client 里触发（`client::hooks` 里 `fire::<EntityInteract>`），sim 这一层没有对着生物
//!   右键的入口，所以这里照 client 的做法直接 `lv.fire::<EntityInteract>`（见 [`interact`]），交出的命令同样交给
//!   `Game::apply`：命令先进 `lv.mob_cmds`，`Game::tick` 调 `Mobs::run_level_cmds` 在下一刻的生物更新之前执行。
//!   规格说的"世界推进 1 刻"就是 `Game::tick(1)`。
//!
//! 场景里要的"一只血量 3 的幼年羊"是测试的前提：用 `Mobs::spawn` 放一只幼年羊（这个入口不触发生物生成事件），再把血量
//! 设成 3。
//!
//! cargo 的测试多线程并行跑：处理器的计数和暂存写进 `thread_local!`，每个测试开头清空；处理器在测试自己的线程里同步调用。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir};
use sim::hooks::{Cmd, EntityInteract, LivingDeath, MobDrops, MobSnap, MobSpawn, ModDef, PlayerTick, Prio, Registrar, UseItemOn};
use sim::level::Event as Ev;
use sim::mob::{Kind, Mob};
use sim::vitals::Effect;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use world::Identifier;

// ---------------- 记录 ----------------

thread_local! {
    /// 死亡事件触发了几次。
    static DEATHS: Cell<u32> = const { Cell::new(0) };
    /// 生物掉落事件触发了几次。
    static MOB_DROPS: Cell<u32> = const { Cell::new(0) };
    /// 生物生成事件触发了几次。
    static SPAWNS: Cell<u32> = const { Cell::new(0) };
    /// 右键实体事件里复制下来的那只生物，等右键方块事件里放回去。
    static SNAP: RefCell<Option<Mob>> = const { RefCell::new(None) };
}

fn clear() {
    DEATHS.with(|c| c.set(0));
    MOB_DROPS.with(|c| c.set(0));
    SPAWNS.with(|c| c.set(0));
    SNAP.with(|s| *s.borrow_mut() = None);
}

fn deaths() -> u32 {
    DEATHS.with(Cell::get)
}

fn mob_drops() -> u32 {
    MOB_DROPS.with(Cell::get)
}

fn spawns() -> u32 {
    SPAWNS.with(Cell::get)
}

// ---------------- 测试模组 ----------------

/// 玩家每刻事件里交出"去掉缓慢"。
fn init_remove_slowness(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::RemoveEffect(Effect::Slowness)));
}

static REMOVE_SLOWNESS: ModDef = ModDef { id: "rmc_test_remove_slowness", deps: &[], init: init_remove_slowness };

/// 放声音用的声音 id。
const CHEST_OPEN: &str = "minecraft:block.chest.open";

fn chest_open_cmd(pos: IVec3) -> Cmd {
    Cmd::PlaySound { name: Identifier::parse(CHEST_OPEN).expect("声音 id 合法"), pos: pos.as_dvec3() + DVec3::splat(0.5), volume: 1.0, pitch: 0.5 }
}

/// 右键方块事件里交出一条放声音命令：在被点的那格中心放开箱子的声音，音量 1.0、音高 0.5。
fn init_sound_once(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| ctx.cmd(chest_open_cmd(ev.pos)));
}

static SOUND_ONCE: ModDef = ModDef { id: "rmc_test_sound_once", deps: &[], init: init_sound_once };

/// 右键方块事件里一次交出两条同样的放声音命令。
fn init_sound_twice(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        ctx.cmd(chest_open_cmd(ev.pos));
        ctx.cmd(chest_open_cmd(ev.pos));
    });
}

static SOUND_TWICE: ModDef = ModDef { id: "rmc_test_sound_twice", deps: &[], init: init_sound_twice };

/// 订阅死亡事件和生物掉落事件并计数；右键实体事件里交出拿走这只生物的命令并取消事件。
fn init_take_away(r: &mut Registrar) {
    r.on::<LivingDeath>(Prio::Normal, |_, _| DEATHS.with(|c| c.set(c.get() + 1)));
    r.on::<MobDrops>(Prio::Normal, |_, _| MOB_DROPS.with(|c| c.set(c.get() + 1)));
    r.on::<EntityInteract>(Prio::Normal, |ev, ctx| {
        ctx.cmd(Cmd::RemoveMob(ev.target.id));
        ev.cancel = true;
    });
}

static TAKE_AWAY: ModDef = ModDef { id: "rmc_test_take_away", deps: &[], init: init_take_away };

/// 订阅生物生成事件并计数；右键实体事件里复制被点的生物并交出拿走它的命令；右键方块事件里交出把复制的那只放到被点方块
/// 上面（顶面中心）的命令。
fn init_carry(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |_, _| SPAWNS.with(|c| c.set(c.get() + 1)));
    r.on::<EntityInteract>(Prio::Normal, |ev, ctx| {
        SNAP.with(|s| *s.borrow_mut() = Some(ev.target.clone()));
        ctx.cmd(Cmd::RemoveMob(ev.target.id));
        ev.cancel = true;
    });
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        if let Some(m) = SNAP.with(|s| s.borrow_mut().take()) {
            ctx.cmd(Cmd::AddMob { mob: MobSnap(Arc::new(m)), pos: ev.pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5) });
        }
    });
}

static CARRY: ModDef = ModDef { id: "rmc_test_carry", deps: &[], init: init_carry };

/// 玩家每刻事件里交出"拿走编号 999999 的生物"。
fn init_remove_missing(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| ctx.cmd(Cmd::RemoveMob(MISSING)));
}

const MISSING: u32 = 999_999;

static REMOVE_MISSING: ModDef = ModDef { id: "rmc_test_remove_missing", deps: &[], init: init_remove_missing };

// ---------------- 辅助 ----------------

fn game(mods: &[&ModDef], rules: &RulesDir) -> Game {
    let g = Game::new(mods, rules.path()).expect("建得起来");
    clear();
    g
}

/// 玩家右键编号 `id` 的生物：照 client 的 `hooks::fire::<EntityInteract>` 触发右键实体事件，交出的命令照 client 那样
/// （取消时也照样执行）交给 `Game::apply`。返回事件是否被取消。
fn interact(g: &mut Game, id: u32) -> bool {
    let i = g.mobs.find(id).expect("要右键的生物在世界里");
    let who = sim::hooks::Actor { player: &g.player, held: g.held.clone(), offhand: g.offhand.clone(), armor: g.armor.clone() };
    let mut ev = EntityInteract { actor: &who, target: &g.mobs.list[i], cancel: false };
    let cmds = g.lv.fire::<EntityInteract>(&g.world, &mut ev);
    let cancelled = ev.cancel;
    g.apply(cmds);
    cancelled
}

/// 玩家双手空着右键 `pos` 的顶面中心。
fn right_click_top(g: &mut Game, pos: IVec3) -> modtest::Fired {
    g.right_click(pos, sim::place::UP, pos.as_dvec3() + DVec3::new(0.5, 1.0, 0.5))
}

/// `lv.events` 和 `mobs.out.events` 里掉出来的东西（`Pop`、`Throw`）有几件。
fn dropped(g: &Game) -> usize {
    g.lv.events.iter().chain(g.mobs.out.events.iter()).filter(|e| matches!(e, Ev::Pop { .. } | Ev::Throw { .. })).count()
}

/// `lv.events` 里开箱子声音的 (位置, 音量, 音高)。
fn chest_sounds(g: &Game) -> Vec<(DVec3, f32, f32)> {
    g.lv.events.iter().filter_map(|e| if let Ev::Sound { name, pos, volume, pitch } = e { (name == CHEST_OPEN).then_some((*pos, *volume, *pitch)) } else { None }).collect()
}

fn sheep_count(g: &Game) -> usize {
    g.mobs.list.iter().filter(|m| m.kind == Kind::Sheep).count()
}

/// 世界里每只生物的 (编号, 种类, 位置, 血量, 年龄)，比较"有没有变化"用。
fn mob_state(g: &Game) -> Vec<(u32, Kind, DVec3, f32, i32)> {
    g.mobs.list.iter().map(|m| (m.id, m.kind, m.pos, m.health, m.age)).collect()
}

// ---------------- 去掉效果 ----------------

// world-access / 去掉效果 / 有就去掉
#[test]
fn remove_effect_present() {
    let rules = RulesDir::new();
    let mut g = game(&[&REMOVE_SLOWNESS], &rules);
    // 缓慢 II（等级从 0 数，II 是 1）、还剩 100 刻
    g.player.vitals.effects.push((Effect::Slowness, 100, 1));
    let fired = g.player_tick(1);
    assert_eq!(fired.cmds, vec![Cmd::RemoveEffect(Effect::Slowness)], "处理器应该交出一条去掉缓慢的命令");
    g.apply(fired.cmds);
    assert!(!g.player.vitals.effects.iter().any(|e| e.0 == Effect::Slowness), "去掉缓慢的命令执行后玩家身上不该还有缓慢，现在是 {:?}", g.player.vitals.effects);
}

// world-access / 去掉效果 / 只去掉这一种
#[test]
fn remove_effect_only_that_one() {
    let rules = RulesDir::new();
    let mut g = game(&[&REMOVE_SLOWNESS], &rules);
    g.player.vitals.effects.push((Effect::Slowness, 100, 1));
    g.player.vitals.effects.push((Effect::Haste, 200, 1));
    let fired = g.player_tick(1);
    g.apply(fired.cmds);
    assert!(!g.player.vitals.effects.iter().any(|e| e.0 == Effect::Slowness), "去掉缓慢的命令执行后玩家身上不该还有缓慢，现在是 {:?}", g.player.vitals.effects);
    assert_eq!(g.player.vitals.effects, vec![(Effect::Haste, 200, 1)], "急迫应该原样留着：等级 1（II）、还剩 200 刻");
}

// world-access / 去掉效果 / 没有时什么都不发生
#[test]
fn remove_effect_absent() {
    let rules = RulesDir::new();
    let mut g = game(&[&REMOVE_SLOWNESS], &rules);
    assert!(g.player.vitals.effects.is_empty(), "前提：玩家身上没有效果");
    let health = g.player.vitals.health;
    let fired = g.player_tick(1);
    assert_eq!(fired.cmds, vec![Cmd::RemoveEffect(Effect::Slowness)], "处理器应该交出一条去掉缓慢的命令");
    g.apply(fired.cmds);
    assert!(g.player.vitals.effects.is_empty(), "没有效果时去掉缓慢，玩家身上应该还是没有效果，现在是 {:?}", g.player.vitals.effects);
    // 游戏照常：世界和玩家都能接着走
    g.tick(1);
    g.walk(sim::player::Keys::default(), 1);
    assert!(g.player.vitals.effects.is_empty(), "接着走一刻后玩家身上应该还是没有效果，现在是 {:?}", g.player.vitals.effects);
    assert_eq!(g.player.vitals.health, health, "去掉不存在的效果不该影响血量");
    assert!(g.player.vitals.dead.is_none(), "玩家应该还活着");
}

// ---------------- 放声音 ----------------

// world-access / 放声音 / 放一次
#[test]
fn play_sound_once() {
    let rules = RulesDir::new();
    let mut g = game(&[&SOUND_ONCE], &rules);
    let p = IVec3::new(2, 63, 2);
    assert!(chest_sounds(&g).is_empty(), "前提：右键之前没有开箱子的声音");
    let fired = right_click_top(&mut g, p);
    assert_eq!(fired.cmds.len(), 1, "处理器应该交出一条放声音命令");
    let center = p.as_dvec3() + DVec3::splat(0.5);
    assert_eq!(chest_sounds(&g), vec![(center, 1.0, 0.5)], "右键一次应该放出正好 1 条 {CHEST_OPEN}，位置是那格中心 {center}，音量 1.0、音高 0.5");
}

// world-access / 放声音 / 交两条放两次
#[test]
fn play_sound_twice() {
    let rules = RulesDir::new();
    let mut g = game(&[&SOUND_TWICE], &rules);
    let p = IVec3::new(2, 63, 2);
    assert!(chest_sounds(&g).is_empty(), "前提：右键之前没有开箱子的声音");
    let fired = right_click_top(&mut g, p);
    assert_eq!(fired.cmds.len(), 2, "处理器应该交出两条放声音命令");
    let center = p.as_dvec3() + DVec3::splat(0.5);
    assert_eq!(chest_sounds(&g), vec![(center, 1.0, 0.5); 2], "交两条同样的放声音命令应该放出正好 2 条 {CHEST_OPEN}");
}

// ---------------- 生物的拿走和放回 ----------------

// world-access / 生物的拿走和放回 / 拿走不算死
#[test]
fn remove_mob_not_death() {
    let rules = RulesDir::new();
    let mut g = game(&[&TAKE_AWAY], &rules);
    let id = g.mobs.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 3.5), false, false);
    assert!(!g.mobs.list[g.mobs.find(id).unwrap()].baby(), "前提：是成年羊");
    assert_eq!(sheep_count(&g), 1, "前提：世界里只有这一只羊");
    assert_eq!(dropped(&g), 0, "前提：还没有掉落物");
    assert!(interact(&mut g, id), "处理器应该取消右键实体事件");
    g.tick(1);
    assert!(g.mobs.find(id).is_none(), "推进 1 刻后世界里不该还有这只羊（编号 {id}）");
    assert_eq!(sheep_count(&g), 0, "推进 1 刻后世界里不该还有羊");
    assert_eq!(dropped(&g), 0, "拿走生物不该掉东西");
    assert_eq!(deaths(), 0, "拿走生物不算死，死亡事件不该触发");
    assert_eq!(mob_drops(), 0, "拿走生物不掉东西，生物掉落事件不该触发");
}

// world-access / 生物的拿走和放回 / 放回带着原来的数据
#[test]
fn add_mob_keeps_data() {
    let rules = RulesDir::new();
    let mut g = game(&[&CARRY], &rules);
    let id = g.mobs.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 3.5), true, false);
    let i = g.mobs.find(id).unwrap();
    g.mobs.list[i].health = 3.0;
    let color = g.mobs.list[i].color;
    assert!(g.mobs.list[i].baby(), "前提：是幼年羊");
    let before = sheep_count(&g);
    assert_eq!(before, 1, "前提：世界里只有这一只羊");
    assert!(interact(&mut g, id), "处理器应该取消右键实体事件");
    assert!(SNAP.with(|s| s.borrow().is_some()), "处理器应该复制下被点的羊");
    let block = IVec3::new(2, 63, 2);
    let fired = right_click_top(&mut g, block);
    assert_eq!(fired.cmds.len(), 1, "右键方块事件里应该交出一条放回生物的命令");
    g.tick(1);
    let at = block.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    let found: Vec<&Mob> = g.mobs.list.iter().filter(|m| m.kind == Kind::Sheep && m.pos.distance(at) < 1e-3).collect();
    assert_eq!(found.len(), 1, "推进 1 刻后被点方块上面 {at} 应该正好有一只羊，世界里的羊：{:?}", g.mobs.list.iter().map(|m| (m.id, m.kind, m.pos)).collect::<Vec<_>>());
    let m = found[0];
    assert_eq!(m.health, 3.0, "放回的羊血量应该还是 3");
    assert!(m.baby(), "放回的羊应该还是幼年，现在年龄 {}", m.age);
    assert_eq!(m.color, color, "放回的羊羊毛颜色应该和原来一样");
    assert_ne!(m.id, id, "放回的羊编号应该是新的");
    assert!(g.mobs.find(id).is_none(), "原来那只（编号 {id}）应该已经被拿走");
    assert_eq!(sheep_count(&g), before, "世界里羊的总数应该和拿走之前一样");
    assert_eq!(spawns(), 0, "放回生物不该触发生物生成事件");
}

// world-access / 生物的拿走和放回 / 生物已经不在
#[test]
fn remove_missing_mob_noop() {
    let rules = RulesDir::new();
    let mut g = game(&[&REMOVE_MISSING], &rules);
    g.mobs.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 3.5), false, false);
    g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    assert!(g.mobs.find(MISSING).is_none(), "前提：世界里没有编号 {MISSING}");
    let before = mob_state(&g);
    let fired = g.player_tick(1);
    assert_eq!(fired.cmds, vec![Cmd::RemoveMob(MISSING)], "处理器应该交出一条拿走编号 {MISSING} 的命令");
    g.apply(fired.cmds);
    g.tick(1);
    assert_eq!(mob_state(&g), before, "拿走不存在的编号后世界里的生物不该有任何变化");
    assert_eq!(dropped(&g), 0, "拿走不存在的编号不该掉东西");
    // 游戏照常：再走一刻也没事
    g.tick(1);
    assert_eq!(mob_state(&g), before, "再推进 1 刻世界里的生物也不该有变化");
}

// ================ 读方块实体、整格拿走、摆放并装回方块实体（design.md D8、D9） ================
//
// 约定：
// - 场景前提里的箱子、熔炉直接写进测试世界（`g.world.set`）并把方块实体放进 `lv.entities`，不走放置；
// - 处理器都挂在右键方块事件上，玩家用 `Game::right_click` 空手右键顶面，处理器交出的命令由 `Game::apply` →
//   `Edits::run` → `Edits::exec` 执行（世界命令）；
// - 处理器读到的方块实体、事件计数、要交出的摆放命令都放在本线程的 `thread_local!` 里，`game_be` 开头清空；
// - "世界里没有新的掉落物"用上面的 [`dropped`]（`lv.events`、`mobs.out.events` 里的 `Pop`、`Throw`）。

use modtest::{TEST_A, counter, stack};
use sim::hooks::{BlockBroken, BlockDrops, BreakBlock, PlaceBlock};
use sim::item::Slot;
use sim::level::{BlockEntity, View};
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

thread_local! {
    /// 处理器读到的方块实体：外层 None = 处理器还没读过；内层 None = 读到"没有"。
    static SEEN: RefCell<Option<Option<BlockEntity>>> = const { RefCell::new(None) };
    /// 破坏方块事件触发了几次。
    static BREAKS: Cell<u32> = const { Cell::new(0) };
    /// 掉落事件触发了几次。
    static BLOCK_DROPS: Cell<u32> = const { Cell::new(0) };
    /// 方块被破坏事件触发了几次。
    static BROKEN: Cell<u32> = const { Cell::new(0) };
    /// 放置事件触发了几次。
    static PLACES: Cell<u32> = const { Cell::new(0) };
    /// 搬运处理器（[`MOVE`]）把被点的那格摆到哪：(相对被点那格的偏移, 摆成的状态；None = 和原来一样)。
    static MOVE_TO: Cell<Option<(IVec3, Option<BlockId>)>> = const { Cell::new(None) };
    /// 摆放处理器（[`PLACE`]）要交出的那条摆放命令：(位置, 状态, 内容)。
    static PLACE_CMD: RefCell<Option<(IVec3, BlockId, Option<Arc<BlockEntity>>)>> = const { RefCell::new(None) };
}

fn clear_be() {
    SEEN.with(|s| *s.borrow_mut() = None);
    for c in [&BREAKS, &BLOCK_DROPS, &BROKEN, &PLACES] {
        c.with(|c| c.set(0));
    }
    MOVE_TO.with(|c| c.set(None));
    PLACE_CMD.with(|c| *c.borrow_mut() = None);
}

fn bump(c: &'static std::thread::LocalKey<Cell<u32>>) {
    c.with(|c| c.set(c.get() + 1));
}

fn count(c: &'static std::thread::LocalKey<Cell<u32>>) -> u32 {
    c.with(Cell::get)
}

/// 处理器读到的方块实体；处理器没读过时直接失败。
fn seen() -> Option<BlockEntity> {
    SEEN.with(|s| s.borrow().clone()).expect("处理器应该在右键方块事件里读过方块实体")
}

/// 订阅破坏方块、掉落、方块被破坏、放置四个事件并计数。
fn count_block_events(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |_, _| bump(&BREAKS));
    r.on::<BlockDrops>(Prio::Normal, |_, _| bump(&BLOCK_DROPS));
    r.on::<BlockBroken>(Prio::Normal, |_, _| bump(&BROKEN));
    r.on::<PlaceBlock>(Prio::Normal, |_, _| bump(&PLACES));
}

/// 右键方块事件里读被点那一格的方块实体，记下来；不取消。
fn init_read_be(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        let be = ctx.block_entity(ev.pos).cloned();
        SEEN.with(|s| *s.borrow_mut() = Some(be));
    });
}

static READ_BE: ModDef = ModDef { id: "rmc_test_read_be", deps: &[], init: init_read_be };

/// 右键方块事件里先交出"整格拿走被点那格"，再读那一格的方块实体，记下来；取消事件。
fn init_remove_then_read(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        ctx.cmd(Cmd::RemoveBlock(ev.pos));
        let be = ctx.block_entity(ev.pos).cloned();
        SEEN.with(|s| *s.borrow_mut() = Some(be));
        ev.cancel = true;
    });
}

static REMOVE_THEN_READ: ModDef = ModDef { id: "rmc_test_remove_then_read", deps: &[], init: init_remove_then_read };

/// 计数破坏方块、掉落、方块被破坏、放置事件；右键方块事件里交出"整格拿走被点那格"并取消事件。
fn init_take_block(r: &mut Registrar) {
    count_block_events(r);
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        ctx.cmd(Cmd::RemoveBlock(ev.pos));
        ev.cancel = true;
    });
}

static TAKE_BLOCK: ModDef = ModDef { id: "rmc_test_take_block", deps: &[], init: init_take_block };

/// 计数那四个事件；右键方块事件里读被点那格的方块实体（记下来），交出拿走它的命令，再交出按 [`MOVE_TO`] 在别处摆放、
/// 带上读到的内容的命令；取消事件。
fn init_move(r: &mut Registrar) {
    count_block_events(r);
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        let be = ctx.block_entity(ev.pos).cloned();
        SEEN.with(|s| *s.borrow_mut() = Some(be.clone()));
        let (off, state) = MOVE_TO.with(Cell::get).expect("测试要先设 MOVE_TO");
        ctx.cmd(Cmd::RemoveBlock(ev.pos));
        ctx.cmd(Cmd::SetBlockEntity { pos: ev.pos + off, state: state.unwrap_or(ev.state), entity: be.map(Arc::new) });
        ev.cancel = true;
    });
}

static MOVE: ModDef = ModDef { id: "rmc_test_move", deps: &[], init: init_move };

/// 计数那四个事件；右键方块事件里交出 [`PLACE_CMD`] 里的那条摆放命令（只交一次）并取消事件。
fn init_place(r: &mut Registrar) {
    count_block_events(r);
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        if let Some((pos, state, entity)) = PLACE_CMD.with(|c| c.borrow_mut().take()) {
            ctx.cmd(Cmd::SetBlockEntity { pos, state, entity });
        }
        ev.cancel = true;
    });
}

static PLACE: ModDef = ModDef { id: "rmc_test_place", deps: &[], init: init_place };

/// 建一局并清空本区块的记录。
fn game_be(mods: &[&ModDef], rules: &RulesDir) -> Game {
    let g = game(mods, rules);
    clear_be();
    g
}

/// 按带属性的名字取方块状态；每个写出的属性都要真的取到这个值（`reg().parse` 遇到写错的属性会悄悄忽略）。
fn state(name: &str) -> BlockId {
    modtest::install_test_mods();
    let id = reg().parse(name).unwrap_or_else(|| panic!("注册表里查不到方块状态 {name}"));
    if let Some((_, rest)) = name.split_once('[') {
        for kv in rest.trim_end_matches(']').split(',') {
            let (k, v) = kv.split_once('=').unwrap_or_else(|| panic!("{name} 的属性 {kv} 写错了"));
            assert_eq!(reg().get(id, k), Some(v), "方块状态 {name} 的属性 {k} 应该是 {v}");
        }
    }
    id
}

const CHEST_N: &str = "chest[facing=north,type=single,waterlogged=false]";

/// 27 格的箱子格子：第 0 格 3 个圆石、第 5 格 1 把铁剑，其余空。
fn chest_items() -> Vec<Slot> {
    let mut v = vec![None; 27];
    v[0] = Some(stack("cobblestone", 3));
    v[5] = Some(stack("iron_sword", 1));
    v
}

/// 场景前提：把 `p` 写成 `s`，并在 `lv.entities` 里放上方块实体 `be`。
fn put_with(g: &mut Game, p: IVec3, s: BlockId, be: BlockEntity) {
    g.world.set(p, s);
    g.lv.entities.insert(p, be);
    assert_eq!(g.world.block(p), s, "前提：{p} 是 {}", reg().full_name(s));
}

/// 场景前提：`p` 放一个朝北的单个箱子，第 0 格 3 个圆石、第 5 格 1 把铁剑。
fn chest_at(g: &mut Game, p: IVec3) {
    put_with(g, p, state(CHEST_N), BlockEntity { items: chest_items(), ..Default::default() });
}

/// 空手右键 `p` 的顶面（`Game::right_click`）。
fn click(g: &mut Game, p: IVec3) -> modtest::Fired {
    g.right_click(p, sim::place::UP, p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5))
}

// ---------------- 处理器读方块实体 ----------------

// world-access / 处理器读方块实体 / 箱子里的物品
#[test]
fn read_be_chest_items() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&READ_BE], &rules);
    let p = IVec3::new(3, 64, 0);
    chest_at(&mut g, p);
    click(&mut g, p);
    let be = seen().expect("处理器应该读到箱子的方块实体，读到的是\"没有\"");
    assert_eq!(be.items.len(), 27, "处理器应该读到 27 格");
    assert_eq!(be.items[0], Some(stack("cobblestone", 3)), "第 0 格应该是 3 个圆石");
    assert_eq!(be.items[5], Some(stack("iron_sword", 1)), "第 5 格应该是 1 把铁剑");
    for (i, s) in be.items.iter().enumerate() {
        if i != 0 && i != 5 {
            assert_eq!(*s, None, "第 {i} 格应该是空的");
        }
    }
}

// world-access / 处理器读方块实体 / 没有方块实体的格子
#[test]
fn read_be_none_on_stone() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&READ_BE], &rules);
    let p = IVec3::new(3, 63, 0);
    assert_eq!(g.world.block(p), STONE, "前提：{p} 是石头");
    assert!(!g.lv.entities.contains_key(&p), "前提：{p} 没有方块实体");
    click(&mut g, p);
    assert_eq!(seen(), None, "处理器读石头所在的格子应该读到\"没有\"");
}

// world-access / 处理器读方块实体 / 读到的是命令执行之前的样子
#[test]
fn read_be_before_cmds_run() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&REMOVE_THEN_READ], &rules);
    let p = IVec3::new(3, 64, 0);
    chest_at(&mut g, p);
    let fired = click(&mut g, p);
    assert_eq!(fired.cmds, vec![Cmd::RemoveBlock(p)], "前提：处理器先交出了拿走 {p} 的命令");
    let be = seen().expect("交出拿走命令之后读，应该仍然读到箱子的方块实体");
    assert_eq!(be.items.first().cloned().flatten(), Some(stack("cobblestone", 3)), "交出拿走命令之后读，第 0 格应该仍然是 3 个圆石");
}

// ---------------- 整格拿走 ----------------

// world-access / 整格拿走 / 箱子拿走不掉东西
#[test]
fn remove_block_chest_no_drops() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&TAKE_BLOCK], &rules);
    let p = IVec3::new(3, 64, 0);
    let mut items = vec![None; 27];
    items[0] = Some(stack("cobblestone", 3));
    put_with(&mut g, p, state(CHEST_N), BlockEntity { items, ..Default::default() });
    assert_eq!(dropped(&g), 0, "前提：还没有掉落物");
    let fired = click(&mut g, p);
    assert!(fired.cancelled, "处理器应该取消右键方块事件");
    assert_eq!(g.world.block(p), AIR, "拿走以后 {p} 应该是空气");
    assert!(!g.lv.entities.contains_key(&p), "拿走以后 {p} 不该还有方块实体");
    assert_eq!(dropped(&g), 0, "拿走箱子不该有新的掉落物：{:?}", g.drops());
    assert_eq!(count(&BREAKS), 0, "整格拿走不该触发破坏方块事件");
    assert_eq!(count(&BLOCK_DROPS), 0, "整格拿走不该触发掉落事件");
    assert_eq!(count(&BROKEN), 0, "整格拿走不该触发方块被破坏事件");
}

// world-access / 整格拿走 / 含水的方块留下水
#[test]
fn remove_block_waterlogged_leaves_water() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&TAKE_BLOCK], &rules);
    let p = IVec3::new(3, 64, 0);
    put_with(&mut g, p, state("chest[facing=north,type=single,waterlogged=true]"), BlockEntity { items: vec![None; 27], ..Default::default() });
    click(&mut g, p);
    let water = modtest::block("water");
    assert_eq!(g.world.block(p), water, "拿走含水的箱子以后 {p} 应该是水（水源），现在是 {}", reg().full_name(g.world.block(p)));
}

// world-access / 整格拿走 / 邻居照常更新
#[test]
fn remove_block_updates_neighbors() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&TAKE_BLOCK], &rules);
    // 朝北的大箱子：左半边的另一半在顺时针方向（东），所以左半边在 x = 3、右半边在 x = 4
    let left = IVec3::new(3, 64, 0);
    let right = IVec3::new(4, 64, 0);
    let mut litems = vec![None; 27];
    litems[1] = Some(stack("dirt", 7));
    put_with(&mut g, left, state("chest[facing=north,type=left,waterlogged=false]"), BlockEntity { items: litems, ..Default::default() });
    put_with(&mut g, right, state("chest[facing=north,type=right,waterlogged=false]"), BlockEntity { items: chest_items(), ..Default::default() });
    click(&mut g, left);
    assert_eq!(g.world.block(left), AIR, "拿走以后左半边 {left} 应该是空气");
    assert_eq!(g.world.block(right), state(CHEST_N), "右半边 {right} 应该变成朝北的单个箱子，现在是 {}", reg().full_name(g.world.block(right)));
    let be = g.lv.entities.get(&right).expect("右半边应该还有方块实体");
    assert_eq!(be.items, chest_items(), "右半边里面的物品不该变");
}

// world-access / 整格拿走 / 没有方块实体的方块也能拿走
#[test]
fn remove_block_plain_stone() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&TAKE_BLOCK], &rules);
    let p = IVec3::new(3, 64, 0);
    g.world.set(p, STONE);
    assert!(!g.lv.entities.contains_key(&p), "前提：{p} 的石头没有方块实体");
    click(&mut g, p);
    assert_eq!(g.world.block(p), AIR, "拿走石头以后 {p} 应该是空气");
    assert_eq!(dropped(&g), 0, "拿走石头不该有新的掉落物：{:?}", g.drops());
}

// ---------------- 摆放并装回方块实体 ----------------

// world-access / 摆放并装回方块实体 / 换个地方放回
#[test]
fn set_be_move_elsewhere() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&MOVE], &rules);
    let from = IVec3::new(3, 64, 0);
    let to = IVec3::new(3, 64, 2);
    let east = state("chest[facing=east,type=single,waterlogged=false]");
    MOVE_TO.with(|c| c.set(Some((to - from, Some(east)))));
    chest_at(&mut g, from);
    assert_eq!(g.world.block(to), AIR, "前提：{to} 空着");
    let fired = click(&mut g, from);
    assert_eq!(fired.cmds.len(), 2, "处理器应该交出拿走和摆放两条命令：{:?}", fired.cmds);
    assert_eq!(g.world.block(from), AIR, "原来那格 {from} 应该是空气");
    assert!(!g.lv.entities.contains_key(&from), "原来那格 {from} 不该还有方块实体");
    assert_eq!(g.world.block(to), east, "新的一格 {to} 应该是朝东的箱子，现在是 {}", reg().full_name(g.world.block(to)));
    let be = g.lv.entities.get(&to).expect("新的一格应该有方块实体");
    assert_eq!(be.items.first().cloned().flatten(), Some(stack("cobblestone", 3)), "新的一格第 0 格应该是 3 个圆石");
    assert_eq!(be.items.get(5).cloned().flatten(), Some(stack("iron_sword", 1)), "新的一格第 5 格应该是 1 把铁剑");
    assert_eq!(count(&PLACES), 0, "摆放命令不该触发放置事件");
}

// world-access / 摆放并装回方块实体 / 熔炉的进度保留
#[test]
fn set_be_furnace_progress_kept() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&MOVE], &rules);
    let from = IVec3::new(3, 64, 0);
    let to = IVec3::new(3, 64, 2);
    MOVE_TO.with(|c| c.set(Some((to - from, None))));
    let furnace = state("furnace[facing=north,lit=true]");
    let items = vec![Some(stack("raw_iron", 5)), Some(stack("coal", 3)), Some(stack("iron_ingot", 2))];
    // 熔炉的 data：剩余燃烧、这份燃料总共、烧了多久、要多久
    put_with(&mut g, from, furnace, BlockEntity { items: items.clone(), data: [100, 1600, 50, 200], ..Default::default() });
    click(&mut g, from);
    assert_eq!(g.world.block(to), furnace, "新的一格 {to} 应该是同样的熔炉，现在是 {}", reg().full_name(g.world.block(to)));
    let be = g.lv.entities.get(&to).expect("新的一格应该有熔炉的方块实体");
    assert_eq!(be.data[0], 100, "新的一格的熔炉剩余燃烧应该是 100");
    assert_eq!(be.data[2], 50, "新的一格的熔炉应该已经烧了 50");
    assert_eq!(be.items, items, "新的一格的熔炉里的物品应该和原来一样");
}

// world-access / 摆放并装回方块实体 / 模组附件一起带走
#[test]
fn set_be_attachments_carried() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&TEST_A, &MOVE], &rules);
    let k = counter(&g.hooks);
    let from = IVec3::new(3, 64, 0);
    let to = IVec3::new(3, 64, 2);
    MOVE_TO.with(|c| c.set(Some((to - from, None))));
    chest_at(&mut g, from);
    g.lv.entities.get_mut(&from).expect("前提：箱子有方块实体").attachments.set_data(k, 7);
    click(&mut g, from);
    let got = g.lv.entities.get(&to).and_then(|be| be.attachments.get(k).copied());
    assert_eq!(got, Some(7), "新的一格的方块实体上 rmc_test_a:counter 应该是 7");
}

// world-access / 摆放并装回方块实体 / 没给内容
#[test]
fn set_be_without_content() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&PLACE], &rules);
    let on = IVec3::new(5, 63, -3);
    let p = on + IVec3::Y;
    let chest = state(CHEST_N);
    PLACE_CMD.with(|c| *c.borrow_mut() = Some((p, chest, None)));
    assert_eq!(g.world.block(p), AIR, "前提：{p} 空着");
    click(&mut g, on);
    assert_eq!(g.world.block(p), chest, "{p} 应该是朝北的箱子，现在是 {}", reg().full_name(g.world.block(p)));
    let be = g.lv.entities.get(&p).expect("没给内容时应该是这个方块新建的空方块实体");
    assert_eq!(be.items.len(), 27, "新建的箱子方块实体应该有 27 格");
    assert!(be.items.iter().all(Option::is_none), "27 格都应该是空的：{:?}", be.items);
}

// world-access / 摆放并装回方块实体 / 状态不带方块实体
#[test]
fn set_be_state_without_entity() {
    let rules = RulesDir::new();
    let mut g = game_be(&[&PLACE], &rules);
    let on = IVec3::new(6, 63, -7);
    let p = on + IVec3::Y;
    let content = Arc::new(BlockEntity { items: chest_items(), ..Default::default() });
    PLACE_CMD.with(|c| *c.borrow_mut() = Some((p, STONE, Some(content))));
    assert_eq!(g.world.block(p), AIR, "前提：{p} 空着");
    let log = world::log::Capture::start();
    click(&mut g, on);
    assert_eq!(g.world.block(p), STONE, "{p} 应该是石头，现在是 {}", reg().full_name(g.world.block(p)));
    assert!(!g.lv.entities.contains_key(&p), "{p} 的石头不该有方块实体");
    let at = format!("({},{},{})", p.x, p.y, p.z);
    assert!(log.has(&at), "日志里应该有一条含 {at} 的警告：{:?}", log.lines());
}
