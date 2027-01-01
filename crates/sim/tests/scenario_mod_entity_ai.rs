//! 场景测试：mod-entity-ai（openspec 变更 mod-entity-ai，specs/mod-entity-ai/spec.md）里 sim 能断言的场景。
//! 存档、渲染状态的在 client，Waddles 的在 `mods/waddles/tests/scenario/waddles_ai.rs`。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_g`（和 `modtest::testgen::MOD` 同 id、内容不同）。
//!
//! 写法：
//! - 测试模组两个：`modtest::testai::MOD`（`stalker`、`coward`、`brute`、`tinker`）和本文件的 [`TEST_G`]（`rmc_test_g`，
//!   每个选择器场景一种只带那几条 Goal 的生物，见 [`init_g`]）；
//! - 自己写的 Goal 大多是 [`Probe`]：照参数回答 `can_use` 这些，每次 `start`、`tick`、`stop` 按生物编号记进本线程的 [`LOG`]；
//! - 玩家在 (0.5, 64, 0.5)，平地 y < 64 是石头。玩家是创造模式对应 `Game::prey = false`。

use glam::{DVec3, IVec3};
use modtest::testai::{self, BRUTE, COWARD, STALKER, TINKER, TinkerData};
use modtest::{Game, RulesDir, TEST_A, counter};
use sim::hooks::{AttachKey, Cmd, Holder, LivingDeath, ModDef, PlayerTick, Prio, Registrar};
use sim::level::{Event, View};
use sim::mob::ai::{EntityRef, Flags, GoalBehaviour, GoalCtx};
use sim::mob::attributes::{AttributeModifier, ModifierOperation};
use sim::mob::ext::EntityFields;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, EquipmentSlot, Goal, MobCategory};
use sim::mob::{Kind, Mob, Mobs, PLAYER};
use sim::vitals::Cause;
use std::cell::{Cell, RefCell};
use world::{Identifier, STONE};

/// 每个测试先调：装测试用的注册表（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&testai::MOD, &TEST_G]);
}

// ---------------- 测试模组 rmc_test_g ----------------

static TEST_G: ModDef = ModDef { id: "rmc_test_g", deps: &[], init: init_g };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    Start,
    Tick,
    Stop,
    /// 把移动标志禁用了。
    Disable,
}

thread_local! {
    /// 本线程里 [`Probe`] 的调用记录：(生物编号, Goal 的名字, 做了什么, 那只生物的第几刻)。
    static LOG: RefCell<Vec<(u32, &'static str, Did, u32)>> = const { RefCell::new(Vec::new()) };
}

fn log(c: &GoalCtx, name: &'static str, did: Did) {
    LOG.with(|l| l.borrow_mut().push((c.mob().id, name, did, c.tick_count())));
}

/// 照参数办事的 Goal。
struct Probe {
    name: &'static str,
    flags: Flags,
    /// 从生物的第几刻起 `can_use` 为真。
    from: u32,
    /// `can_use` 一共回答几次真。
    uses: u32,
    /// `tick` 了几次以后 `can_continue_to_use` 为假。
    max_ticks: u32,
    interruptable: bool,
    every_tick: bool,
    /// 从生物的第几刻起在 `tick` 里禁用移动标志。
    disable_move_from: Option<u32>,
    ticked: u32,
}

impl Probe {
    /// `can_use`、`can_continue_to_use` 总是真，能打断，隔刻更新。
    fn always(name: &'static str, flags: Flags) -> Self {
        Self { name, flags, from: 0, uses: u32::MAX, max_ticks: u32::MAX, interruptable: true, every_tick: false, disable_move_from: None, ticked: 0 }
    }
}

impl GoalBehaviour for Probe {
    fn flags(&self) -> Flags {
        self.flags
    }
    fn can_use(&mut self, c: &mut GoalCtx) -> bool {
        if c.tick_count() < self.from || self.uses == 0 {
            return false;
        }
        self.uses -= 1;
        true
    }
    fn can_continue_to_use(&mut self, _c: &mut GoalCtx) -> bool {
        self.ticked < self.max_ticks
    }
    fn is_interruptable(&self) -> bool {
        self.interruptable
    }
    fn requires_update_every_tick(&self) -> bool {
        self.every_tick
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.ticked = 0;
        log(c, self.name, Did::Start);
    }
    fn stop(&mut self, c: &mut GoalCtx) {
        log(c, self.name, Did::Stop);
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.ticked += 1;
        log(c, self.name, Did::Tick);
        if self.disable_move_from.is_some_and(|t| c.tick_count() >= t) {
            self.disable_move_from = None;
            c.set_control_flag(Flags::MOVE, false);
            log(c, self.name, Did::Disable);
        }
    }
}

/// 往东走 8 格，只走一次。
struct WalkEast {
    done: bool,
}

impl GoalBehaviour for WalkEast {
    fn flags(&self) -> Flags {
        Flags::MOVE
    }
    fn can_use(&mut self, _c: &mut GoalCtx) -> bool {
        !self.done
    }
    fn can_continue_to_use(&mut self, c: &mut GoalCtx) -> bool {
        !c.navigation_done()
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.done = true;
        let to = c.position() + DVec3::new(8.0, 0.0, 0.0);
        c.move_to(to, 1.0);
        log(c, "WalkEast", Did::Start);
    }
}

/// `start` 里交出命令：脚下那格换成金块。
struct Gild {
    done: bool,
}

impl GoalBehaviour for Gild {
    fn can_use(&mut self, _c: &mut GoalCtx) -> bool {
        !self.done
    }
    fn start(&mut self, c: &mut GoalCtx) {
        self.done = true;
        let below = c.position().floor().as_ivec3() - IVec3::Y;
        c.cmd(Cmd::SetBlock(below, modtest::block("minecraft:gold_block")));
    }
}

/// `counting` 的字段：Goal 的 `tick` 次数。
#[derive(Clone, Debug, Default)]
struct Ticks(u32);

/// 在自己的结构体里数 `tick` 次数，写进字段 [`Ticks`]。
struct CountTicks {
    n: u32,
}

impl GoalBehaviour for CountTicks {
    fn can_use(&mut self, _c: &mut GoalCtx) -> bool {
        true
    }
    fn tick(&mut self, c: &mut GoalCtx) {
        self.n += 1;
        let n = self.n;
        c.data_mut::<Ticks>().expect("counting 声明了字段 Ticks").0 = n;
    }
}

fn init_g(r: &mut Registrar) {
    let mut add = |path: &str, class: EntityClass, attributes: AttributeSupplier| {
        let key = r.entity_type(path, EntityTypeBuilder::of(class.should_drop_loot(false), MobCategory::Creature));
        r.entity_attributes(key, attributes.add(Attribute::MovementSpeed, 0.25));
    };
    let mob = AttributeSupplier::mob;
    let class = EntityClass::animal;

    // Goal 选择器。先登记的先问，所以「正在跑」的那条都登记在前面
    let swap = class()
        .goal(5, Goal::Custom { name: "Low", new: || Box::new(Probe::always("Low", Flags::MOVE)) })
        .goal(2, Goal::Custom { name: "High", new: || Box::new(Probe { from: 10, ..Probe::always("High", Flags::MOVE) }) });
    add("swap", swap, mob());
    let keep = class()
        .goal(2, Goal::Custom { name: "High", new: || Box::new(Probe::always("High", Flags::MOVE)) })
        .goal(5, Goal::Custom { name: "Low", new: || Box::new(Probe::always("Low", Flags::MOVE)) });
    add("keep", keep, mob());
    let stubborn = class()
        .goal(5, Goal::Custom { name: "Low", new: || Box::new(Probe { interruptable: false, ..Probe::always("Low", Flags::MOVE) }) })
        .goal(2, Goal::Custom { name: "High", new: || Box::new(Probe::always("High", Flags::MOVE)) });
    add("stubborn", stubborn, mob());
    let both = class()
        .goal(1, Goal::Custom { name: "Move", new: || Box::new(Probe::always("Move", Flags::MOVE)) })
        .goal(2, Goal::Custom { name: "Look", new: || Box::new(Probe::always("Look", Flags::LOOK)) });
    add("both", both, mob());
    let brief = class().goal(1, Goal::Custom { name: "Brief", new: || Box::new(Probe { uses: 1, max_ticks: 3, ..Probe::always("Brief", Flags::MOVE) }) });
    add("brief", brief, mob());
    let cadence = class()
        .goal(1, Goal::Custom { name: "Every", new: || Box::new(Probe { every_tick: true, ..Probe::always("Every", Flags::MOVE) }) })
        .goal(1, Goal::Custom { name: "Other", new: || Box::new(Probe::always("Other", Flags::LOOK)) });
    add("cadence", cadence, mob());
    let disabler = class()
        .goal(1, Goal::Custom { name: "Move", new: || Box::new(Probe::always("Move", Flags::MOVE)) })
        .goal(2, Goal::Custom { name: "Disabler", new: || Box::new(Probe { disable_move_from: Some(10), ..Probe::always("Disabler", Flags::LOOK) }) });
    add("disabler", disabler, mob());

    // 模组自己写的 Goal
    add("walker", class().goal(1, Goal::Custom { name: "WalkEast", new: || Box::new(WalkEast { done: false }) }), mob());
    add("gilder", class().goal(1, Goal::Custom { name: "Gild", new: || Box::new(Gild { done: false }) }), mob());
    add("counting", class().goal(1, Goal::Custom { name: "CountTicks", new: || Box::new(CountTicks { n: 0 }) }).fields(EntityFields::of(Ticks::default)), mob());
    add("leaper", class().goal(1, Goal::Other("LeapAtTargetGoal")), mob());

    // 目标选择
    add("avenger", class().target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false }), mob());
    add("forgiver", class().target_goal(1, Goal::HurtByTarget { ignore: &[STALKER], alert_others: false }), mob());
    add("pack", class().target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: true }), mob());

    // 近战攻击
    let hunter = class().goal(1, Goal::MeleeAttack { speed: 1.0, follow_even_if_not_seen: false }).target_goal(1, Goal::NearestAttackableTarget { target: COWARD, must_see: true });
    add("hunter", hunter, AttributeSupplier::monster().add(Attribute::AttackDamage, 3.0));

    // 张望
    add("gazer", class().goal(1, Goal::LookAtPlayer { distance: 8.0 }), mob());
    add("looker", class().goal(1, Goal::RandomLookAround), mob());

    // 属性：攻击伤害基础值 4
    add("fighter", class(), AttributeSupplier::monster().add(Attribute::AttackDamage, 4.0));

    // 能打谁由实体类说：会还手、会近战的一对，只差登记了不打玩家；另一只自己找玩家
    let brawler = || class().goal(1, Goal::MeleeAttack { speed: 1.0, follow_even_if_not_seen: false }).target_goal(1, Goal::HurtByTarget { ignore: &[], alert_others: false });
    let armed = || AttributeSupplier::monster().add(Attribute::AttackDamage, 3.0);
    add("brawler", brawler(), armed());
    add("peaceful", brawler().can_attack(|_, kind| kind.is_some()), armed());
    let seeker = class().target_goal(1, Goal::NearestAttackableTarget { target: "minecraft:player", must_see: true });
    add("shy_seeker", seeker.can_attack(|_, kind| kind.is_some()), armed());

    // 打死一只时问它：只会追着测试给的目标打
    add("reaper", class().goal(1, Goal::MeleeAttack { speed: 1.0, follow_even_if_not_seen: false }).killed_entity(on_kill), armed());
}

