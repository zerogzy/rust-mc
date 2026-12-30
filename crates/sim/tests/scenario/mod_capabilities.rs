//! mod-capabilities 能力在 sim 层的场景测试（openspec 变更 mod-menus，规格 `specs/mod-capabilities/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖（19 个）：「漏斗存取模组容器」4 个、「登记物品能力」4 个、「处理器的放和抽」3 个、「漏斗和投掷器用能力」4 个、
//! 「比较器读模组方块」4 个。「试点 Macaw 家具的柜台」不在这里。
//!
//! 约定：
//! - 用 `modtest::Game`（y < 64 是石头，其余空气）和测试模组 `rmc_test_a`（`modtest::testcap`、`testmenu`、`testbe`）；
//! - 比较器的输出看它输出那一头紧挨着的红石线的信号（线只接着这个比较器，信号就等于输出）；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testcap::NOWHERE;
use modtest::{Game, RulesDir, TEST_A, block, stack};
use sim::hooks::{Env, ModDef, build};
use sim::item::{Slot, Stack};
use sim::level::{Event as Ev, View};
use sim::place::{DOWN, Edits, UP};
use world::BlockId;
use world::blocks::reg;

// ---------------- 辅助 ----------------

const P0: IVec3 = IVec3::new(0, 64, 0);
/// (0,64,0) 上面那一格。
const ABOVE: IVec3 = IVec3::new(0, 65, 0);

/// 装着 `rmc_test_a` 建一局，玩家挪到旁边，不占场景用到的格子。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(8.5, 64.0, 8.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 在一次 `Edits` 里做 `f`，改动写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    r
}

/// 按带属性的名字取方块状态，查不到直接失败。
fn state(name: &str) -> BlockId {
    modtest::install_test_mods();
    reg().parse(name).unwrap_or_else(|| panic!("注册表里查不到方块状态 {name}"))
}

/// 把 `p` 写成 `name`（可以带属性），确认放上的是这种方块（红石方块放下后属性可能马上变，只比方块）。
fn write(g: &mut Game, p: IVec3, name: &str) {
    let s = state(name);
    edit(g, |e| e.set(p, s));
    let now = g.world.block(p);
    assert_eq!(reg().state(now).block, reg().state(s).block, "前提：{p} 应已放上 {name}，实际是 {}", reg().full_name(now));
}

/// 在 `p` 写入带 `n` 格的方块 `name`，确认有方块实体、格子全空。
fn with_entity(g: &mut Game, p: IVec3, name: &str, n: usize) {
    write(g, p, name);
    assert_eq!(items(g, p), vec![None; n], "前提：{p} 的 {name} 应有 {n} 个空格子");
}

/// 在 `p` 放一个朝下的漏斗，第 0 格是 `s`。
fn hopper(g: &mut Game, p: IVec3, s: Slot) {
    write(g, p, "minecraft:hopper[facing=down,enabled=true]");
    put(g, p, 0, s);
}

/// 直接改 `p` 的方块实体第 `i` 格，再像界面那样通知“里面的东西变了”。
fn put(g: &mut Game, p: IVec3, i: usize, s: Slot) {
    edit(g, |e| {
        e.entity(p).items[i] = s.clone();
        e.inventory_changed(p);
    });
    assert_eq!(items(g, p)[i], s, "前提：{p} 第 {i} 格应已放好");
}

/// 把 `p` 的方块实体每一格都放上 64 个石头。
fn fill_with_stone(g: &mut Game, p: IVec3) {
    let s = Some(stack("minecraft:stone", 64));
    edit(g, |e| {
        e.entity(p).items.fill(s.clone());
        e.inventory_changed(p);
    });
    assert!(items(g, p).iter().all(|x| *x == s), "前提：{p} 应塞满石头");
}

/// `p` 的方块实体的格子；没有方块实体直接失败。
fn items(g: &Game, p: IVec3) -> Vec<Slot> {
    g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 应有方块实体")).items.clone()
}

