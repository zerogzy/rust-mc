//! 场景测试：compat-bridge-mobs（openspec 变更 compat-bridge-4，specs/compat-bridge-mobs/spec.md，design.md D2～D5、D8），
//! 8 个需求 21 个场景，一个场景一个测试。
//!
//! 约定：
//! - 测试模组是 `testmod/rmc_test_mobs`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束。用到它的：
//!   生物 `hopper`（类型、属性、副本、存档、同步数据、Goal 清单、每刻回调、注册时问一遍的东西、`aiStep` 抛异常）、
//!   `plain`（只有原版 Goal，看不进 JVM；和 hopper 同样的战利品表，当"会掉"的对照）、`scaredy`（继承 `PanicGoal` 重写 `canUse`）、
//!   `jumper`（直接继承 `Goal`、会跳；`canUse` 抛异常）、`walker`（导航）、`broken`（原型造不出来）；
//!   开关物品 `throw_ai_step`、`throw_can_use`；物品 `report`（说 `copies=<Java 里活着的副本数>`）。
//! - 模组做的事看它用 `say` 写的日志（[`said`]）：`aiStep id=… x=… z=… baby=… hops=… data=…`、`scaredy start id=…`、
//!   `jumper start id=…`、`walker moveTo=…`、`switch <名字>=<真假>`、`copies=<数>`。
//! - 放生物用 `Mobs::spawn`，走刻用 `Game::mob_ticks`，打用 `Mobs::hurt`（击退给 0，挪了位置就只能是自己走的），杀用 `Game::kill`。
//! - 存档读档走 client 存档用的那一对：`Mob::save_ext` 取出 `SavedExt`，字段那一块转成 json 文本再读回来，
//!   新建一只同种类的 `Mob`、`Mob::load_ext`、`Mobs::restore` 放进另一局。
//! - 开关翻开以后由 [`Switch`] 在丢掉时翻回去（世界是共用的）；出错的日志同一个类型同一个方法整个进程只写一次，
//!   所以 `throw_ai_step`、`throw_can_use` 各只在一个测试里开。
//! - 期望值来自规格。

mod common;

use common::*;
use glam::{DVec3, IVec3};
use modtest::Game;
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::mob::ai::WalkTarget;
use sim::mob::ext::SavedExt;
use sim::mob::types::{self, Attribute, AttributeSupplier, Goal, MobCategory};
use sim::mob::{Act, Kind, Mob};
use sim::place::Edits;
use sim::player::Player;
use world::log::Capture;

/// 测试模组的 modId。
const MOD: &str = "rmc_test_mobs";

/// 类型尺寸、眼高、Goal 参数这些直接写进去的数的容差（f32 的表示误差）。
const EPS: f32 = 1e-6;
/// 属性值、生物尺寸（f64）的容差。
const EPS_F64: f64 = 1e-6;
/// 位置的容差：没走动的生物位置应分毫不差。
const EPS_POS: f64 = 1e-9;
/// 落脚点分数的容差。
const EPS_SCORE: f32 = 1e-4;
/// 「逃了」至少离挨打的位置多远（格）。打的时候不给击退，没逃的一格都不会挪。
const FLEE_MIN: f64 = 1.0;
/// 「离过地」至少比地面高多少（格）。
const LIFT_MIN: f64 = 0.05;
/// 测试世界的地面：y < 64 是石头，生物站在 y = 64。
const FLOOR: f64 = 64.0;

// ---------------- 建局和操作 ----------------

fn full(name: &str) -> String {
    format!("{MOD}:{name}")
}

/// 测试模组的生物 `name` 的种类。
fn kind(s: &Started, name: &str) -> Kind {
    Kind::named(&full(name)).unwrap_or_else(|| panic!("类型表里没有 {}，启动日志：{:#?}", full(name), s.log))
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 放一只 `name`，断言种类和成年、幼年同要的一样。
fn spawn(s: &Started, g: &mut Game, name: &str, pos: DVec3, baby: bool) -> u32 {
    let k = kind(s, name);
    let id = g.mobs.spawn(k, pos, baby, false);
    let m = mob(g, id);
    assert_eq!(m.kind, k, "前提：放出来的是 {name}");
    assert_eq!(m.baby(), baby, "前提：放的是{}", if baby { "幼年" } else { "成年" });
    id
}

/// 玩家打编号 `id` 的生物一下（伤害 1，不给击退）；返回挨打时的位置。
fn hit(g: &mut Game, id: u32) -> DVec3 {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.0);
    let m = mob(g, id);
    assert!(m.alive(), "打一下不应打死");
    assert!(m.health < m.max_hp(), "前提：确实挨了打（血 {}，满血 {}）", m.health, m.max_hp());
    m.pos
}