thread_local! {
    /// 本线程里 [`on_kill`] 的调用记录：(死的那只的种类, 打的那只)。
    static KILLS: RefCell<Vec<(Kind, EntityRef)>> = const { RefCell::new(Vec::new()) };
    /// [`on_kill`] 要不要把死的那只变成 `brute`。
    static TURN: Cell<bool> = const { Cell::new(false) };
}

/// `reaper` 的 `killed_entity`：照 [`TURN`] 把死的变成 `brute`（不带装备）、返回假，或者什么都不做、返回真。
fn on_kill(c: &mut GoalCtx, by: EntityRef) -> bool {
    KILLS.with(|k| k.borrow_mut().push((c.mob().kind, by)));
    if !TURN.get() {
        return true;
    }
    assert!(c.convert_to_bare(BRUTE, |_| ()).is_some(), "变得成 {BRUTE}");
    false
}

// ---------------- 辅助 ----------------

fn kind(name: &str) -> Kind {
    Kind::named(name).unwrap_or_else(|| panic!("按全名查得到 {name}"))
}

/// 装了 `rmc_test_a`、`rmc_test_ai`、`rmc_test_g` 和 `extra` 的一局；规则目录随返回值一起活着。
fn game_with(extra: &[&ModDef]) -> (Game, RulesDir) {
    setup();
    LOG.with(|l| l.borrow_mut().clear());
    let rules = RulesDir::new();
    let mut mods: Vec<&ModDef> = vec![&TEST_A, &testai::MOD, &TEST_G];
    mods.extend_from_slice(extra);
    let g = Game::new(&mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    (g, rules)
}

fn game() -> (Game, RulesDir) {
    game_with(&[])
}

/// 在 (x, 64, z) 放一只成体。
fn spawn(g: &mut Game, name: &str, x: f64, z: f64) -> u32 {
    g.mobs.spawn(kind(name), DVec3::new(x, 64.0, z), false, false)
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

fn mob_mut(g: &mut Game, id: u32) -> &mut Mob {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    &mut g.mobs.list[i]
}

/// 水平距离。
fn flat(a: DVec3, b: DVec3) -> f64 {
    (a.x - b.x).hypot(a.z - b.z)
}

fn player_dist(g: &Game, id: u32) -> f64 {
    flat(mob(g, id).pos, g.player.pos)
}

/// `by` 打编号 `id` 的生物一下。
fn hurt(g: &mut Game, id: u32, damage: f32, by: u32, from: DVec3) {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let before = g.mobs.list[i].health;
    assert!(g.mobs.hurt(&g.world, i, damage, by, Some(from), 0.4), "前提：打中了");
    assert!(g.mobs.list[i].health < before, "前提：掉了血");
}

/// 这只生物的记录里 `name` 做 `did` 的次数。
fn times(id: u32, name: &str, did: Did) -> usize {
    LOG.with(|l| l.borrow().iter().filter(|e| e.0 == id && e.1 == name && e.2 == did).count())
}

/// 这只生物的 `start`、`stop` 记录，按先后。
fn starts_stops(id: u32) -> Vec<(&'static str, Did)> {
    LOG.with(|l| l.borrow().iter().filter(|e| e.0 == id && matches!(e.2, Did::Start | Did::Stop)).map(|e| (e.1, e.2)).collect())
}

fn modifier(id: &str, amount: f64, operation: ModifierOperation) -> AttributeModifier {
    AttributeModifier { id: Identifier::parse(id).expect("修饰符的 id"), amount, operation }
}

/// 用命令给一只生物加临时修饰符“加 `amount`”；下一次生物更新之前生效。
fn add_value_by_cmd(g: &mut Game, id: u32, attribute: Attribute, amount: f64) {
    g.apply(vec![Cmd::AddAttributeModifier { mob: id, attribute, modifier: modifier("rmc_test_g:bonus", amount, ModifierOperation::AddValue), permanent: false }]);
}

#[track_caller]
fn assert_value(m: &Mob, a: Attribute, want: f64) {
    let got = m.attribute_value(a);
    assert!((got - want).abs() < 1e-9, "{a:?} 应是 {want}，实际 {got}");
}

// ---------------- Goal 选择器 ----------------

/// 没有模组处理器的世界里牛、狼、鸡各一只走 400 刻：(位置, 身体朝向, 血量) 的二进制位。
fn walk_builtin() -> Vec<([u64; 3], u32, u32)> {
    let world = modtest::Flat::default();
    let mut mobs = Mobs::new(20_261_224);
    let player = DVec3::new(0.5, 64.0, 0.5);
    let env = sim::mob::Env {
        who: sim::mob::PLAYER,
        pos: player,
        eye: player + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(player, 0.6, 1.8),
        seen: true,
        prey: true,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    };
    for (k, x) in [(Kind::Cow, 5.5), (Kind::Wolf, -6.5), (Kind::Chicken, 9.5)] {
        mobs.spawn(k, DVec3::new(x, 64.0, 8.5), false, false);
    }
    for t in 0..400 {
        // 第 100 刻打牛一下、第 150 刻打狼一下：受惊、还手也走一遍
        if t == 100 || t == 150 {
            let i = (t == 150) as usize;
            mobs.hurt(&world, i, 1.0, sim::mob::PLAYER, Some(player), 0.4);
        }
        mobs.tick(&world, &env);
    }
    mobs.list.iter().map(|m| (m.pos.to_array().map(f64::to_bits), m.yaw.to_bits(), m.health.to_bits())).collect()
}

/// 农夫琐事2 还在引擎里、没装它时（better-animals-plus-mod 那一层，699c5aad 之后）跑 [`walk_builtin`] 的结果：
/// 搬成模组以后要一模一样。这以前的数是装着它跑的，牛被打了会还手、鸡会找窝，和没装的走法不同。
/// fix/mob-body-align 重录过一次：站着的身体改成照原版跟着头转，起步时朝的方向变了，走的路也就变了；血量没变。
const BUILTIN: [([u64; 3], u32, u32); 3] = [
    ([13843132778066948443, 4634204016564240384, 13838437479684861262], 1138814691, 1091567616),
    ([4608294603690512109, 4634204016564240384, 13816432983087673039], 1112136548, 1088421888),
    ([4616797999109611995, 4634204016564240384, 4622650784227132817], 1132434452, 1082130432),
];

// mod-entity-ai / Goal 选择器 / 原有生物不受影响
#[test]
fn builtin_mobs_unchanged() {
    setup();
    assert_eq!(walk_builtin(), BUILTIN);
}

// mod-entity-ai / Goal 选择器 / 优先级高的换下低的
#[test]
fn higher_priority_replaces_lower() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:swap", 5.5, 5.5);
    g.mob_ticks(9);
    assert_eq!(starts_stops(id), [("Low", Did::Start)], "前提：第 10 刻以前只有优先级 5 的在跑");
    g.mob_ticks(11);
    assert_eq!(
        starts_stops(id),
        [("Low", Did::Start), ("Low", Did::Stop), ("High", Did::Start)],
        "优先级 5 的先 start、stop 一次，然后优先级 2 的 start 一次"
    );
}

// mod-entity-ai / Goal 选择器 / 低的换不下高的
#[test]
fn lower_priority_cannot_replace() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:keep", 5.5, 5.5);
    g.mob_ticks(20);
    let list: Vec<(i32, &str)> = mob(&g, id).goal_selector().iter().map(|r| (r.priority, r.name)).collect();
    assert_eq!(list, [(2, "High"), (5, "Low")], "前提：两条都登记上了");
    assert_eq!(starts_stops(id), [("High", Did::Start)], "优先级 2 的一直在跑，优先级 5 的一次也没有 start");
}