/// `n` 格里只有第 `i` 格是 `s`，其余是空的。
fn only(n: usize, i: usize, s: Stack) -> Vec<Slot> {
    let mut v = vec![None; n];
    v[i] = Some(s);
    v
}

fn cobble(n: u8) -> Stack {
    stack("minecraft:cobblestone", n)
}

fn dirt(n: u8) -> Stack {
    stack("minecraft:dirt", n)
}

/// 漏斗、投掷器 `p` 里的东西加起来：(物品, 数量) 只允许一种；空的是 None。
fn total(g: &Game, p: IVec3) -> Option<(BlockId, u32)> {
    let list: Vec<Stack> = items(g, p).into_iter().flatten().collect();
    let first = list.first()?.id;
    assert!(list.iter().all(|s| s.id == first), "{p} 里应只有一种东西，实际：{list:?}");
    Some((first, list.iter().map(|s| s.count as u32).sum()))
}

/// 往 `p` 的 `side` 面的处理器第 `i` 格放 `n` 个 `s`。
fn insert(g: &mut Game, p: IVec3, side: usize, i: usize, s: Stack, n: u32) -> u32 {
    edit(g, |e| e.handler_insert_at(p, Some(side), i, &s, n))
}

fn extract(g: &mut Game, p: IVec3, side: usize, i: usize, s: Stack, n: u32) -> u32 {
    edit(g, |e| e.handler_extract_at(p, Some(side), i, &s, n))
}

/// `p` 的 `side` 面有没有物品处理器。
fn has_handler(g: &mut Game, p: IVec3, side: usize) -> bool {
    edit(g, |e| e.item_handler(p, Some(side)).is_some())
}

/// 在 `p` 东边放一个读 `p` 的比较器，再往东一格放红石线。
fn comparator(g: &mut Game, p: IVec3) {
    write(g, p + IVec3::X, "minecraft:comparator[facing=west]");
    write(g, p + IVec3::X * 2, "minecraft:redstone_wire");
}

/// [`comparator`] 放的那个比较器现在的输出。
fn output(g: &Game, p: IVec3) -> u8 {
    let c = g.world.block(p + IVec3::X);
    assert_eq!(reg().state(c).block, reg().state(block("minecraft:comparator")).block, "比较器应还在");
    let w = g.world.block(p + IVec3::X * 2);
    reg().get(w, "power").expect("比较器东边应是红石线").parse().expect("红石线的 power 是数字")
}

/// 单独建一次事件总线（不装全局注册表），返回出错信息；建成功了直接失败。
fn build_err(m: &ModDef) -> String {
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应启动失败，实际启动成功", m.id),
        Err(e) => e,
    }
}

// ---------------- 漏斗存取模组容器 ----------------

// mod-capabilities / 漏斗存取模组容器 / 往下放进容器
#[test]
fn 往下放进容器() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:crate", 27);
    hopper(&mut g, ABOVE, Some(cobble(3)));
    g.tick(40);
    assert_eq!(items(&g, P0), only(27, 0, cobble(3)), "crate 第 0 格应是 3 个圆石，其余是空的");
    assert_eq!(total(&g, ABOVE), None, "漏斗应是空的");
}

// mod-capabilities / 漏斗存取模组容器 / 从容器里抽
#[test]
fn 从容器里抽() {
    let (mut g, _r) = game();
    with_entity(&mut g, ABOVE, "rmc_test_a:crate", 27);
    put(&mut g, ABOVE, 5, Some(dirt(2)));
    hopper(&mut g, P0, None);
    g.tick(40);
    assert_eq!(items(&g, ABOVE), vec![None; 27], "crate 应是空的");
    assert_eq!(total(&g, P0), Some((dirt(1).id, 2)), "漏斗里应有 2 个泥土");
}