/// 走 `n` 刻，返回这期间写的日志。
fn ticks(g: &mut Game, n: u32) -> Vec<String> {
    let log = Capture::start();
    g.mob_ticks(n);
    log.lines()
}

/// 在这一局的世界里做一次操作，改动写回世界（照 `scenario_compat_bridge_items.rs`）。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits, &Player, &mut Slot) -> R) -> R {
    let Game { world, lv, player, held, .. } = g;
    let mut e = Edits::new(&*world, lv);
    let r = f(&mut e, player, held);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, b) in changed {
        world.set(IVec3::from(p), b);
    }
    r
}

/// 另开一局，主手拿测试模组的物品 `name` 对空使用一次，返回它说的话。物品不在、没带行为时是 None（不 panic：丢开关时也要用）。
fn use_item(s: &Started, name: &str) -> Option<Vec<String>> {
    let log = Capture::start();
    let mut g = game(s);
    g.held = Some(Stack::named(&full(name), 1)?);
    edit(&mut g, |e, who, held| e.mod_item_use(held, who, false, false))?;
    Some(said(&log.lines()))
}

/// 翻一次开关 `name`，返回翻完以后是开还是关。
fn flip(s: &Started, name: &str) -> Option<bool> {
    let prefix = format!("switch {name}=");
    let lines = use_item(s, name)?;
    lines.iter().rev().find_map(|l| l.strip_prefix(prefix.as_str()).and_then(|v| v.parse().ok()))
}

/// 开着的开关；丢掉时翻回去。
struct Switch {
    s: &'static Started,
    name: &'static str,
}

impl Switch {
    fn on(s: &'static Started, name: &'static str) -> Self {
        assert_eq!(flip(s, name), Some(true), "开关 {name} 翻一次应是开（是 Some(false) 的话，是前一个测试没翻回去；是 None 的话，物品没注册或没说话）");
        Self { s, name }
    }
}

impl Drop for Switch {
    fn drop(&mut self) {
        let now = flip(self.s, self.name);
        if !std::thread::panicking() {
            assert_eq!(now, Some(false), "开关 {} 应翻回关", self.name);
        }
    }
}

/// Java 里活着的副本数（物品 `report` 说的）。
fn copies(s: &Started) -> i32 {
    let lines = use_item(s, "report").expect("物品 report 应带行为");
    lines.iter().rev().find_map(|l| l.strip_prefix("copies=").and_then(|v| v.parse().ok())).unwrap_or_else(|| panic!("report 应说 copies=<数>：{lines:?}"))
}

/// hopper 的 `aiStep` 说的一行。
#[derive(Clone, Debug, PartialEq)]
struct Step {
    id: u32,
    x: f64,
    z: f64,
    baby: bool,
    /// 加过以后的。
    hops: i32,
    /// 加过以后的。
    data: i32,
}

/// 日志里编号 `id` 的 hopper 的 `aiStep` 各行，按先后。格式不对直接失败。
fn steps(lines: &[String], id: u32) -> Vec<Step> {
    let mut out = Vec::new();
    for l in said(lines) {
        let Some(rest) = l.strip_prefix("aiStep ") else { continue };
        let step = Step { id: field(rest, "id"), x: field(rest, "x"), z: field(rest, "z"), baby: field(rest, "baby"), hops: field(rest, "hops"), data: field(rest, "data") };
        if step.id == id {
            out.push(step);
        }
    }
    out
}

/// `aiStep` 那一行里 `key=` 后面的值。
fn field<T: std::str::FromStr>(rest: &str, key: &str) -> T {
    let prefix = format!("{key}=");
    let text = rest.split(' ').find_map(|kv| kv.strip_prefix(prefix.as_str())).unwrap_or_else(|| panic!("aiStep 那一行没有 {key}：{rest}"));
    text.parse().unwrap_or_else(|_| panic!("aiStep 那一行的 {key} 读不了：{rest}"))
}

/// `<what> start id=<id>` 说了几次。
fn starts(lines: &[String], what: &str, id: u32) -> usize {
    let want = format!("{what} start id={id}");
    said(lines).iter().filter(|l| **l == want).count()
}

/// 物品名去掉 `minecraft:`（引擎里原版物品是短名，交过来的是全名）。
fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

// ---------------- 生物类型和属性 ----------------

