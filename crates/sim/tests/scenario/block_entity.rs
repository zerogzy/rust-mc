//! block-entity 能力在 sim 层的场景测试（openspec 变更 mod-item-blockentity，
//! 规格 `openspec/specs/block-entity/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖（16 个）：「注册方块实体类型」4 个、「方块实体跟着方块建和移除」4 个、「方块没了时格子里的东西掉出来」4 个、
//! 「打开通用容器界面」里的「行为没要求就不打开」、「第一个人打开和最后一个人关上时的回调」3 个。
//! 其余 6 个在 client 层（`crates/client/src/scenario_block_entity.rs`）：「格子里的东西随存档」3 个，
//! 「打开通用容器界面」里的「右键打开三排」「排数跟着格子数」「放进去的东西在方块实体里」。
//!
//! 约定：
//! - 用 `modtest::Game`（测试世界 `Flat`：y < 64 是石头，其余空气），测试模组 `rmc_test_a` 的方块和方块实体类型
//!   （`modtest::testbe`）由 `Game::new` 先装进全局注册表；玩家挪到 (2.5,64,2.5)，不挡 (0,64,0)；
//! - "写入方块"走 `Edits::set`（命令写方块的那条路）；场景前提里格子里的东西直接改 `lv.entities`，不走界面；
//! - 开关回调记进本线程的 `modtest::testbe::openers()`，每个相关测试开头 `clear_openers()`；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testbe::{BAD_SLOTS, GHOST, TWO_TYPES, clear_openers, openers};
use modtest::{Game, RulesDir, block, stack};
use sim::hooks::{BreakBlock, Cmd, Env, ModDef, Prio, Registrar, build};
use sim::item::Stack;
use sim::level::{Event as Ev, View};
use sim::place::{Edits, UP, Use};
use sim::player::GameMode;
use sim::uses::{Did, Hand, Menu};
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);

/// 玩家站的地方：`Game` 默认站在 (0.5,64,0.5)，占着 (0,64,0)；挪到 (2.5,64,2.5)，不占场景里用到的格子，也够得着。
const STAND: DVec3 = DVec3::new(2.5, 64.0, 2.5);

/// 用这组模组建一局（测试模组 `rmc_test_a` 由 `Game::new` 装进全局），玩家挪到 [`STAND`]。规则目录随返回值一起活着。
fn game(mods: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(mods, rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = STAND;
    g.player.old_pos = STAND;
    (g, rules)
}

/// 按带属性的名字取方块状态，查不到直接失败。
fn state(name: &str) -> BlockId {
    modtest::install_test_mods();
    reg().parse(name).unwrap_or_else(|| panic!("注册表里查不到方块状态 {name}"))
}

fn full(id: BlockId) -> String {
    reg().full_name(id)
}

/// 用 `Edits::set` 把 `p` 写成 `s`（命令写方块走的路），改动写回测试世界。
fn write(g: &mut Game, p: IVec3, s: BlockId) {
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.set(p, s);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
}

/// 打开（`open` 为真）或关上 `p` 这一格的箱子界面（`Edits::view`，一个人的一次开或关）。
fn view(g: &mut Game, p: IVec3, open: bool) {
    let mut e = Edits::new(&g.world, &mut g.lv);
    e.view(&Menu::Chest(p, None), open);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
}

/// 空手对着 `p` 的顶面走一次方块的右键反应（`Edits::use_block`），返回结果。
fn use_block(g: &mut Game, p: IVec3) -> Did {
    let u = Use { pos: p, face: UP, point: p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut held = None;
    let mut e = Edits::new(&g.world, &mut g.lv);
    let did = {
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
    };
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    did
}

/// 在 `p` 写入 `rmc_test_a:crate`，确认这一格建了方块实体（场景前提）。
fn crate_at(g: &mut Game, p: IVec3) {
    write(g, p, block("rmc_test_a:crate"));
    assert!(g.lv.entities.contains_key(&p), "前提：{p} 写入 rmc_test_a:crate 后应有方块实体");
}

/// 往 `p` 的方块实体格子 `i` 里直接放 `s`。
fn put(g: &mut Game, p: IVec3, i: usize, s: Stack) {
    let be = g.lv.entities.get_mut(&p).unwrap_or_else(|| panic!("前提：{p} 应有方块实体"));
    be.items[i] = Some(s);
}

/// 耐久用掉 10 的铁镐。
fn worn_pickaxe() -> Stack {
    let s = stack("minecraft:iron_pickaxe", 1).wear(10).expect("铁镐用掉 10 点耐久不会坏");
    assert_eq!(s.damage, 10, "前提：铁镐用掉了 10 点耐久");
    s
}

/// `lv.events` 里的掉落物：(物品, 位置是否在这一格 `p` 的范围里, 位置的描述)。
/// `Pop` 的位置是格子坐标，等于 `p` 就算在范围里；`Throw` 的位置是实际坐标，看在不在 [p, p+1] 里。
fn drops_at(g: &Game, p: IVec3) -> Vec<(Stack, bool, String)> {
    let lo = p.as_dvec3();
    let hi = lo + DVec3::ONE;
    g.lv
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Pop { pos, stack } => Some((stack.clone(), *pos == p, format!("Pop {pos}"))),
            Ev::Throw { pos, stack, .. } => {
                let inside = pos.x >= lo.x && pos.x <= hi.x && pos.y >= lo.y && pos.y <= hi.y && pos.z >= lo.z && pos.z <= hi.z;
                Some((stack.clone(), inside, format!("Throw {pos}")))
            }
            _ => None,
        })
        .collect()
}