// mod-capabilities / 漏斗存取模组容器 / 满了放不进
#[test]
fn 满了放不进() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:crate", 27);
    fill_with_stone(&mut g, P0);
    hopper(&mut g, ABOVE, Some(cobble(1)));
    g.tick(40);
    assert_eq!(total(&g, ABOVE), Some((cobble(1).id, 1)), "漏斗里应还是 1 个圆石");
    assert_eq!(items(&g, P0), vec![Some(stack("minecraft:stone", 64)); 27], "crate 应没有变化");
}

// mod-capabilities / 漏斗存取模组容器 / 没登记的不是容器的不能存取
#[test]
fn 没登记的不是容器的不能存取() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:sealed", 27);
    hopper(&mut g, ABOVE, Some(cobble(3)));
    g.tick(40);
    assert_eq!(total(&g, ABOVE), Some((cobble(1).id, 3)), "漏斗里应还是 3 个圆石");
    assert_eq!(items(&g, P0), vec![None; 27], "sealed 应是空的");
}

// ---------------- 登记物品能力 ----------------

// mod-capabilities / 登记物品能力 / 按面查处理器
#[test]
fn 按面查处理器() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:vault", 27);
    assert!(has_handler(&mut g, P0, UP), "vault 上面应有处理器");
    assert!(has_handler(&mut g, P0, DOWN), "vault 下面应有处理器");
    assert_eq!(insert(&mut g, P0, DOWN, 0, cobble(1), 1), 0, "下面的应放进去 0 个");
    assert_eq!(items(&g, P0), vec![None; 27], "从下面放不进，vault 应还是空的");
    assert_eq!(insert(&mut g, P0, UP, 0, cobble(1), 1), 1, "上面的应放进去 1 个");
    assert_eq!(items(&g, P0), only(27, 0, cobble(1)), "vault 第 0 格应是 1 个圆石");
}

// mod-capabilities / 登记物品能力 / 没登记的查不到
#[test]
fn 没登记的查不到() {
    let (mut g, _r) = game();
    let (q, v) = (IVec3::new(2, 64, 0), IVec3::new(4, 64, 0));
    with_entity(&mut g, P0, "rmc_test_a:sealed", 27);
    write(&mut g, q, "minecraft:stone");
    with_entity(&mut g, v, "rmc_test_a:vault", 27);
    assert!(has_handler(&mut g, v, UP), "前提：同一局里登记过的 vault 查得到");
    assert!(!has_handler(&mut g, P0, UP), "sealed 上面不应有处理器");
    assert!(!has_handler(&mut g, q, UP), "石头上面不应有处理器");
}

// mod-capabilities / 登记物品能力 / 先登记的优先
//
// vault 先后登记两个函数：第一个只在下面返回只能抽的，第二个每个面都返回能放能抽的。用放不放得进区分拿到的是哪个。
#[test]
fn 先登记的优先() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:vault", 27);
    assert!(has_handler(&mut g, P0, DOWN), "前提：下面有处理器");
    assert_eq!(insert(&mut g, P0, UP, 0, cobble(4), 4), 4, "查上面应得到第二个的处理器（能放）");
    // 同一格、同一种东西，上面还放得进，下面放不进，差别只在处理器
    assert_eq!(insert(&mut g, P0, DOWN, 0, cobble(1), 1), 0, "查下面应得到第一个的处理器（不能放）");
    assert_eq!(insert(&mut g, P0, UP, 0, cobble(1), 1), 1, "上面仍放得进");
    assert_eq!(extract(&mut g, P0, DOWN, 0, cobble(1), 1), 1, "第一个的处理器能抽");
    assert_eq!(items(&g, P0), only(27, 0, cobble(4)), "放 4、放 1、抽 1 后应剩 4 个圆石");
}

// mod-capabilities / 登记物品能力 / 类型不存在
#[test]
fn 类型不存在() {
    let e = build_err(&NOWHERE);
    assert!(e.contains("rmc_test_a:nowhere"), "报错信息里应含有 rmc_test_a:nowhere，实际：{e}");
}

// ---------------- 处理器的放和抽 ----------------