// mod-entity-ai / Goal 选择器 / 不能打断的不被换下
#[test]
fn uninterruptable_is_kept() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:stubborn", 5.5, 5.5);
    g.mob_ticks(20);
    let list: Vec<(i32, &str)> = mob(&g, id).goal_selector().iter().map(|r| (r.priority, r.name)).collect();
    assert_eq!(list, [(5, "Low"), (2, "High")], "前提：两条都登记上了");
    assert_eq!(starts_stops(id), [("Low", Did::Start)], "优先级 5 的没有被 stop，优先级 2 的一次也没有 start");
}

// mod-entity-ai / Goal 选择器 / 标志不同的同时跑
#[test]
fn different_flags_run_together() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:both", 5.5, 5.5);
    g.mob_ticks(10);
    for name in ["Move", "Look"] {
        assert_eq!(times(id, name, Did::Start), 1, "{name} 应 start 一次");
        assert_eq!(times(id, name, Did::Stop), 0, "{name} 不应 stop");
    }
}

// mod-entity-ai / Goal 选择器 / 不能继续就停
#[test]
fn stops_when_cannot_continue() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:brief", 5.5, 5.5);
    g.mob_ticks(30);
    let got = [Did::Start, Did::Tick, Did::Stop].map(|d| times(id, "Brief", d));
    assert_eq!(got, [1, 3, 1], "应恰好 start 1 次、tick 3 次、stop 1 次");
}