/// 掉落物的描述，断言失败时看。
fn show(d: &[(Stack, bool, String)]) -> Vec<String> {
    d.iter().map(|(s, _, at)| format!("{} x{} 耐久用掉 {} @ {at}", s.name(), s.count, s.damage)).collect()
}

/// 掉落物里和 `want`（物品、数量、耐久）一样的有几个。
fn count_same(d: &[(Stack, bool, String)], want: &Stack) -> usize {
    d.iter().filter(|(s, _, _)| s.id == want.id && s.count == want.count && s.damage == want.damage).count()
}

/// 掉落物里物品是 `id` 的那些（不论数量、耐久）。
fn of_item(d: &[(Stack, bool, String)], id: BlockId) -> Vec<(Stack, bool, String)> {
    d.iter().filter(|(s, _, _)| s.id == id).cloned().collect()
}

/// 单独建一次事件总线（不装全局注册表），返回出错信息；建成功了直接失败。
fn build_err(m: &ModDef) -> String {
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应启动失败，实际启动成功", m.id),
        Err(e) => e,
    }
}

// ---------------- 注册方块实体类型 ----------------

// block-entity / 注册方块实体类型 / 注册成功
#[test]
fn 注册成功() {
    // 启动成功：带测试模组 rmc_test_a 建一局不出错
    let (_g, _r) = game(&[]);
    let c = block("rmc_test_a:crate");
    let t = sim::block_entity::of_state(c).expect("按方块 rmc_test_a:crate 应查得到方块实体类型");
    assert_eq!(t.id.to_string(), "rmc_test_a:crate", "查到的类型名应是 rmc_test_a:crate");
    assert_eq!(t.ty.slots, 27, "格子数应是 27");
    assert_eq!(t.ty.title, "container.rmc_test_a.crate", "标题键应是 container.rmc_test_a.crate");
    assert_eq!(sim::block_entity::slots_of(c), 27, "slots_of(rmc_test_a:crate) 应是 27");
    // 按方块下标查也一样
    let b = reg().state(c).block;
    let t2 = sim::block_entity::of(b).expect("按方块下标应查得到方块实体类型");
    assert_eq!(t2.id.to_string(), "rmc_test_a:crate");
}

// block-entity / 注册方块实体类型 / 格子数不是 9 的倍数
#[test]
fn 格子数不是9的倍数() {
    let e = build_err(&BAD_SLOTS);
    assert!(e.contains("rmc_test_a:bad"), "报错信息里应含有 rmc_test_a:bad，实际：{e}");
}

// block-entity / 注册方块实体类型 / 一个方块属于两种类型
#[test]
fn 一个方块属于两种类型() {
    let e = build_err(&TWO_TYPES);
    assert!(e.contains("rmc_test_a:crate2"), "报错信息里应含有 rmc_test_a:crate2，实际：{e}");
}

// block-entity / 注册方块实体类型 / 列表里有没注册的方块
#[test]
fn 列表里有没注册的方块() {
    let e = build_err(&GHOST);
    assert!(e.contains("rmc_test_a:ghost"), "报错信息里应含有 rmc_test_a:ghost，实际：{e}");
}