// compat-bridge-mobs / 生物类型和属性 / 类型的各项
#[test]
fn type_fields() {
    let (s, _lock) = shared(MOD);
    let k = kind(s, "hopper");
    let t = types::get(k).expect("hopper 在引擎的类型表里");
    assert_eq!(t.id.as_str(), "rmc_test_mobs:hopper", "类型全名");
    assert_eq!(t.builder.category, MobCategory::Creature, "分类应是 CREATURE");
    assert!((t.builder.size[0] - 0.5).abs() < EPS, "宽应是 0.5，实际 {}", t.builder.size[0]);
    assert!((t.builder.size[1] - 0.75).abs() < EPS, "高应是 0.75，实际 {}", t.builder.size[1]);
    let eye = t.builder.eye_height.expect("写了 eyeHeight(0.6)，眼高不该是没写");
    assert!((eye - 0.6).abs() < EPS, "眼高应是 0.6，实际 {eye}");
    assert_eq!(t.builder.client_tracking_range, 10, "跟踪范围应是 10");
    // 引擎实际用的那份数值表也是这个尺寸
    let size = k.spec().size;
    assert!((size[0] - 0.5).abs() < EPS_F64 && (size[1] - 0.75).abs() < EPS_F64, "数值表里的尺寸应是 0.5×0.75，实际 {size:?}");
    assert_eq!(k.spec().name, "rmc_test_mobs:hopper", "存档名是类型全名");
}

// compat-bridge-mobs / 生物类型和属性 / 属性
#[test]
fn attributes() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let m = mob(&g, id);
    assert!((m.max_hp() as f64 - 6.0).abs() < EPS_F64, "最大生命应是 6，实际 {}", m.max_hp());
    assert!((m.attribute_value(Attribute::MaxHealth) - 6.0).abs() < EPS_F64, "最大生命属性应是 6，实际 {}", m.attribute_value(Attribute::MaxHealth));
    assert!((m.health as f64 - 6.0).abs() < EPS_F64, "放出来是满血 6，实际 {}", m.health);
    assert!((m.attribute_value(Attribute::MovementSpeed) - 0.3).abs() < EPS_F64, "移动速度应是 0.3，实际 {}", m.attribute_value(Attribute::MovementSpeed));
    assert!((m.kind.spec().speed as f64 - 0.3).abs() < EPS_F64, "数值表里的速度应是 0.3，实际 {}", m.kind.spec().speed);

    // 其余的和引擎的 AttributeSupplier::animal() 一样
    let got = &types::get(m.kind).expect("hopper 在类型表里").attributes;
    let animal = AttributeSupplier::animal();
    let mut others = 0;
    for &(a, v) in &animal.values {
        if matches!(a, Attribute::MaxHealth | Attribute::MovementSpeed) {
            continue;
        }
        others += 1;
        assert_eq!(got.get(a), Some(v), "{a:?} 应和 AttributeSupplier::animal() 一样");
        assert!((m.attribute_value(a) - v).abs() < EPS_F64, "这一只的 {a:?} 应是 {v}，实际 {}", m.attribute_value(a));
    }
    assert!(others > 0, "前提：animal() 里除了最大生命和速度还有别的属性");
    // animal() 没列的：只能是引擎默认值就是 0 的那几个（Java 的 createLivingAttributes 把它们按默认值列了出来），值也得是 0
    for &(a, v) in &got.values {
        if animal.get(a).is_none() {
            assert!(
                matches!(a, Attribute::Armor | Attribute::ArmorToughness | Attribute::KnockbackResistance) && v == 0.0,
                "animal() 里没有的属性 {a:?} = {v}：只该是默认值 0 的护甲、护甲韧性、击退抗性"
            );
        }
    }
}

// compat-bridge-mobs / 生物类型和属性 / 原型造不出来
#[test]
fn broken_prototype_is_skipped() {
    let (s, _lock) = shared(MOD);
    assert!(Kind::named("rmc_test_mobs:broken").is_none(), "构造函数抛异常的 broken 不该注册");
    assert!(!types::all().iter().any(|t| t.id.as_str() == "rmc_test_mobs:broken"), "类型表里不该有 broken");
    assert_eq!(count_lines(&s.log, &["rmc_test_mobs:broken"]), 1, "启动日志里应有一条带 rmc_test_mobs:broken 的错误：{:#?}", s.log);
    // 同一个 jar 的 hopper 照常可用
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g, 1);
    assert_eq!(steps(&lines, id).len(), 1, "hopper 照常走刻、照常回调：{lines:#?}");
}

// ---------------- Java 副本 ----------------