// mod-entity-ai / Goal 选择器 / 每刻更新的和隔刻更新的
#[test]
fn every_tick_and_every_other_tick() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:cadence", 5.5, 5.5);
    g.mob_ticks(40);
    assert_eq!(starts_stops(id), [("Every", Did::Start), ("Other", Did::Start)], "前提：两条都一直在跑");
    let (every, other) = (times(id, "Every", Did::Tick), times(id, "Other", Did::Tick));
    assert!((39..=40).contains(&every), "标了每刻更新的应 tick 39～40 次，实际 {every}");
    assert!((20..=21).contains(&other), "没标的应 tick 20～21 次，实际 {other}");
}

// mod-entity-ai / Goal 选择器 / 禁用标志
#[test]
fn disabled_flag_stops_goal() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:disabler", 5.5, 5.5);
    g.mob_ticks(9);
    assert_eq!(starts_stops(id), [("Move", Did::Start), ("Disabler", Did::Start)], "前提：占移动标志的那条正在跑");
    for _ in 0..4 {
        if times(id, "Disabler", Did::Disable) == 0 {
            g.mob_ticks(1);
        }
    }
    assert_eq!(times(id, "Disabler", Did::Disable), 1, "前提：移动标志禁用了");
    g.mob_ticks(4);
    assert_eq!(times(id, "Move", Did::Stop), 1, "禁用后再走 4 刻，占移动标志的那条应被 stop");
    g.mob_ticks(20);
    assert_eq!(times(id, "Move", Did::Start), 1, "之后不应再 start");
    assert_eq!(times(id, "Disabler", Did::Stop), 0, "占看标志的那条不受影响");
}

// ---------------- 模组自己写的 Goal ----------------

// mod-entity-ai / 模组自己写的 Goal / 走到指定的地方
#[test]
fn custom_goal_walks_to_point() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:walker", 3.5, 6.5);
    let to = mob(&g, id).pos + DVec3::new(8.0, 0.0, 0.0);
    g.mob_ticks(1);
    assert_eq!(times(id, "WalkEast", Did::Start), 1, "前提：第 1 刻就 start 了");
    assert!(!mob(&g, id).navigation_done(), "前提：在走");
    g.mob_ticks(199);
    let m = mob(&g, id);
    assert!(m.pos.distance(to) < 1.0, "应离 {to} 不到 1 格，实际在 {}", m.pos);
    assert!(m.navigation_done(), "navigation_done 应为真");
}

// mod-entity-ai / 模组自己写的 Goal / 交出命令
#[test]
fn custom_goal_hands_out_command() {
    let (mut g, _rules) = game();
    spawn(&mut g, "rmc_test_g:gilder", 5.5, 5.5);
    let below = IVec3::new(5, 63, 5);
    assert_eq!(g.world.block(below), STONE, "前提：脚下是石头");
    g.mob_ticks(1);
    let cmds = g.take_cmds();
    g.apply(cmds);
    assert_eq!(g.world.block(below), modtest::block("minecraft:gold_block"), "脚下那格应是金块");
}

// mod-entity-ai / 模组自己写的 Goal / 每只各有一份状态
#[test]
fn each_mob_has_its_own_goal_state() {
    let (mut g, _rules) = game();
    let ticks = |g: &Game, id| mob(g, id).data::<Ticks>().expect("有字段 Ticks").0;
    let a = spawn(&mut g, "rmc_test_g:counting", 5.5, 5.5);
    g.mob_ticks(20);
    let b = spawn(&mut g, "rmc_test_g:counting", 9.5, 5.5);
    assert_eq!(ticks(&g, b), 0, "前提：第二只刚放进来");
    g.mob_ticks(20);
    let (a, b) = (ticks(&g, a), ticks(&g, b));
    assert!(b > 0, "第二只的 Goal 也在跑");
    assert!(a >= b && (9..=11).contains(&(a - b)), "第一只的应比第二只的多 9～11，实际 {a} 和 {b}");
}

// mod-entity-ai / 模组自己写的 Goal / 不认得的 Goal 写警告
#[test]
fn unknown_goal_warns() {
    setup();
    let rules = RulesDir::new();
    let cap = world::log::Capture::start();
    let r = sim::hooks::build(&[&testai::MOD, &TEST_G], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() });
    assert!(r.is_ok(), "启动应成功：{:?}", r.err());
    let lines = cap.lines();
    // 并行的测试也在建事件总线，它们的警告也会收进来，所以不数条数
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_g:leaper") && l.contains("LeapAtTargetGoal")),
        "应有一条警告同时含 rmc_test_g:leaper 和 LeapAtTargetGoal：{lines:?}"
    );
}

// ---------------- 目标选择 ----------------

/// 一只 `stalker` 放在玩家东边 `dist` 格；`prey` = 玩家是生存模式。
fn stalker_at(dist: f64, prey: bool) -> (Game, RulesDir, u32) {
    let (mut g, rules) = game();
    g.prey = prey;
    let id = spawn(&mut g, STALKER, 0.5 + dist, 0.5);
    let m = mob(&g, id);
    assert_value(m, Attribute::FollowRange, 16.0);
    assert!((player_dist(&g, id) - dist).abs() < 1e-9, "前提：离玩家 {dist} 格");
    assert_eq!(m.target_ref(), None, "前提：刚放进来没有目标");
    (g, rules, id)
}

/// 走 `n` 刻，每一刻都没有目标。
#[track_caller]
fn never_targets(g: &mut Game, id: u32, n: u32) {
    for t in 1..=n {
        g.mob_ticks(1);
        assert_eq!(mob(g, id).target_ref(), None, "第 {t} 刻不应有目标");
    }
}

// mod-entity-ai / 目标选择 / 盯上附近的生存玩家
#[test]
fn targets_survival_player() {
    let (mut g, _rules, id) = stalker_at(10.0, true);
    g.mob_ticks(40);
    assert_eq!(mob(&g, id).target_ref(), Some(EntityRef::Player), "目标应是玩家");
}

// mod-entity-ai / 目标选择 / 不盯创造模式的玩家
#[test]
fn ignores_creative_player() {
    let (mut g, _rules, id) = stalker_at(10.0, false);
    never_targets(&mut g, id, 100);
}

// mod-entity-ai / 目标选择 / 太远看不上
#[test]
fn ignores_far_player() {
    let (mut g, _rules, id) = stalker_at(24.0, true);
    never_targets(&mut g, id, 40);
    assert!(player_dist(&g, id) > 16.0, "前提：随机走动没有走进跟随范围");
}

// mod-entity-ai / 目标选择 / 隔着墙看不见
#[test]
fn wall_blocks_sight() {
    let (mut g, _rules, id) = stalker_at(6.0, true);
    for z in -20..=20 {
        for y in 64..68 {
            g.world.set(IVec3::new(3, y, z), STONE);
        }
    }
    never_targets(&mut g, id, 40);
    assert!(mob(&g, id).pos.x > 4.0, "前提：还在墙的另一边");
}