/// 在 (0,64,0) 放一个 `vault`，第 0 格有 60 个圆石。
fn vault_with_60(g: &mut Game) {
    with_entity(g, P0, "rmc_test_a:vault", 27);
    put(g, P0, 0, Some(cobble(60)));
}

// mod-capabilities / 处理器的放和抽 / 放到上限为止
#[test]
fn 放到上限为止() {
    let (mut g, _r) = game();
    vault_with_60(&mut g);
    assert_eq!(insert(&mut g, P0, UP, 0, cobble(10), 10), 4, "应返回 4");
    assert_eq!(items(&g, P0), only(27, 0, cobble(64)), "第 0 格应是 64 个圆石");
}

// mod-capabilities / 处理器的放和抽 / 不同的东西放不进
#[test]
fn 不同的东西放不进() {
    let (mut g, _r) = game();
    vault_with_60(&mut g);
    assert!(has_handler(&mut g, P0, UP), "前提：上面有处理器");
    assert_eq!(insert(&mut g, P0, UP, 0, dirt(10), 10), 0, "应返回 0");
    assert_eq!(items(&g, P0), only(27, 0, cobble(60)), "第 0 格应还是 60 个圆石");
}

// mod-capabilities / 处理器的放和抽 / 抽出
#[test]
fn 抽出() {
    let (mut g, _r) = game();
    vault_with_60(&mut g);
    assert_eq!(extract(&mut g, P0, DOWN, 0, cobble(10), 10), 10, "抽圆石应返回 10");
    assert_eq!(extract(&mut g, P0, DOWN, 0, dirt(10), 10), 0, "抽泥土应返回 0");
    assert_eq!(items(&g, P0), only(27, 0, cobble(50)), "第 0 格应剩 50 个圆石");
}

// ---------------- 漏斗和投掷器用能力 ----------------

// mod-capabilities / 漏斗和投掷器用能力 / 漏斗放进处理器
#[test]
fn 漏斗放进处理器() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:vault", 27);
    hopper(&mut g, ABOVE, Some(cobble(3)));
    g.tick(40);
    assert_eq!(items(&g, P0), only(27, 0, cobble(3)), "vault 第 0 格应是 3 个圆石，其余是空的");
    assert_eq!(total(&g, ABOVE), None, "漏斗应是空的");
}

// mod-capabilities / 漏斗和投掷器用能力 / 漏斗从处理器抽
#[test]
fn 漏斗从处理器抽() {
    let (mut g, _r) = game();
    with_entity(&mut g, ABOVE, "rmc_test_a:vault", 27);
    put(&mut g, ABOVE, 5, Some(dirt(2)));
    hopper(&mut g, P0, None);
    g.tick(40);
    assert_eq!(items(&g, ABOVE), vec![None; 27], "vault 应是空的");
    assert_eq!(total(&g, P0), Some((dirt(1).id, 2)), "漏斗里应有 2 个泥土");
}

// mod-capabilities / 漏斗和投掷器用能力 / 没有方块实体的方块
#[test]
fn 没有方块实体的方块() {
    let (mut g, _r) = game();
    write(&mut g, P0, "rmc_test_a:shredder");
    assert!(!g.lv.entities.contains_key(&P0), "前提：shredder 没有方块实体");
    hopper(&mut g, ABOVE, Some(cobble(3)));
    g.lv.events.clear();
    g.tick(40);
    assert_eq!(total(&g, ABOVE), None, "漏斗应是空的");
    assert!(g.drops().is_empty(), "世界里不应有掉出来的圆石，实际：{:?}", g.drops());
    assert!(g.lv.loose.is_empty(), "世界里不应有散落的东西，实际 {} 个", g.lv.loose.len());
}

