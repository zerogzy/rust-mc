//! 场景测试：entity-types（openspec 变更 mod-entities，specs/entity-types/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_e`（`scenario_entity_*` 各有一个同 id、内容不同的）。
//!
//! 覆盖需求「叫声」（4 个场景）。
//!
//! 写法照 design.md D14：
//! - 文件里定义测试模组 `rmc_test_e`（[`TEST_E`]），每个测试先调 [`setup`]，用
//!   `modtest::install_test_mods_with(&[&TEST_E])` 装一次。
//! - [`TEST_E`] 注册两个类型：
//!   - `critter`：登记四个声音（平常叫声成体 `rmc_test_e:critter.ambient`、幼体 `rmc_test_e:critter.baby`、
//!     受伤 `rmc_test_e:critter.hurt`、死亡 `rmc_test_e:critter.death`）；最大生命 8（打 1 下不会死）。
//!   - `quiet`：不登记声音（`Sounds::default()`，全是空串）。
//! - 生物的叫声由 `Mobs` 放进 `mobs.out.events`（`Event::Cry`），方块那边的声音在 `lv.events`（`Event::Sound`，
//!   `Game::sounds` 只看这一边）。这里两边都收（[`heard`]），只数测试开始以后新放的。

use glam::DVec3;
use modtest::{Game, RulesDir};
use sim::hooks::{ModDef, Registrar};
use sim::level::Event as Ev;
use sim::mob::Kind;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory, Sounds};

/// 位置的容差。
const EPS: f64 = 1e-6;

const AMBIENT: &str = "rmc_test_e:critter.ambient";
const BABY: &str = "rmc_test_e:critter.baby";
const HURT: &str = "rmc_test_e:critter.hurt";
const DEATH: &str = "rmc_test_e:critter.death";

// ---------------- 测试模组 rmc_test_e ----------------

/// 测试模组 `rmc_test_e`：注册 `critter`、`quiet`（见文件头）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e };

fn init_e(r: &mut Registrar) {
    // 都登记不掉落，免得启动时每局写一条「要掉落」的警告（和叫声无关）
    let class = EntityClass::animal().should_drop_loot(false).sounds(Sounds { ambient: AMBIENT, baby_ambient: BABY, hurt: HURT, death: DEATH });
    let critter = r.entity_type("critter", EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.4, 0.95));
    r.entity_attributes(critter, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0));

    let quiet = r.entity_type("quiet", EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(false).sounds(Sounds::default()), MobCategory::Creature));
    r.entity_attributes(quiet, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0));
}

// ---------------- 辅助 ----------------

/// 每个测试先调：装上 `rmc_test_a`、`rmc_test_b`、`rmc_test_e`（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&TEST_E]);
}

fn kind(name: &str) -> Kind {
    Kind::named(name).unwrap_or_else(|| panic!("按全名查得到 {name}"))
}

/// 只装 [`TEST_E`] 的一局；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_E], rules.path()).expect("rmc_test_e 启动成功");
    (g, rules)
}

/// 两边事件列表现在的长度（之后 [`heard`] 只数这以后的）。
type Mark = (usize, usize);

fn mark(g: &Game) -> Mark {
    (g.mobs.out.events.len(), g.lv.events.len())
}

/// 从 `from` 以后放过的所有声音：(声音名, 位置)。生物那边的 `Cry` 和方块那边的 `Sound` 都算。
fn heard(g: &Game, from: Mark) -> Vec<(String, DVec3)> {
    let mut out = Vec::new();
    for e in &g.mobs.out.events[from.0..] {
        match e {
            Ev::Cry { name, pos, .. } => out.push((name.to_string(), *pos)),
            Ev::Sound { name, pos, .. } => out.push((name.clone(), *pos)),
            _ => {}
        }
    }
    for e in &g.lv.events[from.1..] {
        match e {
            Ev::Cry { name, pos, .. } => out.push((name.to_string(), *pos)),
            Ev::Sound { name, pos, .. } => out.push((name.clone(), *pos)),
            _ => {}
        }
    }
    out
}

fn count(s: &[(String, DVec3)], name: &str) -> usize {
    s.iter().filter(|(n, _)| n == name).count()
}