/// 一只 `name` 被 `stalker` 打掉 1 点血。返回 (一局, 规则目录, 挨打的, 打人的)。
fn struck_by_stalker(name: &str) -> (Game, RulesDir, u32, u32) {
    let (mut g, rules) = game();
    let victim = spawn(&mut g, name, 5.5, 5.5);
    let stalker = spawn(&mut g, STALKER, 8.5, 5.5);
    let from = mob(&g, stalker).pos;
    hurt(&mut g, victim, 1.0, stalker, from);
    let m = mob(&g, victim);
    assert_eq!(m.health, m.max_hp() - 1.0, "前提：掉了 1 点血");
    assert_eq!(m.target_ref(), None, "前提：还没有目标");
    (g, rules, victim, stalker)
}

// mod-entity-ai / 目标选择 / 被打了还手
#[test]
fn hurt_by_target() {
    let (mut g, _rules, victim, stalker) = struck_by_stalker("rmc_test_g:avenger");
    g.mob_ticks(4);
    assert_eq!(mob(&g, victim).target_ref(), Some(EntityRef::Mob(stalker)), "目标应是打它的那只 stalker");
}

// mod-entity-ai / 目标选择 / 忽略的种类不还手
#[test]
fn hurt_by_ignored_kind() {
    let (mut g, _rules, victim, _) = struck_by_stalker("rmc_test_g:forgiver");
    never_targets(&mut g, victim, 20);
}

// mod-entity-ai / 玩家走了就不追 / 编号给了下一个人
#[test]
fn forgets_who_left() {
    let (mut g, _rules) = game();
    g.prey = true;
    let id = spawn(&mut g, "rmc_test_g:avenger", 3.5, 3.5);
    let from = g.player.pos;
    hurt(&mut g, id, 1.0, PLAYER, from);
    g.mob_ticks(4);
    assert_eq!(mob(&g, id).target_ref(), Some(EntityRef::Player), "前提：在还手");
    // 下一个人用同一个编号，就站在旁边
    g.mobs.forget(PLAYER);
    never_targets(&mut g, id, 20);
}

// mod-entity-ai / 目标选择 / 叫上同类
#[test]
fn alerts_others() {
    let (mut g, _rules) = game();
    g.prey = true;
    let a = spawn(&mut g, "rmc_test_g:pack", 3.5, 3.5);
    let b = spawn(&mut g, "rmc_test_g:pack", 8.5, 3.5);
    assert!((flat(mob(&g, a).pos, mob(&g, b).pos) - 5.0).abs() < 1e-9, "前提：相距 5 格");
    let from = g.player.pos;
    hurt(&mut g, a, 1.0, PLAYER, from);
    assert_eq!([a, b].map(|id| mob(&g, id).target_ref()), [None, None], "前提：都还没有目标");
    g.mob_ticks(4);
    assert_eq!([a, b].map(|id| mob(&g, id).target_ref()), [Some(EntityRef::Player); 2], "两只的目标都应是玩家");
}

// ---------------- 近战攻击 ----------------

// mod-entity-ai / 近战攻击 / 追上来打玩家
#[test]
fn chases_and_hits_player() {
    let (mut g, _rules, id) = stalker_at(10.0, true);
    assert_value(mob(&g, id), Attribute::AttackDamage, 3.0);
    g.mob_ticks(200);
    assert!(!g.struck.is_empty(), "玩家应被打了至少一下，stalker 离玩家 {} 格", player_dist(&g, id));
    for hit in &g.struck {
        assert_eq!((hit.0, hit.1), (kind(STALKER), 3.0), "每一下都应是 stalker 打的 3 点");
    }
    assert!(g.player.hurts.iter().all(|h| h.0 == Cause::Mob(kind(STALKER))), "玩家受伤的原因应都是 stalker：{:?}", g.player.hurts);
}

// mod-entity-ai / 近战攻击 / 两下至少隔 20 刻
#[test]
fn attack_interval() {
    // 站在玩家身边一直打：一开始就够得着，不用先走过去（走到跟前停下再重新开始时，原版 start() 会把冷却清零）
    let (mut g, _rules, id) = stalker_at(1.0, true);
    assert!(player_dist(&g, id) < 1.4, "前提：一开始就在攻击范围内（两边半宽各 0.3，外扩约 0.83）");
    let mut at = Vec::new();
    for t in 0..200 {
        let n = g.struck.len();
        g.mob_ticks(1);
        for _ in n..g.struck.len() {
            at.push(t);
        }
    }
    assert!(at.len() >= 5, "200 刻里应至少打中 5 次：{at:?}");
    assert!(at.windows(2).all(|w| w[1] - w[0] >= 20), "相邻两次应至少隔 20 刻：{at:?}");
}

// mod-entity-ai / 近战攻击 / 打别的生物
#[test]
fn hits_other_mob() {
    let (mut g, _rules) = game();
    // 三面两格高的石头围住 (10, 64, 10)，只留西边给攻击者过来
    for (x, z) in [(11, 9), (11, 10), (11, 11), (10, 9), (10, 11)] {
        for y in 64..66 {
            g.world.set(IVec3::new(x, y, z), STONE);
        }
    }
    let coward = spawn(&mut g, COWARD, 10.5, 10.5);
    let hunter = spawn(&mut g, "rmc_test_g:hunter", 5.5, 10.5);
    assert_value(mob(&g, hunter), Attribute::AttackDamage, 3.0);
    let full = mob(&g, coward).max_hp();
    assert_eq!(mob(&g, coward).health, full, "前提：满血");
    for _ in 0..200 {
        g.mob_ticks(1);
        if mob(&g, coward).health < full {
            break;
        }
    }
    assert_eq!(mob(&g, hunter).target_ref(), Some(EntityRef::Mob(coward)), "前提：目标是 coward");
    assert_eq!(mob(&g, coward).health, full - 3.0, "coward 应掉 3 点血");
}

// mod-entity-ai / 近战攻击 / 玩家变成创造模式就停手
#[test]
fn stops_when_player_turns_creative() {
    let (mut g, _rules, id) = stalker_at(6.0, true);
    for _ in 0..200 {
        if g.struck.is_empty() {
            g.mob_ticks(1);
        }
    }
    // 打中过一下的时候变：它就在玩家身边，不停手的话 20 刻以后会再打
    assert_eq!(g.struck.len(), 1, "前提：追上来打中了一下");
    assert_eq!(mob(&g, id).target_ref(), Some(EntityRef::Player), "前提：正在追玩家");
    g.prey = false;
    g.mob_ticks(10);
    assert_eq!(mob(&g, id).target_ref(), None, "不应再有目标");
    g.mob_ticks(40);
    assert_eq!(g.struck.len(), 1, "不应再打玩家");
}

// ---------------- 躲开和张望 ----------------

/// 走一刻，编号 `id` 的那只按在 `at` 不动。
fn tick_holding(g: &mut Game, id: u32, at: DVec3) {
    g.mob_ticks(1);
    let m = mob_mut(g, id);
    (m.pos, m.vel) = (at, DVec3::ZERO);
}

