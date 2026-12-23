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
    let who = sim::hooks::Actor { player: &g.player, held: g.held, offhand: g.offhand, armor: g.armor };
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