// ---------------- 方块实体跟着方块建和移除 ----------------

// block-entity / 方块实体跟着方块建和移除 / 放下就有
#[test]
fn 放下就有() {
    let (mut g, _r) = game(&[]);
    write(&mut g, P0, block("rmc_test_a:crate"));
    let be = g.lv.entities.get(&P0).expect("(0,64,0) 写入 rmc_test_a:crate 后应有方块实体");
    assert_eq!(be.items.len(), 27, "方块实体应有 27 个格子");
    assert!(be.items.iter().all(|s| s.is_none()), "27 个格子应全是空的，实际：{:?}", be.items);

    // 规格要求"任何途径"：玩家放置也一样
    let (mut g, _r) = game(&[]);
    let ground = IVec3::new(0, 63, 0);
    assert_eq!(g.world.block(ground), STONE, "前提：(0,63,0) 是石头");
    let placed = g.place(block("rmc_test_a:crate"), ground);
    assert_eq!(placed.map(|(p, _)| p), Some(P0), "玩家应能把 rmc_test_a:crate 放到 (0,64,0)");
    let be = g.lv.entities.get(&P0).expect("玩家放下 rmc_test_a:crate 后 (0,64,0) 应有方块实体");
    assert_eq!(be.items.len(), 27, "方块实体应有 27 个格子");
    assert!(be.items.iter().all(|s| s.is_none()), "27 个格子应全是空的，实际：{:?}", be.items);
}

// block-entity / 方块实体跟着方块建和移除 / 换成别的方块就没了
#[test]
fn 换成别的方块就没了() {
    let (mut g, _r) = game(&[]);
    crate_at(&mut g, P0);
    write(&mut g, P0, block("minecraft:stone"));
    assert_eq!(g.world.block(P0), STONE, "(0,64,0) 应已写成石头，实际是 {}", full(g.world.block(P0)));
    assert!(!g.lv.entities.contains_key(&P0), "(0,64,0) 换成石头后不应有方块实体");
}

// block-entity / 方块实体跟着方块建和移除 / 改属性时留着
#[test]
fn 改属性时留着() {
    let (mut g, _r) = game(&[]);
    let north = state("rmc_test_a:crate[facing=north]");
    let east = state("rmc_test_a:crate[facing=east]");
    write(&mut g, P0, north);
    assert!(g.lv.entities.contains_key(&P0), "前提：(0,64,0) 有方块实体");
    let cobble = stack("minecraft:cobblestone", 5);
    put(&mut g, P0, 0, cobble.clone());
    write(&mut g, P0, east);
    assert_eq!(g.world.block(P0), east, "(0,64,0) 应是 facing=east，实际是 {}", full(g.world.block(P0)));
    let be = g.lv.entities.get(&P0).expect("只改朝向时方块实体应还在");
    let s = be.items[0].clone().expect("格子 0 应还是 5 个圆石，实际是空的");
    assert_eq!((s.id, s.count), (cobble.id, 5), "格子 0 应还是 5 个圆石，实际是 {} x{}", s.name(), s.count);
}

// block-entity / 方块实体跟着方块建和移除 / 不属于任何类型的方块没有
#[test]
fn 不属于任何类型的方块没有() {
    let (mut g, _r) = game(&[]);
    let plain = block("rmc_test_a:plain");
    assert!(sim::block_entity::of_state(plain).is_none(), "前提：rmc_test_a:plain 不属于任何方块实体类型");
    write(&mut g, P0, plain);
    assert_eq!(g.world.block(P0), plain, "(0,64,0) 应已写成 rmc_test_a:plain");
    assert!(!g.lv.entities.contains_key(&P0), "(0,64,0) 写入 rmc_test_a:plain 后不应有方块实体");
}

// ---------------- 方块没了时格子里的东西掉出来 ----------------