// compat-bridge-mobs / Java 副本 / 副本看到引擎的值
#[test]
fn copy_sees_engine_values() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(3.5, FLOOR, -2.5), true);
    let lines = ticks(&mut g, 1);
    let m = mob(&g, id);
    assert!((m.pos.x - 3.5).abs() < EPS_POS && (m.pos.z + 2.5).abs() < EPS_POS && m.baby(), "前提：走完这一刻它还在 (3.5, -2.5)、还是幼年：{:?}", m.pos);
    let seen = steps(&lines, id);
    assert_eq!(seen.len(), 1, "走一刻 aiStep 说一行：{lines:#?}");
    assert!((seen[0].x - 3.5).abs() < EPS_POS, "getX() 应是 3.5，记下的是 {}", seen[0].x);
    assert!((seen[0].z + 2.5).abs() < EPS_POS, "getZ() 应是 -2.5，记下的是 {}", seen[0].z);
    assert!(seen[0].baby, "isBaby() 应是真");
}

// compat-bridge-mobs / Java 副本 / 每只一个
#[test]
fn one_copy_each() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let a = spawn(s, &mut g, "hopper", DVec3::new(3.5, FLOOR, 0.5), false);
    let b = spawn(s, &mut g, "hopper", DVec3::new(-3.5, FLOOR, 0.5), false);
    assert_ne!(a, b, "前提：是两只");
    let lines = ticks(&mut g, 3);
    for id in [a, b] {
        let hops: Vec<i32> = steps(&lines, id).iter().map(|x| x.hops).collect();
        assert_eq!(hops, [1, 2, 3], "编号 {id} 的副本自己的字段每刻加一，走 3 刻是 3：{lines:#?}");
    }
}

// compat-bridge-mobs / Java 副本 / 没了就清掉
#[test]
fn copy_dropped_when_removed() {
    let (s, _lock) = shared(MOD);
    // 前面的测试丢掉的那些先清干净
    jvmbridge::flush_dropped();
    assert_eq!(copies(s), 0, "前提：开始时 Java 里没有活着的副本");
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    g.mob_ticks(1);
    assert_eq!(copies(s), 1, "前提：走过一刻，副本建了");

    let i = g.mobs.find(id).expect("hopper 还在");
    g.mobs.list.remove(i);
    assert!(g.mobs.get(id).is_none(), "前提：移除了");
    let before = jvmbridge::upcalls();
    g.mob_ticks(1);
    // 需求正文：世界里没有走桥的生物时每刻不为生物进 JVM
    assert_eq!(jvmbridge::upcalls(), before, "世界里没有走桥的生物，这一刻不该进 JVM");
    // 待清的编号平时跟着下一次生物回调带过去；这里没有下一次了，叫桥现在就带
    jvmbridge::flush_dropped();
    assert_eq!(copies(s), 0, "生物没了，Java 里活着的副本数应是 0");
}

// ---------------- 存档 ----------------

// compat-bridge-mobs / 存档 / 存了读回来
#[test]
fn save_and_read_back() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g, 5);
    assert_eq!(steps(&lines, id).last().map(|x| x.hops), Some(5), "前提：走 5 刻，这一只的 hops 是 5：{lines:#?}");

    // 存档：照 client 的 MobData::of
    let old = mob(&g, id).clone();
    let saved = old.save_ext();
    let data = saved.mod_data.clone().expect("重写了 addAdditionalSaveData，存档里应有它自己的数据");
    assert_eq!(data.get("Hops").and_then(|v| v.as_f64()), Some(5.0), "存档里 Hops 应是 5：{data:?}");
    // 过一遍文本，像真的写盘再读
    let text = serde_json::to_string(&data).expect("写成 json");
    let back: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).expect("读回 json");

    // 读档：照 client 的 MobData::back，放进另一局
    let mut g2 = game(s);
    let mut m = Mob::default();
    m.kind = old.kind;
    (m.pos, m.yaw, m.health, m.age) = (old.pos, old.yaw, old.health, old.age);
    m.load_ext(&SavedExt { attachments: saved.attachments.clone(), mod_data: Some(back), modifiers: saved.modifiers.clone() }, &g2.hooks);
    g2.mobs.restore(vec![m]);
    let new_id = g2.mobs.list.last().expect("读回来一只").id;
    assert_eq!(mob(&g2, new_id).kind, kind(s, "hopper"), "前提：读回来的是 hopper");

    // 对照：新放的一只第一刻说 hops=1
    let fresh = spawn(s, &mut g2, "hopper", DVec3::new(-3.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g2, 1);
    assert_eq!(steps(&lines, fresh).iter().map(|x| x.hops).collect::<Vec<_>>(), [1], "前提：没有存档数据的新副本从 0 起，第一刻是 1：{lines:#?}");
    // 读回来的那只：新副本的 hops 是 5，这一刻的 aiStep 加一，说 6
    assert_eq!(steps(&lines, new_id).iter().map(|x| x.hops).collect::<Vec<_>>(), [6], "新副本的 hops 应读回 5（这一刻加一以后说 6）：{lines:#?}");

    // 需求正文：没有重写存档方法的不为存档进 JVM
    let p = spawn(s, &mut g2, "plain", DVec3::new(0.5, FLOOR, 5.5), false);
    g2.mob_ticks(1);
    let before = jvmbridge::upcalls();
    let plain = mob(&g2, p).save_ext();
    assert_eq!(jvmbridge::upcalls(), before, "plain 没重写 addAdditionalSaveData，存档不该进 JVM");
    assert!(plain.mod_data.is_none(), "plain 没有自己的存档数据：{:?}", plain.mod_data);
}