// mod-entity-ai / 躲开和张望 / 躲开
#[test]
fn avoids_stalker() {
    let (mut g, _rules) = game();
    let at = DVec3::new(-8.5, 64.0, 10.5);
    let stalker = spawn(&mut g, STALKER, at.x, at.z);
    let coward = spawn(&mut g, COWARD, at.x + 4.0, at.z);
    assert!((flat(mob(&g, coward).pos, at) - 4.0).abs() < 1e-9, "前提：相距 4 格");
    let mut near = 0;
    for t in 1..=100 {
        tick_holding(&mut g, stalker, at);
        let m = mob(&g, coward);
        let d = flat(m.pos, at);
        if !m.navigation_done() && d < 7.0 {
            near += 1;
            assert!((m.pace() - 1.4).abs() < 1e-6, "第 {t} 刻离 stalker {d} 格、在走，速度倍数应是 1.4，实际 {}", m.pace());
        }
    }
    assert!(near > 0, "应有离得不到 7 格还在走的时候");
    let d = flat(mob(&g, coward).pos, at);
    assert!(d > 7.0, "结束时应离 stalker 超过 7 格，实际 {d}");
}

// mod-entity-ai / 躲开和张望 / 够远就不躲
#[test]
fn far_enough_does_not_avoid() {
    let (mut g, _rules) = game();
    let at = DVec3::new(-8.5, 64.0, 10.5);
    let stalker = spawn(&mut g, STALKER, at.x, at.z);
    let coward = spawn(&mut g, COWARD, at.x + 14.0, at.z);
    let start = mob(&g, coward).pos;
    assert!((flat(start, at) - 14.0).abs() < 1e-9, "前提：相距 14 格");
    for t in 1..=100 {
        tick_holding(&mut g, stalker, at);
        assert_eq!(mob(&g, coward).pos, start, "第 {t} 刻 coward 不应动过");
    }
    let names: Vec<&str> = mob(&g, coward).goal_selector().iter().map(|r| r.name).collect();
    assert_eq!(names, ["AvoidEntityGoal"], "前提：只登记了 AvoidEntityGoal");
}

/// 两个角度（度）差多少，0～180。
fn angle_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

// mod-entity-ai / 躲开和张望 / 看玩家
#[test]
fn looks_at_player() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:gazer", 4.5, 0.5);
    // 朝向 0 是南（+z）、90 是西（-x）：玩家在正西，背对就是朝东
    let m = mob_mut(&mut g, id);
    (m.yaw, m.yaw_o, m.head, m.head_o) = (-90.0, -90.0, -90.0, -90.0);
    let off = |g: &Game| {
        let m = mob(g, id);
        let d = g.player.pos - m.pos;
        angle_diff(m.head, (-d.x).atan2(d.z).to_degrees() as f32)
    };
    assert!((player_dist(&g, id) - 4.0).abs() < 1e-9, "前提：离玩家 4 格");
    assert!(off(&g) > 179.0, "前提：背对玩家，实际差 {} 度", off(&g));
    let mut best = f32::MAX;
    for _ in 0..600 {
        g.mob_ticks(1);
        best = best.min(off(&g));
    }
    assert!(best < 10.0, "至少有一刻头朝向和正对玩家的方向差不到 10 度，最接近的一刻差 {best} 度");
}

// mod-entity-ai / 躲开和张望 / 四处张望
#[test]
fn looks_around() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:looker", 5.5, 5.5);
    // 先让头和身子对齐，免得把进世界后头转正算成张望
    let m = mob_mut(&mut g, id);
    (m.head, m.head_o) = (m.yaw, m.yaw);
    let (head, pos) = (m.head, m.pos);
    let mut turned = false;
    for t in 1..=600 {
        g.mob_ticks(1);
        let m = mob(&g, id);
        turned |= angle_diff(m.head, head) > 1.0;
        assert_eq!(m.pos, pos, "第 {t} 刻位置不应变");
    }
    assert!(turned, "头朝向应变过");
}

// ---------------- 实体的字段 ----------------

// mod-entity-ai / 实体的字段 / 默认值
#[test]
fn field_default_before_first_tick() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, TINKER, 5.5, 5.5);
    let d = mob(&g, id).data::<TinkerData>().expect("刚放进世界就有字段");
    assert_eq!(d.steps, 0, "前提：还没走过一刻");
    assert_eq!(d.charge, 7, "charge 应是默认值 7");
}

// ---------------- 生物上的附件 ----------------

thread_local! {
    /// 本测试这一局里 `rmc_test_a:counter` 的键，和处理器要写的生物编号。
    static WRITE_TO: Cell<Option<(AttachKey<u32>, u32)>> = const { Cell::new(None) };
}

/// 玩家每刻事件：把 [`WRITE_TO`] 那只生物的 `rmc_test_a:counter` 设成 5。
static WRITER: ModDef = ModDef { id: "rmc_test_g_writer", deps: &[], init: init_writer };

fn init_writer(r: &mut Registrar) {
    r.on::<PlayerTick>(Prio::Normal, |_, ctx| {
        let (key, id) = WRITE_TO.with(|w| w.get()).expect("测试要先设 WRITE_TO");
        ctx.cmd(Cmd::set_data(Holder::Entity(id), key, 5));
    });
}

/// 处理器对编号 `id` 的生物交出“`rmc_test_a:counter` 设成 5”，执行完，生物走 1 刻。
fn write_counter(g: &mut Game, id: u32) {
    WRITE_TO.with(|w| w.set(Some((counter(&g.hooks), id))));
    let cmds = g.player_tick(0).cmds;
    assert!(matches!(cmds[..], [Cmd::SetData { holder: Holder::Entity(n), .. }] if n == id), "前提：处理器交出了一条 SetData：{cmds:?}");
    g.apply(cmds);
    g.mob_ticks(1);
}

// mod-entity-ai / 生物上的附件 / 写了读得到
#[test]
fn attachment_written_and_read() {
    let (mut g, _rules) = game_with(&[&WRITER]);
    let k = counter(&g.hooks);
    let a = g.mobs.spawn(Kind::Cow, DVec3::new(5.5, 64.0, 5.5), false, false);
    let b = g.mobs.spawn(Kind::Cow, DVec3::new(9.5, 64.0, 5.5), false, false);
    assert!(!mob(&g, a).has_data(k), "前提：开始时没有这个附件");
    write_counter(&mut g, a);
    assert_eq!(mob(&g, a).get_data(k), 5, "这头牛应读到 5");
    assert!(!mob(&g, b).has_data(k), "另一头牛不应有这个附件");
    assert_eq!(mob(&g, b).get_data(k), 0, "另一头牛应读到默认值 0");
}

// mod-entity-ai / 生物上的附件 / 生物不在时丢掉
#[test]
fn attachment_for_missing_mob_dropped() {
    let (mut g, _rules) = game_with(&[&WRITER]);
    let k = counter(&g.hooks);
    g.mobs.spawn(Kind::Cow, DVec3::new(5.5, 64.0, 5.5), false, false);
    spawn(&mut g, TINKER, 9.5, 5.5);
    let missing = 9999;
    assert!(g.mobs.get(missing).is_none(), "前提：没有这个编号的生物");
    write_counter(&mut g, missing);
    assert_eq!(g.mobs.list.len(), 2, "两只生物都还在，没有多出来的");
    assert!(g.mobs.list.iter().all(|m| !m.has_data(k)), "别的生物身上不应多出附件");
}

