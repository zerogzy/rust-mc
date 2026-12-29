//! 场景测试：entity-types（openspec 变更 mod-entities，specs/entity-types/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_e`，并且断言种类编号和总数，不能有别的模组注册实体。
//!
//! 覆盖需求「注册实体类型」（5 个场景）和「默认属性」（4 个场景）。
//!
//! 写法照 design.md D14：
//! - 文件里定义测试模组 `rmc_test_e`（[`TEST_E`]），每个测试先调 [`setup`]，用
//!   `modtest::install_test_mods_with(&[&TEST_E])` 装一次（`rmc_test_a`、`rmc_test_b` 不注册实体类型，所以
//!   `rmc_test_e` 是唯一注册实体类型的模组）。
//! - [`TEST_E`] 只注册两个类型，先 `critter` 后 `beast`，所以编号是 11、12，种类一共 13 种：
//!   - `critter`：分类 `Creature`，`sized(0.4, 0.95)`；属性是动物的默认值、最大生命改成 8、移动速度改成 0.16。
//!   - `beast`：只写分类（不写尺寸，取默认 0.6×1.8）；属性是动物的默认值，什么都不改。
//!   「不写尺寸取默认值」「不改时是默认值」两个场景都用 `beast`。
//! - 启动失败的场景不装全局：另外定义 id 同为 `rmc_test_e` 的模组，用 `sim::hooks::build_all` 建，断言返回 `Err`。

use glam::DVec3;
use modtest::{Game, RulesDir};
use sim::hooks::{Env, ModDef, Registrar, build_all};
use sim::mob::Kind;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, MobCategory};
use std::sync::OnceLock;

const EPS: f64 = 1e-6;

// ---------------- 测试模组 rmc_test_e ----------------

/// 测试模组 `rmc_test_e`：先注册 `critter`，再注册 `beast`（见文件头）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e };

/// 第一次初始化（装全局注册表那次）注册返回的键：[critter, beast]。
static KEYS: OnceLock<[EntityKey; 2]> = OnceLock::new();

fn init_e(r: &mut Registrar) {
    let critter = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
    r.entity_attributes(critter, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0).add(Attribute::MovementSpeed, 0.16));
    let beast = r.entity_type("beast", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature));
    r.entity_attributes(beast, AttributeSupplier::animal());
    let _ = KEYS.set([critter, beast]);
}

/// 每个测试先调：装上 `rmc_test_a`、`rmc_test_b`、`rmc_test_e`（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&TEST_E]);
}

/// 用 `rmc_test_e` 建一局，放一只 `kind`，返回 (血量, 血量上限)。
fn spawn_one(kind: Kind) -> (f32, f32) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_E], rules.path()).expect("用 rmc_test_e 建一局");
    let id = g.spawn_egg(kind, DVec3::new(0.5, 64.0, 3.5)).expect("刷怪蛋放一只不应被取消");
    let m = g.mobs.get(id).expect("放出来的生物在列表里");
    assert_eq!(m.kind, kind, "放出来的是这个种类");
    (m.health, m.max_hp())
}

/// 用 `init` 建一份只有一个模组 `rmc_test_e` 的模组列表（不装），期望启动失败，返回报错信息。
fn build_err(init: fn(&mut Registrar)) -> String {
    let m = ModDef { id: "rmc_test_e", deps: &[], init };
    let rules = RulesDir::new();
    match build_all(&[&m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("期望启动失败，结果通过了"),
        Err(e) => e,
    }
}

// ---------------- 注册实体类型 ----------------

// entity-types / 注册实体类型 / 注册后按全名查得到
#[test]
fn registered_type_found_by_full_name() {
    setup();
    let k = Kind::named("rmc_test_e:critter").expect("按 rmc_test_e:critter 应查得到");
    let s = k.spec();
    assert_eq!(s.name, "rmc_test_e:critter", "存档名是全名");
    assert!((s.size[0] - 0.4).abs() < EPS, "宽应是 0.4，实际 {}", s.size[0]);
    assert!((s.size[1] - 0.95).abs() < EPS, "高应是 0.95，实际 {}", s.size[1]);
    assert_eq!(Kind::named("critter"), None, "按短名 critter 不应查得到");
    // 注册返回的键里有全名和种类编号
    let keys = KEYS.get().expect("rmc_test_e 初始化过");
    assert_eq!(keys[0].id.to_string(), "rmc_test_e:critter");
    assert_eq!(keys[0].kind, k);
}

// entity-types / 注册实体类型 / 编号接在原有的后面
#[test]
fn ids_follow_builtin() {
    setup();
    let critter = Kind::named("rmc_test_e:critter").expect("critter 已注册");
    let beast = Kind::named("rmc_test_e:beast").expect("beast 已注册");
    assert_eq!(critter.index(), 8, "critter 的编号");
    assert_eq!(beast.index(), 9, "beast 的编号");
    assert!(!critter.is_builtin() && !beast.is_builtin());
    assert_eq!(Kind::count(), 10, "生物种类一共 10 种（原有 8 + rmc_test_e 的 2 种）");
    assert_eq!(Kind::all().count(), 10);
    let keys = KEYS.get().expect("rmc_test_e 初始化过");
    assert_eq!(keys[0].kind.index(), 8, "注册 critter 返回的键里的编号");
    assert_eq!(keys[1].kind.index(), 9, "注册 beast 返回的键里的编号");
    assert_eq!(keys[1].id.to_string(), "rmc_test_e:beast");
}

// entity-types / 注册实体类型 / 不写尺寸取默认值
#[test]
fn default_size_when_not_sized() {
    setup();
    // beast 只写了分类
    let beast = Kind::named("rmc_test_e:beast").expect("beast 已注册");
    let s = beast.spec();
    assert!((s.size[0] - 0.6).abs() < EPS, "宽应是 0.6，实际 {}", s.size[0]);
    assert!((s.size[1] - 1.8).abs() < EPS, "高应是 1.8，实际 {}", s.size[1]);
}

// entity-types / 注册实体类型 / 同名注册两次
#[test]
fn duplicate_name_fails() {
    fn init(r: &mut Registrar) {
        let a = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
        r.entity_attributes(a, AttributeSupplier::animal());
        let _ = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
    }
    let err = build_err(init);
    assert!(err.contains("rmc_test_e:critter"), "报错里应有 rmc_test_e:critter，实际是：{err}");
}

// entity-types / 注册实体类型 / 路径不合法
#[test]
fn bad_path_fails() {
    fn init(r: &mut Registrar) {
        let _ = r.entity_type("Bad Name", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature));
    }
    let err = build_err(init);
    assert!(err.contains("rmc_test_e"), "报错里应有模组 id rmc_test_e，实际是：{err}");
    assert!(err.contains("Bad Name"), "报错里应有 Bad Name，实际是：{err}");
}