// block-entity / 方块没了时格子里的东西掉出来 / 生存模式挖掉
#[test]
fn 生存模式挖掉() {
    let (mut g, _r) = game(&[]);
    crate_at(&mut g, P0);
    let cobble = stack("minecraft:cobblestone", 5);
    let pick = worn_pickaxe();
    put(&mut g, P0, 0, cobble.clone());
    put(&mut g, P0, 13, pick.clone());
    g.lv.events.clear();
    assert_eq!(g.player.mode, GameMode::Survival, "前提：生存模式");
    assert!(g.dig(P0), "生存玩家应能挖掉 (0,64,0)");
    let d = drops_at(&g, P0);
    // 圆石：恰好一个 5 个的，没有别的圆石
    let cs = of_item(&d, cobble.id);
    assert_eq!(cs.len(), 1, "应多出恰好一个圆石掉落物，实际掉落：{:?}", show(&d));
    assert_eq!(count_same(&d, &cobble), 1, "圆石掉落物应是 5 个，实际掉落：{:?}", show(&d));
    assert!(cs[0].1, "圆石掉落物应在 x 0..1、y 64..65、z 0..1 之间，实际：{}", cs[0].2);
    // 铁镐：恰好一把，耐久用掉 10
    let ps = of_item(&d, pick.id);
    assert_eq!(ps.len(), 1, "应多出恰好一个铁镐掉落物，实际掉落：{:?}", show(&d));
    assert_eq!(count_same(&d, &pick), 1, "铁镐掉落物应是 1 把、耐久用掉 10，实际掉落：{:?}", show(&d));
    assert!(ps[0].1, "铁镐掉落物应在 x 0..1、y 64..65、z 0..1 之间，实际：{}", ps[0].2);
    assert!(!g.lv.entities.contains_key(&P0), "挖掉后 (0,64,0) 不应有方块实体");
}

// block-entity / 方块没了时格子里的东西掉出来 / 创造模式挖掉
#[test]
fn 创造模式挖掉() {
    let (mut g, _r) = game(&[]);
    g.player.mode = GameMode::Creative;
    crate_at(&mut g, P0);
    let cobble = stack("minecraft:cobblestone", 5);
    put(&mut g, P0, 0, cobble.clone());
    g.lv.events.clear();
    assert!(g.dig(P0), "创造玩家应能挖掉 (0,64,0)");
    let d = drops_at(&g, P0);
    assert_eq!(of_item(&d, cobble.id).len(), 1, "应多出恰好一个圆石掉落物，实际掉落：{:?}", show(&d));
    assert_eq!(count_same(&d, &cobble), 1, "圆石掉落物应是 5 个，实际掉落：{:?}", show(&d));
}

/// 挖 (3,64,0) 时，事件处理器交出"把 (0,64,0) 换成空气"。
const DIG_AT: IVec3 = IVec3::new(3, 64, 0);

fn air_on_break(r: &mut Registrar) {
    r.on::<BreakBlock>(Prio::Normal, |ev, ctx| {
        if ev.pos == DIG_AT {
            ctx.cmd(Cmd::SetBlock(P0, AIR));
        }
    });
}
const CMD_AIR: ModDef = ModDef { id: "rmc_test_be_cmd_air", deps: &[], init: air_on_break };

// block-entity / 方块没了时格子里的东西掉出来 / 被命令换掉
//
// 规格没说是哪个事件交出的命令；sim 里能当场执行方块命令的是 `Edits` 里触发的事件，这里用玩家挖另一格触发的破坏方块事件。
#[test]
fn 被命令换掉() {
    let (mut g, _r) = game(&[&CMD_AIR]);
    crate_at(&mut g, P0);
    let cobble = stack("minecraft:cobblestone", 5);
    put(&mut g, P0, 0, cobble.clone());
    g.world.set(DIG_AT, block("minecraft:dirt"));
    g.lv.events.clear();
    assert!(g.dig(DIG_AT), "应能挖掉 (3,64,0)");
    assert_eq!(g.world.block(P0), AIR, "命令应把 (0,64,0) 换成空气，实际是 {}", full(g.world.block(P0)));
    let d = drops_at(&g, P0);
    assert_eq!(of_item(&d, cobble.id).len(), 1, "应多出恰好一个圆石掉落物，实际掉落：{:?}", show(&d));
    assert_eq!(count_same(&d, &cobble), 1, "圆石掉落物应是 5 个，实际掉落：{:?}", show(&d));
}