// ---------------- 属性和修饰符 ----------------

// mod-entity-ai / 属性和修饰符 / 三种算法的先后
#[test]
fn modifier_operation_order() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:fighter", 5.5, 5.5);
    let m = mob_mut(&mut g, id);
    assert_value(m, Attribute::AttackDamage, 4.0);
    // 加的先后和算的先后相反
    m.add_modifier(Attribute::AttackDamage, modifier("rmc_test_g:total", 1.0, ModifierOperation::AddMultipliedTotal), false);
    m.add_modifier(Attribute::AttackDamage, modifier("rmc_test_g:base", 0.5, ModifierOperation::AddMultipliedBase), false);
    m.add_modifier(Attribute::AttackDamage, modifier("rmc_test_g:value", 2.0, ModifierOperation::AddValue), false);
    assert_value(m, Attribute::AttackDamage, 18.0);
}

// mod-entity-ai / 属性和修饰符 / 夹进范围
#[test]
fn value_clamped_to_range() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, BRUTE, 5.5, 5.5);
    let m = mob_mut(&mut g, id);
    assert_value(m, Attribute::Armor, 20.0);
    m.add_modifier(Attribute::Armor, modifier("rmc_test_g:plate", 100.0, ModifierOperation::AddValue), false);
    assert_value(m, Attribute::Armor, 30.0);
}

// mod-entity-ai / 属性和修饰符 / 同一个 id 换掉
#[test]
fn same_id_replaces() {
    let (mut g, _rules) = game();
    let id = spawn(&mut g, "rmc_test_g:fighter", 5.5, 5.5);
    let m = mob_mut(&mut g, id);
    assert_value(m, Attribute::AttackDamage, 4.0);
    let strong = |n| modifier("rmc_test_g:strong", n, ModifierOperation::AddValue);
    m.add_modifier(Attribute::AttackDamage, strong(2.0), false);
    assert_value(m, Attribute::AttackDamage, 6.0);
    m.add_modifier(Attribute::AttackDamage, strong(5.0), false);
    assert_value(m, Attribute::AttackDamage, 9.0);
    assert!(m.remove_modifier(Attribute::AttackDamage, strong(5.0).id), "去掉时应找得到这个 id");
    assert_value(m, Attribute::AttackDamage, 4.0);
}

// mod-entity-ai / 属性和修饰符 / 攻击伤害加了打得更疼
#[test]
fn boosted_attack_hits_harder() {
    let (mut g, _rules, id) = stalker_at(1.5, true);
    assert_value(mob(&g, id), Attribute::AttackDamage, 3.0);
    add_value_by_cmd(&mut g, id, Attribute::AttackDamage, 4.0);
    for _ in 0..200 {
        if g.struck.is_empty() {
            g.mob_ticks(1);
        }
    }
    assert_eq!(g.struck.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>(), [(kind(STALKER), 7.0)], "打中玩家的这一下应是 7 点");
}

// mod-entity-ai / 属性和修饰符 / 护甲减伤
#[test]
fn armor_reduces_damage() {
    let (mut g, _rules) = game();
    // 两只各挨一下，免得第二下落在无敌时间里
    let lost = |g: &mut Game, x: f64, cause: Cause, by: u32| {
        let id = spawn(g, BRUTE, x, 5.5);
        assert_value(mob(g, id), Attribute::Armor, 20.0);
        assert_value(mob(g, id), Attribute::ArmorToughness, 0.0);
        let (i, before) = (g.mobs.find(id).unwrap(), mob(g, id).health);
        let from = (by == PLAYER).then_some(g.player.pos);
        assert!(g.mobs.hurt_from(&g.world, i, 10.0, cause, by, from, 0.0), "前提：受了伤");
        before - mob(g, id).health
    };
    let hit = lost(&mut g, 5.5, Cause::PlayerAttack, PLAYER);
    assert!((hit - 4.0).abs() < 1e-4, "玩家打 10 点应掉 4 点血，实际 {hit}");
    let fall = lost(&mut g, 9.5, Cause::Fall, 0);
    assert!((fall - 10.0).abs() < 1e-4, "摔落 10 点应掉 10 点血，实际 {fall}");
}

// mod-entity-ai / 属性和修饰符 / 击退抗性
#[test]
fn knockback_resistance() {
    let (mut g, _rules) = game();
    let brute = spawn(&mut g, BRUTE, 3.5, 0.5);
    let stalker = spawn(&mut g, STALKER, 6.5, 0.5);
    assert_value(mob(&g, brute), Attribute::KnockbackResistance, 1.0);
    assert_value(mob(&g, stalker), Attribute::KnockbackResistance, 0.0);
    let from = g.player.pos;
    let speed = |g: &Game, id| {
        let v = mob(g, id).vel;
        (v.x, v.z)
    };
    let before = [brute, stalker].map(|id| speed(&g, id));
    hurt(&mut g, brute, 1.0, PLAYER, from);
    hurt(&mut g, stalker, 1.0, PLAYER, from);
    assert_eq!(speed(&g, brute), before[0], "brute 的水平速度不应变");
    assert_ne!(speed(&g, stalker), before[1], "stalker 的水平速度应变了");
}

// mod-entity-ai / 属性和修饰符 / 跟随范围
#[test]
fn follow_range_modifier() {
    let (mut g, _rules, id) = stalker_at(24.0, true);
    add_value_by_cmd(&mut g, id, Attribute::FollowRange, 16.0);
    g.mob_ticks(40);
    assert_value(mob(&g, id), Attribute::FollowRange, 32.0);
    assert_eq!(mob(&g, id).target_ref(), Some(EntityRef::Player), "目标应是玩家");
}

// ---------------- 能打谁由实体类说 ----------------

/// 登记了不打玩家的和没登记的，各在玩家旁边 3 格；玩家是生存模式。
fn peaceful_and_brawler() -> (Game, RulesDir, u32, u32) {
    let (mut g, rules) = game();
    g.prey = true;
    let peaceful = spawn(&mut g, "rmc_test_g:peaceful", 3.5, 0.5);
    let brawler = spawn(&mut g, "rmc_test_g:brawler", 0.5, 3.5);
    never_targets(&mut g, peaceful, 5);
    assert_eq!(mob(&g, brawler).target_ref(), None, "前提：没挨打都不找玩家");
    (g, rules, peaceful, brawler)
}

/// 打中玩家的全是没登记的那一种，而且打中过。
#[track_caller]
fn only_brawler_struck(g: &Game) {
    let k = kind("rmc_test_g:brawler");
    assert!(!g.struck.is_empty(), "没登记的打到了玩家");
    assert!(g.struck.iter().all(|h| h.0 == k), "登记了的一下也没打：{:?}", g.struck);
}