/// 玩家打编号 `id` 的生物一下（伤害 1），确认挨了打、没死。返回挨打时它的位置。
fn hit_once(g: &mut Game, id: u32) -> DVec3 {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let pos = g.mobs.list[i].pos;
    let from = g.player.pos;
    let hit = g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    assert!(hit, "前提：这一下打中了");
    let m = g.mobs.get(id).expect("挨打后还在列表里");
    assert!(m.alive() && m.health > 0.0, "前提：打一下没死（血 {}）", m.health);
    assert!(m.health < m.max_hp(), "前提：确实挨了打（血 {}，满血 {}）", m.health, m.max_hp());
    pos
}

// ---------------- 叫声 ----------------

// entity-types / 叫声 / 挨打出受伤声
#[test]
fn hurt_sound() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(kind("rmc_test_e:critter"), DVec3::new(3.5, 64.0, 0.5), false, false);
    assert!(!g.mobs.get(id).expect("放出来了").baby(), "前提：放的是成体");
    let from = mark(&g);
    let pos = hit_once(&mut g, id);
    let s = heard(&g, from);
    let hurts: Vec<_> = s.iter().filter(|(n, _)| n == HURT).collect();
    assert_eq!(hurts.len(), 1, "应放了恰好一次 {HURT}，实际放过的声音：{s:?}");
    assert!(hurts[0].1.distance(pos) < EPS, "受伤声应在它的位置 {pos}，实际在 {}", hurts[0].1);
}

// entity-types / 叫声 / 死亡出死亡声
#[test]
fn death_sound() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(kind("rmc_test_e:critter"), DVec3::new(3.5, 64.0, 0.5), false, false);
    assert!(!g.mobs.get(id).expect("放出来了").baby(), "前提：放的是成体");
    let pos = g.mobs.get(id).expect("放出来了").pos;
    let from = mark(&g);
    g.kill(id, true);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "前提：被打死了");
    let s = heard(&g, from);
    let deaths: Vec<_> = s.iter().filter(|(n, _)| n == DEATH).collect();
    assert_eq!(deaths.len(), 1, "应放了恰好一次 {DEATH}，实际放过的声音：{s:?}");
    assert!(deaths[0].1.distance(pos) < EPS, "死亡声应在它的位置 {pos}，实际在 {}", deaths[0].1);
    assert_eq!(count(&s, HURT), 0, "被打死时不应放受伤声，实际放过的声音：{s:?}");
}

// entity-types / 叫声 / 幼体的平常叫声
#[test]
fn baby_ambient_sound() {
    let (mut g, _rules) = game();
    // 玩家在 (0.5, 64, 0.5)，幼体放在 4 格外
    let p = g.player.pos;
    let id = g.mobs.spawn(kind("rmc_test_e:critter"), p + DVec3::new(4.0, 0.0, 0.0), true, false);
    assert!(g.mobs.get(id).expect("放出来了").baby(), "前提：放的是幼体");
    assert!((g.mobs.get(id).expect("放出来了").pos.distance(p) - 4.0).abs() < EPS, "前提：幼体在玩家 4 格外");
    let from = mark(&g);
    g.mob_ticks(4000);
    let m = g.mobs.get(id).expect("4000 刻后幼体还在");
    assert!(m.alive() && m.baby(), "前提：4000 刻里一直是活着的幼体（age {}）", m.age);
    let s = heard(&g, from);
    assert!(count(&s, BABY) >= 1, "4000 刻里 {BABY} 应至少放过一次，实际 0 次（放过 {} 个声音）", s.len());
    assert_eq!(count(&s, AMBIENT), 0, "幼体不应放成体的平常叫声 {AMBIENT}");
}

// entity-types / 叫声 / 没登记就不出声
#[test]
fn no_sounds_when_not_registered() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(kind("rmc_test_e:quiet"), DVec3::new(3.5, 64.0, 0.5), false, false);
    assert!(!g.mobs.get(id).expect("放出来了").baby(), "前提：放的是成体");
    let from = mark(&g);
    hit_once(&mut g, id);
    let s = heard(&g, from);
    assert!(s.is_empty(), "没登记声音的类型挨打不应放任何声音，实际：{s:?}");
}