// compat-bridge-mobs / 存档 / 同步数据
#[test]
fn synched_data() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g, 2);
    let data: Vec<i32> = steps(&lines, id).iter().map(|x| x.data).collect();
    assert_eq!(data, [8, 9], "默认 7，每刻读出来加一写回去，走 2 刻读到的是 9：{lines:#?}");
}

// ---------------- 原版的 Goal 对到引擎的 ----------------

// compat-bridge-mobs / 原版的 Goal 对到引擎的 / 清单
#[test]
fn goal_list() {
    let (s, _lock) = shared(MOD);
    let k = kind(s, "hopper");
    let class = &types::get(k).expect("hopper 在类型表里").builder.class;
    let goals = &class.goals;
    assert_eq!(goals.len(), 4, "行为选择器里应是四条：{goals:?}");
    assert!(class.target_goals.is_empty(), "目标选择器里没有：{:?}", class.target_goals);
    assert!(matches!(goals[0], (0, Goal::Float)), "第一条应是 (0, FloatGoal)：{:?}", goals[0]);
    assert!(matches!(goals[1], (2, Goal::Panic { speed, when: None }) if (speed - 1.25).abs() < EPS), "第二条应是 (2, PanicGoal 1.25)：{:?}", goals[1]);
    match goals[2] {
        (5, Goal::Tempt { speed, items, can_scare }) => {
            assert!((speed - 1.0).abs() < EPS, "TemptGoal 的速度应是 1.0，实际 {speed}");
            assert_eq!(items.iter().map(|i| short(i)).collect::<Vec<_>>(), ["wheat"], "引诱物品应只有 wheat：{items:?}");
            assert!(!can_scare, "canScare 应是假");
        }
        other => panic!("第三条应是 (5, TemptGoal 1.0, 小麦, false)：{other:?}"),
    }
    assert!(matches!(goals[3], (7, Goal::LookAtPlayer { distance }) if (distance - 6.0).abs() < EPS), "第四条应是 (7, LookAtPlayerGoal 6.0)：{:?}", goals[3]);

    // 放出来的一只跑的也是这四条（选择器在第一次想的时候建）
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(4.5, FLOOR, 0.5), false);
    g.mob_ticks(1);
    let list: Vec<(i32, &str)> = mob(&g, id).goal_selector().iter().map(|r| (r.priority, r.name)).collect();
    assert_eq!(list, [(0, "FloatGoal"), (2, "PanicGoal"), (5, "TemptGoal"), (7, "LookAtPlayerGoal")]);
}

// compat-bridge-mobs / 原版的 Goal 对到引擎的 / 被打会逃
#[test]
fn vanilla_goals_stay_out_of_jvm() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "plain", DVec3::new(4.5, FLOOR, 0.5), false);
    // 先站稳、建好选择器
    g.mob_ticks(5);
    let list: Vec<(i32, &str)> = mob(&g, id).goal_selector().iter().map(|r| (r.priority, r.name)).collect();
    assert_eq!(list, [(0, "FloatGoal"), (1, "PanicGoal")], "前提：plain 只有这两条原版 Goal");
    let at = hit(&mut g, id);
    let before = jvmbridge::upcalls();
    let mut fled = false;
    for _ in 0..20 {
        g.mob_ticks(1);
        fled |= mob(&g, id).doing() == Act::Flee;
    }
    assert_eq!(jvmbridge::upcalls(), before, "这 20 刻里不该进 JVM");
    let far = mob(&g, id).pos.distance(at);
    assert!(fled, "挨打后 20 刻里应逃过");
    assert!(far > FLEE_MIN, "应离挨打的位置远了（至少 {FLEE_MIN} 格），实际 {far}");

    // 对照：会进 JVM 的事计数要变，上面的"没有增加"才算数
    spawn(s, &mut g, "hopper", DVec3::new(-3.5, FLOOR, 0.5), false);
    g.mob_ticks(1);
    assert!(jvmbridge::upcalls() > before, "hopper 重写了 aiStep，走一刻应进 JVM");
}