// entity-types / 注册实体类型 / 注册到原版的命名空间
#[test]
fn registers_into_minecraft() {
    fn init(r: &mut Registrar) {
        let k = r.in_namespace("minecraft", |r| r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature)));
        r.entity_attributes(k, AttributeSupplier::animal());
    }
    let rules = RulesDir::new();
    let b = build_all(&[&ModDef { id: "rmc_test_e", deps: &[], init }], &Env { rules_dir: rules.path().to_path_buf() }).expect("启动成功");
    let [t] = &b.entities[..] else { panic!("应正好一种") };
    assert_eq!((t.id.as_str(), t.spec.name), ("minecraft:critter", "minecraft:critter"), "全名和存档名");
}

// entity-types / 注册实体类型 / 和原有的种类重名
#[test]
fn clashes_with_builtin() {
    fn init(r: &mut Registrar) {
        let _ = r.in_namespace("minecraft", |r| r.entity_type("cow", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature)));
    }
    let err = build_err(init);
    assert!(err.contains("rmc_test_e") && err.contains("minecraft:cow"), "{err}");
}

// ---------------- 默认属性 ----------------

// entity-types / 默认属性 / 生成出来的血量和速度
#[test]
fn spawned_health_and_speed() {
    setup();
    // critter 的属性：动物的默认值，最大生命改成 8，移动速度改成 0.16
    let critter = Kind::named("rmc_test_e:critter").expect("critter 已注册");
    let (hp, max) = spawn_one(critter);
    assert!((hp as f64 - 8.0).abs() < EPS, "血量应是 8，实际 {hp}");
    assert!((max as f64 - 8.0).abs() < EPS, "血量上限应是 8，实际 {max}");
    let speed = critter.spec().speed;
    assert!((speed as f64 - 0.16).abs() < EPS, "种类的速度应是 0.16，实际 {speed}");
}

// entity-types / 默认属性 / 不改时是默认值
#[test]
fn default_attributes() {
    setup();
    // beast 的属性：动物的默认值，什么都没改
    let beast = Kind::named("rmc_test_e:beast").expect("beast 已注册");
    let (hp, _) = spawn_one(beast);
    assert!((hp as f64 - 20.0).abs() < EPS, "血量应是 20，实际 {hp}");
    let speed = beast.spec().speed;
    assert!((speed as f64 - 0.7).abs() < EPS, "种类的速度应是 0.7，实际 {speed}");
}

// entity-types / 默认属性 / 没登记属性
#[test]
fn missing_attributes_fails() {
    fn init(r: &mut Registrar) {
        let _ = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
    }
    let err = build_err(init);
    assert!(err.contains("rmc_test_e:critter"), "报错里应有 rmc_test_e:critter，实际是：{err}");
}

// entity-types / 默认属性 / 属性登记两次
#[test]
fn attributes_twice_fails() {
    fn init(r: &mut Registrar) {
        let a = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
        r.entity_attributes(a, AttributeSupplier::animal());
        r.entity_attributes(a, AttributeSupplier::animal().add(Attribute::MaxHealth, 8.0));
    }
    let err = build_err(init);
    assert!(err.contains("rmc_test_e:critter"), "报错里应有 rmc_test_e:critter，实际是：{err}");
}