// block-entity / 方块没了时格子里的东西掉出来 / 空的不多掉东西
#[test]
fn 空的不多掉东西() {
    let (mut g, _r) = game(&[]);
    g.player.mode = GameMode::Creative;
    crate_at(&mut g, P0);
    assert!(g.lv.entities[&P0].items.iter().all(|s| s.is_none()), "前提：27 格全空");
    g.lv.events.clear();
    assert!(g.dig(P0), "创造玩家应能挖掉 (0,64,0)");
    let d = drops_at(&g, P0);
    assert!(d.is_empty(), "不应多出掉落物，实际掉落：{:?}", show(&d));
}

// ---------------- 打开通用容器界面 ----------------

// block-entity / 打开通用容器界面 / 行为没要求就不打开
#[test]
fn 行为没要求就不打开() {
    let (mut g, _r) = game(&[]);
    // 对照：同一条路径右键会打开的 rmc_test_a:crate 确实打开了（保证下面"没打开"不是因为这条路径本身打不开）
    let other = IVec3::new(1, 64, 0);
    crate_at(&mut g, other);
    assert_eq!(use_block(&mut g, other), Did::Open(Menu::Chest(other, None)), "前提：右键 rmc_test_a:crate 会打开它的容器界面");

    let locked = block("rmc_test_a:crate_locked");
    write(&mut g, P0, locked);
    assert!(g.lv.entities.contains_key(&P0), "前提：rmc_test_a:crate_locked 带方块实体");
    let did = use_block(&mut g, P0);
    assert!(!matches!(did, Did::Open(_)), "右键 rmc_test_a:crate_locked 不应打开界面，实际：{did:?}");
}

// ---------------- 第一个人打开和最后一个人关上时的回调 ----------------

fn opens() -> usize {
    openers().iter().filter(|(k, _)| *k == "open").count()
}

fn closes() -> usize {
    openers().iter().filter(|(k, _)| *k == "close").count()
}

// block-entity / 第一个人打开和最后一个人关上时的回调 / 一个人开关各一次
#[test]
fn 一个人开关各一次() {
    let (mut g, _r) = game(&[]);
    crate_at(&mut g, P0);
    clear_openers();
    view(&mut g, P0, true);
    view(&mut g, P0, false);
    assert_eq!(openers(), vec![("open", P0), ("close", P0)], "应先调一次\"打开\"、再调一次\"关上\"");
}

// block-entity / 第一个人打开和最后一个人关上时的回调 / 回调里放的声音
#[test]
fn 回调里放的声音() {
    let (mut g, _r) = game(&[]);
    crate_at(&mut g, P0);
    clear_openers();
    g.lv.events.clear();
    view(&mut g, P0, true);
    let lo = P0.as_dvec3();
    let hi = lo + DVec3::ONE;
    let got: Vec<(DVec3, f32)> = g
        .lv
        .events
        .iter()
        .filter_map(|e| match e {
            Ev::Sound { pos, name, volume, .. } if name == "rmc_test_a:block.crate_open" => Some((*pos, *volume)),
            _ => None,
        })
        .collect();
    assert_eq!(got.len(), 1, "应放了一次 rmc_test_a:block.crate_open，实际：{got:?}；全部声音：{:?}", g.sounds());
    let (pos, volume) = got[0];
    assert!(
        pos.x >= lo.x && pos.x <= hi.x && pos.y >= lo.y && pos.y <= hi.y && pos.z >= lo.z && pos.z <= hi.z,
        "声音应在 (0,64,0) 这一格的位置，实际在 {pos}"
    );
    assert_eq!(volume, 0.5, "音量应是 0.5");
}

// block-entity / 第一个人打开和最后一个人关上时的回调 / 两个人开着时只调一次
#[test]
fn 两个人开着时只调一次() {
    let (mut g, _r) = game(&[]);
    crate_at(&mut g, P0);
    clear_openers();
    view(&mut g, P0, true);
    view(&mut g, P0, true);
    assert_eq!(opens(), 1, "两个人先后打开，\"打开\"回调应一共 1 次，实际记录：{:?}", openers());
    view(&mut g, P0, false);
    assert_eq!(closes(), 0, "第一次关上后\"关上\"回调应是 0 次，实际记录：{:?}", openers());
    view(&mut g, P0, false);
    assert_eq!(closes(), 1, "第二次关上后\"关上\"回调应是 1 次，实际记录：{:?}", openers());
    assert_eq!(opens(), 1, "\"打开\"回调应一共 1 次，实际记录：{:?}", openers());
}