// ---------------- 模组自己的 Goal ----------------

// compat-bridge-mobs / 模组自己的 Goal / 重写 canUse 加条件
#[test]
fn overridden_can_use_adds_condition() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let adult = spawn(s, &mut g, "scaredy", DVec3::new(4.5, FLOOR, 0.5), false);
    let baby = spawn(s, &mut g, "scaredy", DVec3::new(0.5, FLOOR, 6.5), true);
    g.mob_ticks(5);
    let adult_at = hit(&mut g, adult);
    let baby_at = hit(&mut g, baby);
    let log = Capture::start();
    let (mut adult_fled, mut baby_fled) = (false, false);
    for _ in 0..20 {
        g.mob_ticks(1);
        adult_fled |= mob(&g, adult).doing() == Act::Flee;
        baby_fled |= mob(&g, baby).doing() == Act::Flee;
    }
    let lines = log.lines();
    assert!(!mob(&g, adult).baby() && mob(&g, baby).baby(), "前提：一只成年、一只幼年");

    assert_eq!(starts(&lines, "scaredy", adult), 0, "成年的这条 start 次数应是 0：{:#?}", said(&lines));
    assert!(!adult_fled, "成年的不该逃");
    assert!(mob(&g, adult).pos.distance(adult_at) < FLEE_MIN, "成年的没逃，不该离开挨打的位置：挪了 {} 格", mob(&g, adult).pos.distance(adult_at));

    assert!(starts(&lines, "scaredy", baby) >= 1, "幼年的这条应开始过：{:#?}", said(&lines));
    assert!(baby_fled, "幼年的应逃过（start 里的 super.start() 回到引擎的 PanicGoal）");
    let far = mob(&g, baby).pos.distance(baby_at);
    assert!(far > FLEE_MIN, "幼年的应离挨打的位置远了（至少 {FLEE_MIN} 格），实际 {far}");
}

// compat-bridge-mobs / 模组自己的 Goal / 直接继承 Goal
#[test]
fn pure_goal_jumps() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "jumper", DVec3::new(3.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g, 9);
    assert_eq!(starts(&lines, "jumper", id), 0, "走 9 刻计数应是 0：{:#?}", said(&lines));
    let m = mob(&g, id);
    assert!(m.on_ground && (m.pos.y - FLOOR).abs() < LIFT_MIN, "前提：前 9 刻站在地上：y = {}，落地 {}", m.pos.y, m.on_ground);

    let log = Capture::start();
    let mut top = FLOOR;
    for _ in 0..10 {
        g.mob_ticks(1);
        top = top.max(mob(&g, id).pos.y);
    }
    let lines = log.lines();
    assert!(starts(&lines, "jumper", id) > 0, "再走几刻计数应大于 0：{:#?}", said(&lines));
    assert!(top > FLOOR + LIFT_MIN, "它应离过地（至少高出 {LIFT_MIN} 格），最高到 y = {top}");
}

// compat-bridge-mobs / 模组自己的 Goal / 导航
#[test]
fn navigation_moves_mob() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let start = DVec3::new(2.5, FLOOR, 4.5);
    let id = spawn(s, &mut g, "walker", start, false);
    for x in 2..=7 {
        assert_eq!(world::blocks::reg().block(View::block(&g.world, IVec3::new(x, 63, 4))).name, "stone", "前提：({x}, 63, 4) 是平地");
        assert_eq!(View::block(&g.world, IVec3::new(x, 64, 4)), world::AIR, "前提：({x}, 64, 4) 上面是空的");
    }
    let lines = ticks(&mut g, 60);
    let moved = mob(&g, id).pos.x - start.x;
    assert!(moved >= 2.0, "60 刻里应沿 x 走了至少 2 格，实际 {moved}；模组说的：{:#?}", said(&lines));
}

// ---------------- 每刻回调 ----------------

// compat-bridge-mobs / 每刻回调 / aiStep 每刻一次
#[test]
fn ai_step_once_per_tick() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let lines = ticks(&mut g, 5);
    assert_eq!(steps(&lines, id).len(), 5, "走 5 刻 aiStep 应被调 5 次：{lines:#?}");
}