// mod-entity-ai / 能打谁由实体类说 / 不打玩家的
#[test]
fn class_that_never_attacks_players() {
    let (mut g, _rules, peaceful, brawler) = peaceful_and_brawler();
    let from = g.player.pos;
    for id in [peaceful, brawler] {
        hurt(&mut g, id, 1.0, PLAYER, from);
    }
    let mut angry = false;
    for t in 1..=200 {
        g.mob_ticks(1);
        assert_eq!(mob(&g, peaceful).target_ref(), None, "第 {t} 刻：不还手");
        angry |= mob(&g, brawler).target_ref() == Some(EntityRef::Player);
    }
    assert!(angry, "没登记的盯上玩家");
    only_brawler_struck(&g);
}

// mod-entity-ai / 能打谁由实体类说 / 需求正文「挑目标、正在打的时候都不算它」（没有单独的场景）
#[test]
fn class_rule_covers_picking_and_fighting() {
    // 已经盯着玩家的
    let (mut g, _rules, peaceful, brawler) = peaceful_and_brawler();
    for id in [peaceful, brawler] {
        mob_mut(&mut g, id).target = PLAYER;
    }
    g.mob_ticks(200);
    only_brawler_struck(&g);
    // 自己找玩家的；没登记的找得到，见 `targets_survival_player`
    let (mut g, _rules) = game();
    g.prey = true;
    let id = spawn(&mut g, "rmc_test_g:shy_seeker", 5.5, 0.5);
    never_targets(&mut g, id, 200);
}

// ---------------- 打死一只时问打的那一方 ----------------

/// 一只 `reaper` 旁边放一头只剩 1 点血、拿着木棍的牛，`reaper` 盯着它。牛死了一定掉 1～3 块牛肉。
/// 返回 (一局, 规则目录, 牛, `reaper`)。
fn reaper_and_cow(extra: &[&ModDef], turn: bool) -> (Game, RulesDir, u32, u32) {
    let (mut g, rules) = game_with(extra);
    KILLS.with(|k| k.borrow_mut().clear());
    TURN.set(turn);
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(6.5, 64.0, 5.5), false, false);
    let m = mob_mut(&mut g, cow);
    m.health = 1.0;
    m.set_item_slot(EquipmentSlot::MainHand, Some(modtest::stack("stick", 1)));
    let reaper = spawn(&mut g, "rmc_test_g:reaper", 5.5, 5.5);
    assert_value(mob(&g, reaper), Attribute::AttackDamage, 3.0);
    mob_mut(&mut g, reaper).target = cow;
    (g, rules, cow, reaper)
}

fn kills() -> Vec<(Kind, EntityRef)> {
    KILLS.with(|k| k.borrow().clone())
}

/// 到现在为止生物掉出来的东西。
fn thrown(g: &Game) -> Vec<&'static str> {
    g.mobs.out.events.iter().filter_map(|e| if let Event::Throw { stack, .. } = e { Some(stack.name()) } else { None }).collect()
}

/// 走到 `done` 为止，返回牛在那一刻之前站在哪。
fn until_struck(g: &mut Game, cow: u32, done: impl Fn() -> bool) -> DVec3 {
    for _ in 0..200 {
        let at = mob(g, cow).pos;
        g.mob_ticks(1);
        if done() {
            return at;
        }
    }
    panic!("200 刻里 reaper 应打死牛一次");
}

// mod-entity-ai / 打死一只时问打的那一方 / 打死就变
#[test]
fn killed_entity_converts_or_lets_die() {
    // 变成另一种、返回假
    let (mut g, _rules, cow, reaper) = reaper_and_cow(&[], true);
    let at = until_struck(&mut g, cow, || !kills().is_empty());
    assert_eq!(kills(), [(Kind::Cow, EntityRef::Mob(reaper))], "只问一次：死的是牛，打的是 reaper");
    assert!(g.mobs.get(cow).is_none(), "死的那只没了");
    let new: Vec<&Mob> = g.mobs.list.iter().filter(|m| m.id != reaper).collect();
    let [new] = new[..] else { panic!("应正好多一只：{} 只", new.len()) };
    assert_eq!((new.kind, new.health, new.max_hp()), (kind(BRUTE), 40.0, 40.0), "是满血的另一种");
    assert!(new.alive() && new.pos.distance(at) < 0.5, "在原地：牛在 {at}，它在 {}", new.pos);
    assert!(new.gear().iter().all(Option::is_none), "手上是空的：{:?}", new.gear());
    assert_eq!(thrown(&g), [""; 0], "没有掉东西");

    // 什么都不做、返回真
    let (mut g, _rules, cow, reaper) = reaper_and_cow(&[], false);
    until_struck(&mut g, cow, || !kills().is_empty());
    assert_eq!(kills(), [(Kind::Cow, EntityRef::Mob(reaper))], "也问了一次");
    assert!(g.mobs.get(cow).is_none_or(|m| !m.alive()), "照常死");
    let beef = thrown(&g).into_iter().filter(|n| *n == "beef").count();
    assert_eq!(beef, 1, "照常掉一堆牛肉：{:?}", thrown(&g));
    g.mob_ticks(25);
    assert_eq!(g.mobs.list.iter().map(|m| m.id).collect::<Vec<_>>(), [reaper], "倒下以后没了，没有变成别的");
}

thread_local! {
    /// [`SPARE`] 取消了几次死亡；取消时给多少血（None = 不给）。
    static SPARED: Cell<u32> = const { Cell::new(0) };
    static REVIVE: Cell<Option<f32>> = const { Cell::new(None) };
}

/// 死亡事件一律取消。
static SPARE: ModDef = ModDef { id: "rmc_test_g_spare", deps: &[], init: init_spare };

fn init_spare(r: &mut Registrar) {
    r.on::<LivingDeath>(Prio::Normal, |ev, _| {
        SPARED.set(SPARED.get() + 1);
        (ev.cancel, ev.set_health) = (true, REVIVE.get());
    });
}

// mod-entity-ai / 打死一只时问打的那一方 / design.md D1「事件取消了死亡的不调」（没有单独的场景）
#[test]
fn killed_entity_skipped_when_death_cancelled() {
    for revive in [Some(5.0), None] {
        SPARED.set(0);
        REVIVE.set(revive);
        let (mut g, _rules, cow, reaper) = reaper_and_cow(&[&SPARE], true);
        until_struck(&mut g, cow, || SPARED.get() > 0);
        assert!(kills().is_empty(), "给 {revive:?} 血：死亡取消了，不问：{:?}", kills());
        assert!(g.mobs.list.iter().all(|m| [cow, reaper].contains(&m.id)), "没有变成别的");
        assert_eq!(thrown(&g), [""; 0], "没有掉东西");
        if let Some(h) = revive {
            assert_eq!((mob(&g, cow).alive(), mob(&g, cow).health), (true, h), "牛活着");
        }
    }
}
