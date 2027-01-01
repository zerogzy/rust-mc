//! mod-fluids 能力在 sim 层的场景测试（openspec 变更 mod-fluids，规格 `specs/mod-fluids/spec.md`）：
//! 流体的登记、模组流体在世界里流、桶、模组流体的存档。流体用测试模组 `rmc_test_fluid`（`modtest::testfluid`）。
//!
//! 没写在这里的场景：
//! - 模组流体在世界里流 / 水和岩浆照旧：在 `../integration_mods/fluid_baseline.rs`；
//! - 玩家在模组流体里的移动（自带的减速、默认的动不了、像水的能游泳、不能游泳的、被推着走）：在 `mod_fluids_player.rs`；
//! - 模组流体的画面（用登记的贴图和颜色、没登记的画成缺失贴图、重复登记报错、网格里分得清、不同流体之间有面）：在 client。
//!
//! 只测了 sim 那一半、另一半在 client 的场景：
//! - 桶的六个右键场景：这里直接给 `Edits::use_bucket` 点到的格子和面；真实右键的视线（含空桶的视线穿过流动的流体）在 client；
//! - 存了再读、旧存档：这里只走方块的存档名字和计划刻的存取接口；真的存档文件读写在 client。

use glam::{DVec3, IVec3};
use modtest::testfluid::{self, EMPTY_SOUND, FILL_SOUND};
use modtest::{Game, RulesDir, block, stack};
use sim::hooks::{Env, ModDef, Registrar, build_all};
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::place::Edits;
use sim::uses::Hand;
use std::collections::BTreeMap;
use world::blocks::{BlockProps, FluidProps, FluidTypeProps, ItemProps, Registry, reg};
use world::{AIR, BlockId, STONE};

const SYRUP: &str = "rmc_test_fluid:syrup";
const SPRING: &str = "rmc_test_fluid:spring";
const GLUE: &str = "rmc_test_fluid:glue";
const SYRUP_BUCKET: &str = "rmc_test_fluid:syrup_bucket";

// ---------------- 辅助 ----------------

fn install() {
    modtest::install_test_mods_with(&[&testfluid::MOD]);
}

/// 一局平地：y < 64 是石头，上面是空气。
fn game() -> Game {
    install();
    let rules = RulesDir::new();
    Game::new(&[], rules.path()).expect("建一局")
}

fn at(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

/// 在世界上做一次改动，写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let (r, changed) = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        let r = f(&mut e);
        e.flush();
        (r, e.finish())
    };
    for (p, id) in changed {
        g.world.set(IVec3::from(p), id);
    }
    r
}

/// 放一格，会通知邻居、给流体排计划刻（`world.set` 不会）。
fn put(g: &mut Game, p: IVec3, id: BlockId) {
    edit(g, |e| e.set(p, id));
}

/// 这一格的方块名和 `level`（0 源，1..=7 是量 8-level 的流动，8 起是下落）；没有 `level` 的是 None。
fn cell(g: &Game, p: IVec3) -> (&'static str, Option<u32>) {
    let id = g.world.block(p);
    (reg().block(id).name, reg().get(id, "level").map(|v| v.parse().expect("level 是数字")))
}

fn is(g: &Game, p: IVec3, name: &str) -> bool {
    cell(g, p).0 == name
}

fn is_source(g: &Game, p: IVec3, name: &str) -> bool {
    cell(g, p) == (name, Some(0))
}

/// 不是下落的 `name` 在这一格的量；别的方块、下落的都是 None。
fn amount(g: &Game, p: IVec3, name: &str) -> Option<u32> {
    match cell(g, p) {
        (n, Some(l @ 0..=7)) if n == name => Some(8 - l),
        _ => None,
    }
}

/// 出生点附近 25×25、y 60..=70 的全部方块状态。
fn snapshot(g: &Game) -> BTreeMap<[i32; 3], BlockId> {
    let mut m = BTreeMap::new();
    for y in 60..=70 {
        for z in -12..=12 {
            for x in -12..=12 {
                m.insert([x, y, z], g.world.block(at(x, y, z)));
            }
        }
    }
    m
}