// compat-bridge-mobs / 每刻回调 / 落脚点
#[test]
fn walk_target_value() {
    let (s, _lock) = shared(MOD);
    let k = kind(s, "hopper");
    let score = types::get(k).expect("hopper 在类型表里").builder.class.walk_target_value.expect("hopper 重写了 getWalkTargetValue，应登记了打分函数");
    let g = game(s);
    let r = world::blocks::reg();
    let (stone, grass, sand) = (IVec3::new(5, 64, 5), IVec3::new(6, 64, 5), IVec3::new(7, 64, 5));
    g.world.set(grass - IVec3::Y, r.default_of("grass_block").expect("有草方块"));
    g.world.set(sand - IVec3::Y, r.default_of("sand").expect("有沙子"));
    for (p, below) in [(stone, "stone"), (grass, "grass_block"), (sand, "sand")] {
        assert_eq!(r.block(View::block(&g.world, p - IVec3::Y)).name, below, "前提：{p} 脚下是 {below}");
        assert_eq!(View::light(&g.world, p), [15, 0], "前提：{p} 亮度满（天空光 15）");
    }
    let at = |p: IVec3| WalkTarget::new(k, p, &g.world, false);

    let got = score(&at(stone));
    assert!((got - 10.0).abs() < EPS_SCORE, "脚下是石头应是 10，实际 {got}");
    // 对照：引擎的 Animal 给石头的不是 10，上面的 10 是 Java 那边给的
    assert!((at(stone).animal() - 10.0).abs() > 1.0, "前提：Animal 给脚下石头的分不是 10（是 {}）", at(stone).animal());

    let got = score(&at(grass));
    assert!((got - 10.0).abs() < EPS_SCORE, "脚下是草方块应是 10（super 得到 Animal 给草方块的 10），实际 {got}");

    let want = at(sand).animal();
    assert!((want - 0.5).abs() < EPS_SCORE, "前提：Animal 给脚下沙子、亮度满的点是按亮度算的 0.5，实际 {want}");
    let got = score(&at(sand));
    assert!((got - want).abs() < EPS_SCORE, "脚下是沙子、亮度满应是 Animal 按亮度给的 {want}，实际 {got}");
}

// compat-bridge-mobs / 每刻回调 / 不掉东西
#[test]
fn should_drop_loot_false_drops_nothing() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    // 对照：同样的战利品表、没重写 shouldDropLoot 的 plain 掉一个小麦
    let p = spawn(s, &mut g, "plain", DVec3::new(2.5, FLOOR, 0.5), false);
    let got = g.kill(p, true);
    assert!(g.mobs.get(p).is_none_or(|m| !m.alive()), "前提：plain 确实死了");
    assert_eq!(got.iter().map(|x| (x.name(), x.count)).collect::<Vec<_>>(), [("wheat", 1)], "前提：plain 照战利品表掉一个小麦");

    let h = spawn(s, &mut g, "hopper", DVec3::new(-2.5, FLOOR, 0.5), false);
    // 先走一刻，副本建好
    g.mob_ticks(1);
    let got = g.kill(h, true);
    assert!(g.mobs.get(h).is_none_or(|m| !m.alive()), "前提：hopper 确实死了");
    assert!(got.is_empty(), "shouldDropLoot 返回假，不应有掉落物：{:?}", got.iter().map(|x| (x.name(), x.count)).collect::<Vec<_>>());
    assert!(g.drops().is_empty(), "世界里也不应有掉落物：{:?}", g.drops().iter().map(|x| (x.name(), x.count)).collect::<Vec<_>>());
}

// ---------------- 注册时问一遍的东西 ----------------

// compat-bridge-mobs / 注册时问一遍的东西 / 食物
#[test]
fn food_is_wheat() {
    let (s, _lock) = shared(MOD);
    let k = kind(s, "hopper");
    assert_eq!(k.spec().food, ["wheat"], "hopper 的食物应是 wheat 一种");
    let class = &types::get(k).expect("hopper 在类型表里").builder.class;
    assert_eq!(class.food.iter().map(|f| short(f)).collect::<Vec<_>>(), ["wheat"], "登记的 isFood 名单应只有 wheat：{:?}", class.food);
    // 对照：isFood 返回假的 plain 没有食物
    assert!(kind(s, "plain").spec().food.is_empty(), "plain 的 isFood 都是假，不该有食物：{:?}", kind(s, "plain").spec().food);
}