// mod-capabilities / 漏斗和投掷器用能力 / 投掷器放进处理器
#[test]
fn 投掷器放进处理器() {
    let (mut g, _r) = game();
    let d = IVec3::new(-1, 64, 0);
    with_entity(&mut g, P0, "rmc_test_a:vault", 27);
    write(&mut g, d, "minecraft:dropper[facing=east]");
    put(&mut g, d, 0, Some(cobble(1)));
    g.lv.events.clear();
    g.tick(10);
    assert_eq!(total(&g, d), Some((cobble(1).id, 1)), "前提：没有红石信号时投掷器不动");
    // 红石块一直在，信号只有一次从无到有，只触发一次
    write(&mut g, d + IVec3::Y, "minecraft:redstone_block");
    g.tick(10);
    assert_eq!(items(&g, P0), only(27, 0, cobble(1)), "vault 第 0 格应是 1 个圆石");
    assert_eq!(total(&g, d), None, "投掷器应是空的");
    let thrown = g.lv.events.iter().filter(|e| matches!(e, Ev::Throw { .. })).count();
    assert_eq!(thrown, 0, "不应有扔出来的东西");
    assert!(g.drops().is_empty(), "也不应有掉落物，实际：{:?}", g.drops());
    assert!(g.lv.loose.is_empty(), "世界里不应有散落的东西，实际 {} 个", g.lv.loose.len());
}

// ---------------- 比较器读模组方块 ----------------

// mod-capabilities / 比较器读模组方块 / 按容器算
#[test]
fn 按容器算() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:bin", 9);
    comparator(&mut g, P0);
    g.tick(5);
    assert_eq!(output(&g, P0), 0, "空的 bin 应输出 0");
    put(&mut g, P0, 0, Some(stack("minecraft:stone", 64)));
    g.tick(5);
    assert_eq!(output(&g, P0), 2, "第 0 格 64 个石头应输出 2");
}

// mod-capabilities / 比较器读模组方块 / 按处理器算
//
// 圆石从上面的处理器放进去，顺带验证处理器改的也会让比较器更新。
#[test]
fn 按处理器算() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:vault", 27);
    comparator(&mut g, P0);
    g.tick(5);
    assert_eq!(output(&g, P0), 0, "前提：空的 vault 输出 0");
    assert_eq!(insert(&mut g, P0, UP, 0, cobble(64), 64), 64, "前提：放进去 64 个圆石");
    assert_eq!(items(&g, P0), only(27, 0, cobble(64)), "前提：第 0 格 64 个圆石，其余是空的");
    g.tick(5);
    assert_eq!(output(&g, P0), 15, "只对有东西的格子取平均，应输出 15");
}

// mod-capabilities / 比较器读模组方块 / 漏斗放进去后更新
#[test]
fn 漏斗放进去后更新() {
    let (mut g, _r) = game();
    with_entity(&mut g, P0, "rmc_test_a:bin", 9);
    comparator(&mut g, P0);
    g.tick(5);
    assert_eq!(output(&g, P0), 0, "前提：空的 bin 输出 0");
    hopper(&mut g, ABOVE, Some(cobble(1)));
    g.tick(20);
    assert_eq!(items(&g, P0), only(9, 0, cobble(1)), "前提：漏斗把 1 个圆石放进了 bin");
    assert_eq!(output(&g, P0), 1, "漏斗放进去后比较器应输出 1");
}

// mod-capabilities / 比较器读模组方块 / 没有信号的方块照旧
#[test]
fn 没有信号的方块照旧() {
    let (mut g, _r) = game();
    // 对照：同样摆法、同样塞满的 bin 有输出，说明下面的 0 不是比较器没接好
    let other = IVec3::new(0, 64, 4);
    with_entity(&mut g, other, "rmc_test_a:bin", 9);
    comparator(&mut g, other);
    fill_with_stone(&mut g, other);

    with_entity(&mut g, P0, "rmc_test_a:crate", 27);
    comparator(&mut g, P0);
    fill_with_stone(&mut g, P0);
    g.tick(5);
    assert_eq!(output(&g, other), 15, "前提：塞满石头的 bin 输出 15");
    assert_eq!(output(&g, P0), 0, "crate 没有 has_analog_output_signal，应输出 0");
}