/// 手里拿着 `held` 用桶点 `hit` 的顶面（`BucketItem.use`，像 client 那样在视线算完以后调），返回之后手里的东西。
/// 换出来放不进手里的东西应该没有（都只拿一个）。
fn use_bucket(g: &mut Game, hit: IVec3, held: Stack, creative: bool) -> Slot {
    let mut held = Some(held);
    let give = edit(g, |e| {
        let mut h = Hand {
            held: &mut held,
            creative,
            hungry: true,
            ate: None,
            eye: DVec3::new(0.5, 65.62, 0.5),
            give: Vec::new(),
            hotbar: None,
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        e.use_bucket(hit, IVec3::Y, &mut h);
        h.give
    });
    assert!(give.is_empty(), "只拿一个桶，不该有放不下的东西：{give:?}");
    held
}

fn named(s: Slot) -> Option<(&'static str, u8)> {
    s.map(|s| (s.name(), s.count))
}

fn sound_names(g: &Game) -> Vec<String> {
    g.sounds().into_iter().map(|(n, _)| n).collect()
}

/// 只装一个模组 `rmc_test_bad` 建注册表，返回报错。
fn build_bad(init: fn(&mut Registrar)) -> Result<(), String> {
    let m = ModDef { id: "rmc_test_bad", deps: &[], init };
    build_all(&[&m], &Env::default()).map(|_| ())
}

fn assert_err_has(init: fn(&mut Registrar), id: &str) {
    match build_bad(init) {
        Ok(()) => panic!("期望启动报错（{id}），结果通过了"),
        Err(e) => assert!(e.contains(id), "报错里应有 {id}：{e}"),
    }
}

// ---------------- 流体的登记 ----------------

// 能力 mod-fluids / 需求 流体的登记 / 场景 默认值
#[test]
fn defaults() {
    install();
    let (k, source) = reg().fluid(GLUE).expect("查得到 glue");
    assert!(source);
    let d = reg().fluid_def(k);
    assert_eq!(d.props.slope_find_distance, 4);
    assert_eq!(d.props.level_decrease_per_block, 1);
    assert_eq!(d.props.explosion_resistance, 1.0);
    assert_eq!(d.props.tick_rate, 5);
    assert_eq!(d.ty.density, 1000);
    assert_eq!(d.ty.temperature, 300);
    assert_eq!(d.ty.viscosity, 1000);
    assert_eq!(d.ty.light_level, 0);
    assert_eq!(d.ty.motion_scale, 0.014);
    assert!(d.ty.can_swim);
    assert!(d.ty.can_push_entity);
    assert!(!d.ty.is_water_like);
    assert!(!d.ty.can_convert_to_source);
}

// 能力 mod-fluids / 需求 流体的登记 / 场景 源和流动两个 id
#[test]
fn source_and_flowing_ids() {
    install();
    let (a, a_source) = reg().fluid(SYRUP).expect("查得到 syrup");
    let (b, b_source) = reg().fluid("rmc_test_fluid:flowing_syrup").expect("查得到 flowing_syrup");
    assert_eq!(a, b, "两个 id 是同一种流体");
    assert!(a_source);
    assert!(!b_source);
    let d = reg().fluid_def(a);
    assert_eq!(reg().block(d.block.expect("syrup 有方块")).name, SYRUP);
    assert_eq!(reg().item_of(d.bucket.expect("syrup 有桶")).expect("桶是物品").name, SYRUP_BUCKET);
}

// 能力 mod-fluids / 需求 流体的登记 / 场景 重名报错
#[test]
fn duplicate_id_fails() {
    assert_err_has(
        |r| {
            let ty = r.fluid_type("kind", FluidTypeProps::of());
            r.fluid("dup", "flowing_a", ty, FluidProps::of());
            r.fluid("dup", "flowing_b", ty, FluidProps::of());
        },
        "rmc_test_bad:dup",
    );
}

// 能力 mod-fluids / 需求 流体的登记 / 场景 数值不合法报错
#[test]
fn bad_numbers_fail() {
    // 先看刚好合法的能过，保证下面四次是数值的错（范围见 design.md D2）
    build_bad(|r| {
        let ty = r.fluid_type("kind", FluidTypeProps::of().light_level(15).viscosity(0));
        r.fluid("fine", "flowing_fine", ty, FluidProps::of().level_decrease_per_block(1).tick_rate(1));
    })
    .expect("刚好合法的数值能登记");
    assert_err_has(
        |r| {
            r.fluid_type("too_bright", FluidTypeProps::of().light_level(16));
        },
        "rmc_test_bad:too_bright",
    );
    assert_err_has(
        |r| {
            r.fluid_type("too_thin", FluidTypeProps::of().viscosity(-1));
        },
        "rmc_test_bad:too_thin",
    );
    assert_err_has(
        |r| {
            let ty = r.fluid_type("kind", FluidTypeProps::of());
            r.fluid("endless", "flowing_a", ty, FluidProps::of().level_decrease_per_block(0));
        },
        "rmc_test_bad:endless",
    );
    assert_err_has(
        |r| {
            let ty = r.fluid_type("kind", FluidTypeProps::of());
            r.fluid("instant", "flowing_a", ty, FluidProps::of().tick_rate(0));
        },
        "rmc_test_bad:instant",
    );
}

// 能力 mod-fluids / 需求 流体的登记 / 场景 第二个桶报错
#[test]
fn second_bucket_fails() {
    assert_err_has(
        |r| {
            let ty = r.fluid_type("kind", FluidTypeProps::of());
            let f = r.fluid("oil", "flowing_oil", ty, FluidProps::of());
            r.fluid_block("oil", f, BlockProps::liquid());
            r.bucket("first_pail", f, ItemProps::of().stacks_to(1));
            r.bucket("second_pail", f, ItemProps::of().stacks_to(1));
        },
        "rmc_test_bad:second_pail",
    );
}

/// 不带模组和带 `rmc_test_fluid` 的两份注册表。
fn two_registries() -> (Registry, Registry) {
    let build = |mods: &[&ModDef]| build_all(mods, &Env::default()).unwrap_or_else(|e| panic!("建注册表：{e}")).registry;
    let (plain, with) = (build(&[]), build(&[&testfluid::MOD]));
    assert!(plain.fluid(SYRUP).is_none() && with.fluid(SYRUP).is_some(), "一份没有 syrup，一份有");
    (plain, with)
}

// 能力 mod-fluids / 需求 流体的登记 / 场景 原有编号不变
#[test]
fn old_ids_unchanged() {
    let (plain, with) = two_registries();
    assert!(plain.states.len() > 1000 && plain.items.len() > 1000, "原版内容都在");
    for id in 0..plain.states.len() as BlockId {
        assert_eq!(plain.full_id(id), with.full_id(id), "方块状态 {id}");
    }
    for (i, a) in plain.items.iter().enumerate() {
        let b = &with.items[i];
        assert_eq!((a.id, a.name, a.ident), (b.id, b.name, b.ident), "第 {i} 个物品");
    }
}

// ---------------- 模组流体在世界里流 ----------------

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 流到头会停
#[test]
fn flow_stops() {
    let mut g = game();
    put(&mut g, at(0, 64, 0), block(SYRUP));
    g.tick(200);
    let east = |g: &Game| [1, 2, 3].map(|x| amount(g, at(x, 64, 0), SYRUP));
    assert_eq!(east(&g), [Some(6), Some(4), Some(2)]);
    assert_eq!(g.world.block(at(4, 64, 0)), AIR);
    let before = snapshot(&g);
    g.tick(100);
    assert_eq!(snapshot(&g), before, "停了以后不再变");
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 流速
#[test]
fn flow_speed() {
    let mut g = game();
    put(&mut g, at(0, 64, 0), block(SYRUP));
    g.tick(9);
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        assert_eq!(g.world.block(at(0, 64, 0) + d), AIR, "第 9 刻，{d}");
    }
    g.tick(2);
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        assert!(is(&g, at(0, 64, 0) + d, SYRUP), "第 11 刻，{d}：{:?}", cell(&g, at(0, 64, 0) + d));
    }
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 往坑里流
#[test]
fn flows_to_hole() {
    let mut g = game();
    g.world.set(at(2, 63, 0), AIR);
    put(&mut g, at(0, 64, 0), block(SYRUP));
    g.tick(100);
    assert!(is(&g, at(1, 64, 0), SYRUP), "正东：{:?}", cell(&g, at(1, 64, 0)));
    for p in [at(-1, 64, 0), at(0, 64, 1), at(0, 64, -1)] {
        assert_eq!(g.world.block(p), AIR, "{p}");
    }
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 往下落
#[test]
fn falls_down() {
    let mut g = game();
    // 源在 y = 69，下面 64..=68 五格空气，63 是石头
    put(&mut g, at(0, 69, 0), block(SYRUP));
    g.tick(200);
    for y in 64..=68 {
        let c = cell(&g, at(0, y, 0));
        assert!(c.0 == SYRUP && c.1.is_some_and(|l| l >= 8), "y = {y} 应是下落的 syrup：{c:?}");
    }
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        assert!(is(&g, at(0, 64, 0) + d, SYRUP), "最底下那格的 {d}：{:?}", cell(&g, at(0, 64, 0) + d));
    }
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 源没了会退掉
#[test]
fn recedes_without_source() {
    let mut g = game();
    let empty = snapshot(&g);
    put(&mut g, at(0, 64, 0), block(SYRUP));
    g.tick(200);
    assert!(is(&g, at(3, 64, 0), SYRUP), "先流开了");
    put(&mut g, at(0, 64, 0), AIR);
    g.tick(300);
    assert_eq!(snapshot(&g), empty, "附近没有 syrup，和没倒过一样");
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 能成源的生成新的源
#[test]
fn new_source_only_when_allowed() {
    let mut g = game();
    // spring 最多流出 7 格、syrup 3 格，两处隔 12 格互不碰到
    for (z, name) in [(-6, SPRING), (6, SYRUP)] {
        put(&mut g, at(0, 64, z), block(name));
        put(&mut g, at(2, 64, z), block(name));
    }
    g.tick(100);
    assert!(is_source(&g, at(1, 64, -6), SPRING), "spring 中间：{:?}", cell(&g, at(1, 64, -6)));
    // 不是源，但确实流到了：旁边是源（8），降 2 级是 6
    assert_eq!(amount(&g, at(1, 64, 6), SYRUP), Some(6), "syrup 中间：{:?}", cell(&g, at(1, 64, 6)));
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 水平方向不顶掉水
#[test]
fn sideways_keeps_water() {
    let mut g = game();
    let before = snapshot(&g);
    put(&mut g, at(0, 64, 0), block(SYRUP));
    put(&mut g, at(2, 64, 0), block("water"));
    g.tick(200);
    assert!(is_source(&g, at(2, 64, 0), "water"), "{:?}", cell(&g, at(2, 64, 0)));
    assert!(is_source(&g, at(0, 64, 0), SYRUP), "{:?}", cell(&g, at(0, 64, 0)));
    for (p, id) in snapshot(&g) {
        let name = reg().block(id).name;
        assert!(id == before[&p] || name == SYRUP || name == "water", "{p:?} 生成了 {name}");
    }
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 从上面顶掉水
#[test]
fn from_above_replaces_water() {
    let mut g = game();
    // 地面里的一格水源：四面和底都是石头
    let w = at(0, 63, 0);
    g.world.set(w, block("water"));
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z, IVec3::NEG_Y] {
        assert_eq!(g.world.block(w + d), STONE);
    }
    put(&mut g, w + IVec3::Y, block(SYRUP));
    g.tick(100);
    assert!(is(&g, w, SYRUP), "{:?}", cell(&g, w));
}

// 能力 mod-fluids / 需求 模组流体在世界里流 / 场景 冲掉草
#[test]
fn washes_grass_away() {
    let mut g = game();
    let p = at(1, 64, 0);
    // 草要长在草方块上，不然邻居一更新自己就掉了
    g.world.set(p - IVec3::Y, block("grass_block"));
    g.world.set(p, block("short_grass"));
    put(&mut g, at(0, 64, 0), block(SYRUP));
    g.tick(5);
    assert!(is(&g, p, "short_grass"), "流到之前草还在：{:?}", cell(&g, p));
    g.tick(45);
    assert!(is(&g, p, SYRUP), "{:?}", cell(&g, p));
}

// ---------------- 桶 ----------------

// 能力 mod-fluids / 需求 桶 / 场景 倒出来
#[test]
fn bucket_pours() {
    let mut g = game();
    let held = use_bucket(&mut g, at(3, 63, 0), stack(SYRUP_BUCKET, 1), false);
    assert!(is_source(&g, at(3, 64, 0), SYRUP), "{:?}", cell(&g, at(3, 64, 0)));
    assert_eq!(g.world.block(at(3, 63, 0)), STONE);
    assert_eq!(named(held), Some(("bucket", 1)));
    assert_eq!(sound_names(&g), [EMPTY_SOUND]);
}

// 能力 mod-fluids / 需求 桶 / 场景 舀回来
#[test]
fn bucket_scoops() {
    let mut g = game();
    let p = at(3, 64, 0);
    g.world.set(p, block(SYRUP));
    let held = use_bucket(&mut g, p, stack("bucket", 1), false);
    assert_eq!(g.world.block(p), AIR);
    assert_eq!(named(held), Some((SYRUP_BUCKET, 1)));
    assert_eq!(sound_names(&g), [FILL_SOUND]);
}

// 能力 mod-fluids / 需求 桶 / 场景 流动的舀不起来
#[test]
fn bucket_leaves_flowing() {
    let mut g = game();
    let p = at(3, 64, 0);
    let flowing = reg().with(block(SYRUP), "level", "2");
    g.world.set(p, flowing);
    let held = use_bucket(&mut g, p, stack("bucket", 1), false);
    assert_eq!(g.world.block(p), flowing);
    assert_eq!(named(held), Some(("bucket", 1)));
}

// 能力 mod-fluids / 需求 桶 / 场景 创造模式
#[test]
fn bucket_creative_keeps_item() {
    let mut g = game();
    let held = use_bucket(&mut g, at(3, 63, 0), stack(SYRUP_BUCKET, 1), true);
    assert!(is_source(&g, at(3, 64, 0), SYRUP), "{:?}", cell(&g, at(3, 64, 0)));
    assert_eq!(named(held), Some((SYRUP_BUCKET, 1)));
}

// 能力 mod-fluids / 需求 桶 / 场景 不灌进含水方块
#[test]
fn bucket_does_not_waterlog() {
    let mut g = game();
    let p = at(3, 64, 0);
    let slab = reg().with_bool(reg().with(block("stone_slab"), "type", "bottom"), "waterlogged", false);
    g.world.set(p, slab);
    use_bucket(&mut g, p, stack(SYRUP_BUCKET, 1), false);
    assert_eq!(g.world.block(p), slab, "台阶没有变");
    assert!(is_source(&g, p + IVec3::Y, SYRUP), "{:?}", cell(&g, p + IVec3::Y));
}

// 能力 mod-fluids / 需求 桶 / 场景 没有桶的流体
#[test]
fn bucket_on_fluid_without_bucket() {
    let mut g = game();
    let p = at(3, 64, 0);
    g.world.set(p, block(GLUE));
    let held = use_bucket(&mut g, p, stack("bucket", 1), false);
    assert_eq!(g.world.block(p), AIR);
    assert_eq!(named(held), Some(("bucket", 1)));
}

// 能力 mod-fluids / 需求 桶 / 需求正文「倒的声音没登记时是 item.bucket.empty；舀的声音没登记时不出声」（没有单独的场景）
#[test]
fn bucket_default_sounds() {
    let mut g = game();
    use_bucket(&mut g, at(3, 63, 0), stack("rmc_test_fluid:spring_bucket", 1), false);
    assert_eq!(sound_names(&g), ["item.bucket.empty"]);

    let mut g = game();
    let p = at(3, 64, 0);
    g.world.set(p, block(SPRING));
    let held = use_bucket(&mut g, p, stack("bucket", 1), false);
    assert_eq!(named(held), Some(("rmc_test_fluid:spring_bucket", 1)));
    assert_eq!(sound_names(&g), [""; 0]);
}

/// 朝东的发射器放在 (0, 64, 0)，第一格装 `item`、前面那格是 `front`，用红石块触发一次，走 8 刻（发射器延迟 4 刻；
/// syrup 流一步要 10 刻，还没流开）。返回这一局和发射器里剩下的东西。
fn dispense(item: &str, front: BlockId) -> (Game, Vec<(&'static str, u8)>) {
    let mut g = game();
    let p = at(0, 64, 0);
    g.world.set(p, reg().with(block("dispenser"), "facing", "east"));
    g.world.set(p + IVec3::X, front);
    let s = stack(item, 1);
    edit(&mut g, |e| e.entity(p).items[0] = Some(s));
    put(&mut g, p - IVec3::X, block("redstone_block"));
    g.tick(8);
    let left = edit(&mut g, |e| e.entity(p).items.iter().filter_map(|s| named(s.clone())).collect());
    (g, left)
}

// 能力 mod-fluids / 需求 桶 / 场景 发射器
#[test]
fn dispenser() {
    let front = at(1, 64, 0);
    install();
    let (g, left) = dispense("bucket", block(SYRUP));
    assert_eq!(left, [(SYRUP_BUCKET, 1)], "空桶舀起来换成 syrup_bucket");
    assert_eq!(g.world.block(front), AIR);

    let (g, left) = dispense(SYRUP_BUCKET, AIR);
    assert_eq!(g.world.block(front), AIR, "没有倒出来");
    assert_eq!(g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>(), [(SYRUP_BUCKET, 1)]);
    assert!(left.is_empty(), "吐出去了，里面没有了：{left:?}");
}

// ---------------- 模组流体的存档 ----------------

// 能力 mod-fluids / 需求 模组流体的存档 / 场景 存了再读（sim 的一半：状态按存档名字写出再读回，计划刻经 waiting 取出再排回）
#[test]
fn save_and_load_midway() {
    let mut g = game();
    put(&mut g, at(0, 64, 0), block(SYRUP));
    // 每 10 刻流一格：15 刻时流到第 1 格，第 2 格还没有
    g.tick(15);
    assert!(is(&g, at(1, 64, 0), SYRUP) && g.world.block(at(2, 64, 0)) == AIR, "存的时候流到一半");
    let waiting = g.lv.waiting();
    assert!(waiting.iter().any(|t| t.3), "还有没走完的流体计划刻");

    let mut h = game();
    for (p, id) in snapshot(&g) {
        let name = reg().full_id(id);
        let back = reg().parse(&name).unwrap_or_else(|| panic!("读不回 {name}"));
        assert_eq!(back, id, "{p:?} 的 {name}");
        h.world.set(IVec3::from(p), back);
    }
    for (delay, prio, p, fluid, owner) in waiting {
        h.lv.schedule_by(p, delay, prio, fluid, owner);
    }
    assert_eq!(snapshot(&h), snapshot(&g));

    g.tick(200);
    h.tick(200);
    assert_eq!([1, 2, 3].map(|x| amount(&h, at(x, 64, 0), SYRUP)), [Some(6), Some(4), Some(2)], "读回来的接着流到头");
    assert_eq!(snapshot(&h), snapshot(&g), "停下来以后和没存过档的一样");
}

// 能力 mod-fluids / 需求 模组流体的存档 / 场景 旧存档（sim 的一半：不带模组写出的名字，装上模组读回同一个状态）
#[test]
fn old_save_reads_the_same() {
    let (plain, with) = two_registries();
    for name in ["water", "lava", "stone"] {
        let b = plain.find(name).unwrap_or_else(|| panic!("没有方块 {name}"));
        for id in b.base..b.base + b.count {
            let saved = plain.full_id(id);
            assert_eq!(with.parse(&saved), Some(id), "{saved}");
            let (old, new) = (plain.state(id), with.state(id));
            assert_eq!((old.fluid, old.liquid), (new.fluid, new.liquid), "{saved} 的流体");
        }
    }
}