// compat-bridge-mobs / 注册时问一遍的东西 / 幼年尺寸
#[test]
fn baby_dimensions() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), true);
    let m = mob(&g, id);
    assert!(m.baby(), "前提：放的是幼年");
    assert!((m.width() - 0.25).abs() < EPS_F64, "幼年宽应是 0.25，实际 {}", m.width());
    assert!((m.height() - 0.375).abs() < EPS_F64, "幼年高应是 0.375，实际 {}", m.height());
    let eye = types::get(m.kind).expect("hopper 在类型表里").builder.class.baby_eye_height.expect("幼年眼高应登记了");
    assert!((eye - 0.3).abs() < EPS, "幼年眼高应是 0.3，实际 {eye}");
    // 对照：成年的是类型尺寸
    let adult = spawn(s, &mut g, "hopper", DVec3::new(-2.5, FLOOR, 0.5), false);
    let m = mob(&g, adult);
    assert!((m.width() - 0.5).abs() < EPS_F64 && (m.height() - 0.75).abs() < EPS_F64, "成年的应是 0.5×0.75，实际 {}×{}", m.width(), m.height());
}

// compat-bridge-mobs / 注册时问一遍的东西 / 引擎不调的重写
#[test]
fn ignored_override_warns() {
    let (s, _lock) = shared(MOD);
    assert_eq!(count_lines(&s.log, &["rmctest.mobs.Hopper", "getBreedOffspring"]), 1, "启动日志里应有一条带类名 rmctest.mobs.Hopper 和 getBreedOffspring 的警告：{:#?}", s.log);
}

// ---------------- 出错 ----------------

// compat-bridge-mobs / 出错 / aiStep 抛异常
#[test]
fn ai_step_throws() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "hopper", DVec3::new(2.5, FLOOR, 0.5), false);
    let before = ticks(&mut g, 1);
    assert_eq!(steps(&before, id).len(), 1, "前提：开关没开时 aiStep 照常：{before:#?}");

    let switch = Switch::on(s, "throw_ai_step");
    let lines = ticks(&mut g, 3);
    drop(switch);

    assert!(steps(&lines, id).is_empty(), "前提：这 3 刻 aiStep 每次都抛了（没走到说话那一行）：{lines:#?}");
    assert_eq!(count_lines(&lines, &["rmc_test_mobs:hopper", "aiStep"]), 1, "带 rmc_test_mobs:hopper 和 aiStep 的错误应只有一条：{lines:#?}");
    assert!(g.mobs.get(id).is_some_and(|m| m.alive()), "这只生物应还在");
    // 游戏接着跑：开关关了以后照常回调
    let after = ticks(&mut g, 1);
    assert_eq!(steps(&after, id).len(), 1, "开关关了以后 aiStep 照常：{after:#?}");
}

// compat-bridge-mobs / 出错 / canUse 抛异常
#[test]
fn can_use_throws() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let j = spawn(s, &mut g, "jumper", DVec3::new(3.5, FLOOR, 0.5), false);
    // jumper 自己只有这一条 Goal；"别的 Goal 照常"看同一个世界里 plain 的 PanicGoal
    let p = spawn(s, &mut g, "plain", DVec3::new(0.5, FLOOR, 6.5), false);

    let switch = Switch::on(s, "throw_can_use");
    let log = Capture::start();
    // 没出错时进世界 10 刻以后就跳（见 pure_goal_jumps）
    g.mob_ticks(15);
    let at = hit(&mut g, p);
    let mut fled = false;
    let mut top = FLOOR;
    for _ in 0..20 {
        g.mob_ticks(1);
        fled |= mob(&g, p).doing() == Act::Flee;
        top = top.max(mob(&g, j).pos.y);
    }
    let lines = log.lines();
    drop(switch);

    assert_eq!(starts(&lines, "jumper", j), 0, "canUse 抛异常，这条不该开始（start 次数是 0）：{:#?}", said(&lines));
    assert!(top < FLOOR + LIFT_MIN, "这条没开始，jumper 不该跳起来：最高到 y = {top}");
    assert_eq!(count_lines(&lines, &["rmc_test_mobs:jumper", "canUse"]), 1, "带 rmc_test_mobs:jumper 和 canUse 的错误应只有一条：{lines:#?}");
    assert!(g.mobs.get(j).is_some_and(|m| m.alive()), "jumper 应还在");
    assert!(fled, "别的 Goal 照常：plain 挨打后应逃过");
    let far = mob(&g, p).pos.distance(at);
    assert!(far > FLEE_MIN, "别的 Goal 照常：plain 应离挨打的位置远了（至少 {FLEE_MIN} 格），实际 {far}");
}
