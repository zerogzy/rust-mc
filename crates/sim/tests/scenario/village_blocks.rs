//! 场景测试：堆肥桶、放下来的朝向、几个人同时开、给模组的方法（openspec 变更 village-blocks，`specs/village-blocks/spec.md`）。
//! 床在 `crates/game/tests/scenario/village_blocks.rs`，退出、关世界在 `crates/server/tests/scenario/village_blocks.rs`，
//! 拉绳子敲钟在 `mods/farmersdelight/tests/scenario/village_blocks.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。空桶放第一个一定升到 1 级，别的地方不靠运气。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block, stack};
use sim::hooks::Actor;
use sim::item::{Slot, Stack};
use sim::level::{Event, Loose, View};
use sim::place::{Edits, N, UP, Use, vec};
use sim::uses::Menu;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

/// 堆肥桶在哪。玩家站在 (0.5, 64, 0.5)，碰不到。
const BIN: IVec3 = IVec3::new(4, 66, 4);

fn game() -> Game {
    Game::new(&[], RulesDir::new().path()).expect("没有模组的一局应建得起来")
}

/// 方块状态；没有这个属性、没有这个值都不行。
fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    props.iter().fold(block(name), |id, &(k, v)| {
        let id = reg().with(id, k, v);
        assert_eq!(reg().get(id, k), Some(v), "前提：{name} 有 {k}={v}");
        id
    })
}

fn bin(level: u8) -> BlockId {
    state("composter", &[("level", &level.to_string())])
}

fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    l.into_iter().for_each(|(p, id)| g.world.set(p.into(), id));
    r
}

fn put(g: &mut Game, p: IVec3, id: BlockId) {
    edit(g, |e| e.set(p, id));
    assert_eq!(reg().block(at(g, p)).name, reg().block(id).name, "前提：{p} 放上了");
}

fn at(g: &Game, p: IVec3) -> BlockId {
    View::block(&g.world, p)
}

fn prop(g: &Game, p: IVec3, key: &str) -> &'static str {
    reg().get(at(g, p), key).unwrap_or_else(|| panic!("{p} 的 {} 没有 {key}", reg().block(at(g, p)).name))
}

/// 桶是几级。
fn level(g: &Game, p: IVec3) -> &'static str {
    prop(g, p, "level")
}

/// 放一个容器，前几格装上东西。
fn put_with(g: &mut Game, p: IVec3, id: BlockId, items: &[Slot]) {
    put(g, p, id);
    edit(g, |e| e.entity(p).items[..items.len()].clone_from_slice(items));
}

/// 容器里有什么：(名字, 几个)，空格不算。
fn inside(g: &mut Game, p: IVec3) -> Vec<(&'static str, u8)> {
    edit(g, |e| e.entity(p).items.iter().flatten().map(|s| (s.name(), s.count)).collect())
}

/// 一个小麦种子。
fn seed() -> Slot {
    let s = stack("wheat_seeds", 1);
    assert_eq!(sim::rules::rules().compost(s.id), Some(30), "前提：小麦种子能堆肥，几率 30%（ComposterBlock.bootStrap）");
    Some(s)
}

/// 一块石头，不能堆肥。
fn rock() -> Slot {
    let s = stack("stone", 1);
    assert_eq!(sim::rules::rules().compost(s.id), None, "前提：石头不能堆肥");
    Some(s)
}

/// 这个声音响了几次。
fn heard(g: &Game, name: &str) -> usize {
    g.sounds().iter().filter(|s| s.0 == name).count()
}

// ---------------- 往堆肥桶里放 ----------------

// village-blocks / 往堆肥桶里放 / 漏斗从上面放
#[test]
fn 漏斗从上面放() {
    let mut g = game();
    let hopper = BIN + IVec3::Y;
    put(&mut g, BIN, bin(0));
    // 石头在前面一格：要跳过它找能堆肥的
    put_with(&mut g, hopper, state("hopper", &[("facing", "down"), ("enabled", "true")]), &[rock(), seed()]);
    assert_eq!(inside(&mut g, hopper), [("stone", 1), ("wheat_seeds", 1)], "前提：漏斗里有石头和种子");
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [("stone", 1)], "种子放进去了，石头留着");
    assert_eq!(level(&g, BIN), "1");
}

// village-blocks / 往堆肥桶里放 / 侧面放不进
#[test]
fn 侧面放不进() {
    let mut g = game();
    let hopper = BIN - IVec3::X;
    put(&mut g, BIN, bin(0));
    put_with(&mut g, hopper, state("hopper", &[("facing", "east"), ("enabled", "true")]), &[seed()]);
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [("wheat_seeds", 1)], "种子还在漏斗里");
    assert_eq!(level(&g, BIN), "0");

    // 对照：桶换成箱子，同一个漏斗就送得过去
    put(&mut g, BIN, block("chest"));
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [], "对照：漏斗是在走的");
    assert_eq!(inside(&mut g, BIN), [("wheat_seeds", 1)]);
}

// village-blocks / 往堆肥桶里放（正文：等级小于 7 才放得进）
#[test]
fn 满了放不进() {
    let mut g = game();
    let hopper = BIN + IVec3::Y;
    put(&mut g, BIN, bin(8));
    put_with(&mut g, hopper, state("hopper", &[("facing", "down"), ("enabled", "true")]), &[seed()]);
    g.tick(40);
    assert_eq!((inside(&mut g, hopper), level(&g, BIN)), (vec![("wheat_seeds", 1)], "8"), "8 级的放不进");

    put(&mut g, BIN, bin(0));
    g.tick(40);
    assert_eq!((inside(&mut g, hopper), level(&g, BIN)), (vec![], "1"), "对照：空桶放得进");
}

/// 给投掷器通一次电，等它投完再断开。
fn fire(g: &mut Game, dropper: IVec3) {
    let power = dropper + IVec3::Z;
    assert_eq!((prop(g, dropper, "triggered"), at(g, power)), ("false", AIR), "前提：还没通电");
    put(g, power, block("redstone_block"));
    assert_eq!(prop(g, dropper, "triggered"), "true", "前提：投掷器通了电");
    // 通电以后 4 刻才投（DispenserBlock.TRIGGER_DURATION）
    g.tick(5);
    edit(g, |e| e.set(power, AIR));
    assert_eq!(prop(g, dropper, "triggered"), "false", "前提：断了电，下次还能触发");
}

/// 投掷器朝着 `facing` 对着空堆肥桶，触发一次。返回那个投掷器在哪。
fn drop_into_bin(g: &mut Game, dropper: IVec3, facing: &str) -> IVec3 {
    put(g, BIN, bin(0));
    put_with(g, dropper, state("dropper", &[("facing", facing), ("triggered", "false")]), &[seed()]);
    g.lv.events.clear();
    fire(g, dropper);
    dropper
}

/// 触发过一次以后：种子还在投掷器里，桶没变，地上没有东西；把桶拿走，再触发就扔出来了。
fn kept_in_dropper(g: &mut Game, dropper: IVec3) {
    assert_eq!(inside(g, dropper), [("wheat_seeds", 1)], "种子还在投掷器里");
    assert_eq!(level(g, BIN), "0");
    assert!(g.drops().is_empty(), "地上没有掉落物：{:?}", g.drops());

    edit(g, |e| e.set(BIN, AIR));
    fire(g, dropper);
    assert_eq!(inside(g, dropper), [], "对照：前面没有桶时，这样触发是会投的");
    assert_eq!(g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>(), [("wheat_seeds", 1)]);
}

// village-blocks / 往堆肥桶里放 / 投掷器
#[test]
fn 投掷器() {
    let mut g = game();
    let down = drop_into_bin(&mut g, BIN + IVec3::Y, "down");
    assert_eq!(inside(&mut g, down), [], "朝下：种子放进去了");
    assert_eq!(level(&g, BIN), "1");
    assert!(g.drops().is_empty(), "是放进去的，不是扔出来的：{:?}", g.drops());

    let mut g = game();
    let east = drop_into_bin(&mut g, BIN - IVec3::X, "east");
    kept_in_dropper(&mut g, east);
}

// village-blocks / 往堆肥桶里放 / 合成器
#[test]
fn 合成器() {
    let mut g = game();
    let crafter = BIN + IVec3::Y;
    let hay = Some(stack("hay_block", 1));
    let mut grid = [const { None }; 9];
    grid[0] = hay.clone();
    // 干草捆拆成 9 个小麦
    let out = sim::rules::rules().craft(&grid, 3).expect("前提：有干草捆拆小麦的配方");
    assert_eq!((out.name(), out.count), ("wheat", 9), "前提：合成出一堆");
    assert!(sim::rules::rules().compost(out.id).is_some(), "前提：小麦能堆肥");
    put(&mut g, BIN, bin(0));
    put_with(&mut g, crafter, state("crafter", &[("orientation", "down_north"), ("triggered", "false")]), &[hay]);
    g.lv.events.clear();
    fire(&mut g, crafter);
    assert_eq!(inside(&mut g, crafter), [], "前提：干草捆用掉了");
    assert_eq!(level(&g, BIN), "1", "进去一个");
    let left = g.drops();
    assert!(left.iter().all(|s| s.name() == "wheat"), "扔出来的都是小麦：{left:?}");
    assert_eq!(left.iter().map(|s| s.count as u32).sum::<u32>(), 8, "剩下的 8 个扔了出来");
}

/// 合成器修东西（`RepairItemRecipe`）：诅咒留着，别的附魔没有。
#[test]
fn 合成器修理只留诅咒() {
    use sim::commands::nbt::{Compound, Tag};
    use sim::enchantment::{CURSE, ENCHANTMENTS, Enchantments, read};
    let mut g = game();
    g.lv.enchantments = std::sync::Arc::new(Enchantments::new(Vec::new(), [(CURSE.to_string(), vec!["t:curse".to_string()])].into()));
    let list = Compound::from([("t:curse".to_string(), Tag::Int(1)), ("t:other".to_string(), Tag::Int(3))]);
    let comps = sim::components::Comps::new([(ENCHANTMENTS.to_string(), Some(Tag::Compound(list)))].into());
    let sword = stack("iron_sword", 1);
    let crafter = BIN + IVec3::Y;
    put_with(&mut g, crafter, state("crafter", &[("orientation", "down_north"), ("triggered", "false")]), &[Some(Stack { damage: 200, ..sword.clone() }.with_comps(comps)), Some(Stack { damage: 200, ..sword })]);
    fire(&mut g, crafter);
    let out = g.drops();
    assert_eq!(out.iter().map(|s| (s.name(), read(s, ENCHANTMENTS))).collect::<Vec<_>>(), [("iron_sword", vec![("t:curse".to_string(), 1)])]);
}

// village-blocks / 往堆肥桶里放（正文：从下面放不进去）
#[test]
fn 从下面放不进() {
    let mut g = game();
    let up = drop_into_bin(&mut g, BIN - IVec3::Y, "up");
    kept_in_dropper(&mut g, up);
}

// village-blocks / 往堆肥桶里放（客户端不猜升没升级，等服务端：`ComposterBlock.useItemOn`）
#[test]
fn 客户端右键不改桶() {
    let mut g = game();
    put(&mut g, BIN, bin(0));
    g.held = seed().map(|s| Stack { count: 5, ..s });
    let held = |g: &Game| g.held.clone().map(|s| (s.name(), s.count));
    let top = BIN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
    g.lv.client_side = true;
    for _ in 0..5 {
        g.right_click(BIN, UP, top);
        assert_eq!((level(&g, BIN), held(&g)), ("0", Some(("wheat_seeds", 5))), "客户端：桶和手里的都不变");
    }

    // 对照：同样点一下，在服务端就放进去了（空桶放第一个一定升级）
    g.lv.client_side = false;
    g.right_click(BIN, UP, top);
    assert_eq!((level(&g, BIN), held(&g)), ("1", Some(("wheat_seeds", 4))), "对照：服务端");
}

// village-blocks / 往堆肥桶里放（粒子：`ComposterBlock.handleFill`，在桶壁里面、升级以前的桶底往上 1/32 格到桶口）
#[test]
fn 粒子在桶里() {
    // 桶底在几像素高（`ComposterBlock.SHAPES`）：0 级 2 像素，n 级 1 + 2n
    for (n, floor) in [(0, 2.0), (1, 3.0), (6, 13.0)] {
        let mut g = game();
        put(&mut g, BIN, bin(n));
        // 蛋糕一定升级（ComposterBlock.bootStrap）
        g.held = Some(stack("cake", 1));
        g.lv.events.clear();
        g.right_click(BIN, UP, BIN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        assert_eq!(level(&g, BIN), (n + 1).to_string(), "前提：升了一级");
        let puffs: Vec<_> = g.lv.events.iter().filter_map(|e| if let Event::Puff { kind, pos, spread, count } = e { Some((*kind, *pos, *spread, *count)) } else { None }).collect();
        let [("composter", pos, spread, 10)] = puffs[..] else { panic!("{n} 级：应是 10 个堆肥粒子，是 {puffs:?}") };
        let (lo, hi) = (pos - spread - BIN.as_dvec3(), pos + spread - BIN.as_dvec3());
        let (want_lo, want_hi) = (DVec3::new(0.1875, floor / 16.0 + 0.03125, 0.1875), DVec3::new(0.8125, 1.0, 0.8125));
        assert!(lo.abs_diff_eq(want_lo, 1.0e-9) && hi.abs_diff_eq(want_hi, 1.0e-9), "{n} 级：{lo} 到 {hi}");
    }
}

// ---------------- 从堆肥桶里拿 ----------------

/// 桶下面放一个空漏斗。
fn hopper_below(g: &mut Game) -> IVec3 {
    let hopper = BIN - IVec3::Y;
    put(g, hopper, state("hopper", &[("facing", "down"), ("enabled", "true")]));
    assert_eq!(inside(g, hopper), [], "前提：漏斗是空的");
    // 漏斗下面垫一块石头，里面的东西送不走
    put(g, hopper - IVec3::Y, STONE);
    hopper
}

// village-blocks / 从堆肥桶里拿 / 漏斗抽骨粉
#[test]
fn 漏斗抽骨粉() {
    let mut g = game();
    let hopper = hopper_below(&mut g);
    put(&mut g, BIN, bin(8));
    g.lv.events.clear();
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [("bone_meal", 1)]);
    assert_eq!(level(&g, BIN), "0");
    assert_eq!(heard(&g, "block.composter.empty"), 0, "抽走时不出声，听到的有 {:?}", g.sounds());
    assert!(g.drops().is_empty(), "没有掉在外面：{:?}", g.drops());
}

// village-blocks / 从堆肥桶里拿 / 不吸桶里的掉落物
#[test]
fn 不吸桶里的掉落物() {
    let mut g = game();
    let hopper = hopper_below(&mut g);
    put(&mut g, BIN, bin(3));
    // 桶底 2/16 厚，躺在桶底上
    let pos = BIN.as_dvec3() + DVec3::new(0.5, 0.125, 0.5);
    g.lv.loose = vec![Loose { pos, stack: Some(stack("dirt", 1)) }];
    let lying = |g: &Game| g.lv.loose.iter().filter_map(|l| l.stack.clone()).map(|s| (s.name(), s.count)).collect::<Vec<_>>();
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [], "漏斗还是空的");
    assert_eq!(lying(&g), [("dirt", 1)], "掉落物还在");
    assert_eq!(level(&g, BIN), "3");

    // 对照：桶没了，同一个地方的掉落物就吸得走
    edit(&mut g, |e| e.set(BIN, AIR));
    g.tick(40);
    assert_eq!(inside(&mut g, hopper), [("dirt", 1)], "对照：漏斗够得着那个掉落物");
    assert_eq!(lying(&g), []);
}

/// 扔出来的东西：(在哪, 名字, 几个)。
fn thrown(g: &Game) -> Vec<(DVec3, &'static str, u8)> {
    g.lv.events.iter().filter_map(|e| if let Event::Throw { pos, stack, .. } = e { Some((*pos, stack.name(), stack.count)) } else { None }).collect()
}

// village-blocks / 从堆肥桶里拿 / 右键拿骨粉
#[test]
fn 右键拿骨粉() {
    let mut g = game();
    // 位置带随机，多拿几次，每次都要在范围里
    for i in 0..50 {
        put(&mut g, BIN, bin(8));
        g.lv.events.clear();
        g.right_click(BIN, UP, BIN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        assert_eq!(level(&g, BIN), "0", "第 {i} 次");
        assert_eq!(heard(&g, "block.composter.empty"), 1, "第 {i} 次：响一声");
        assert_eq!(g.drops().len(), 1, "第 {i} 次：只掉一叠");
        let out = thrown(&g);
        let [(pos, name, count)] = out[..] else { panic!("第 {i} 次：应在定好的位置出现一个掉落物，是 {out:?}") };
        assert_eq!((name, count), ("bone_meal", 1), "第 {i} 次");
        let off = pos - BIN.as_dvec3() - DVec3::new(0.5, 1.01, 0.5);
        assert!(off.y.abs() < 1e-6, "第 {i} 次：应在桶底往上 1.01 格，差 {}", off.y);
        assert!(off.x.abs() <= 0.35 + 1e-6 && off.z.abs() <= 0.35 + 1e-6, "第 {i} 次：离中心不超过 0.35 格，差 {off}");
    }
}

// village-blocks / 从堆肥桶里拿 / 直接放 7 级
#[test]
fn 直接放7级() {
    let mut g = game();
    put(&mut g, BIN, bin(7));
    g.tick(19);
    assert_eq!(level(&g, BIN), "7", "还没到 20 刻");
    g.tick(1);
    assert_eq!(level(&g, BIN), "8");
}

// village-blocks / 从堆肥桶里拿（正文：升到 7 级过 20 刻变成 8 级；放东西升上去的）
#[test]
fn 放到7级再等熟() {
    let mut g = game();
    put(&mut g, BIN, bin(6));
    let cake = stack("cake", 1);
    assert_eq!(sim::rules::rules().compost(cake.id), Some(100), "前提：蛋糕一定升级（ComposterBlock.bootStrap）");
    g.held = Some(cake);
    g.right_click(BIN, UP, BIN.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    assert_eq!((level(&g, BIN), g.held.is_none()), ("7", true), "前提：蛋糕放进去了，升到 7 级");
    g.tick(19);
    assert_eq!(level(&g, BIN), "7", "还没到 20 刻");
    g.tick(1);
    assert_eq!(level(&g, BIN), "8");
}

// ---------------- 只看视线的朝向 ----------------

/// 玩家朝 `yaw`、`pitch` 看，点 `on` 的 `face` 面放 `name`，返回放下来的样子。
fn place(name: &str, on: IVec3, face: usize, yaw: f32, pitch: f32) -> BlockId {
    let mut g = game();
    g.world.set(on, STONE);
    (g.player.y_rot, g.player.x_rot) = (yaw, pitch);
    let u = Use { pos: on, face, point: on.as_dvec3() + 0.5 + vec(face).as_dvec3() * 0.5, inside: false, yaw, pitch, shift: false };
    let who = Actor { player: &g.player, held: Some(stack(name, 1)), offhand: None, armor: [const { None }; 4] };
    let mut e = Edits::new(&g.world, &mut g.lv);
    let (p, id) = e.place_as(block(name), u, &who).unwrap_or_else(|| panic!("前提：{name} 放得下"));
    assert_eq!(p, on + vec(face), "前提：{name} 贴着点的那一面放");
    assert_eq!(reg().block(id).name, name);
    id
}

// village-blocks / 只看视线的朝向 / 点着地面平视
#[test]
fn 点着地面平视() {
    let ground = IVec3::new(4, 63, 4);
    // 偏航 0 是朝南
    let placed = |name| place(name, ground, UP, 0.0, 0.0);
    for (name, want) in [("barrel", "north"), ("dispenser", "north"), ("dropper", "north"), ("piston", "north"), ("sticky_piston", "north"), ("observer", "south")] {
        assert_eq!(reg().get(placed(name), "facing"), Some(want), "{name}");
    }
    // 合成器的朝向和哪边是上写在一起：正面_上面
    let crafter = reg().get(placed("crafter"), "orientation").expect("前提：合成器有 orientation");
    assert_eq!(crafter.split('_').next(), Some("north"), "合成器：{crafter}");
}

// village-blocks / 只看视线的朝向 / 低头放
#[test]
fn 低头放() {
    let wall = IVec3::new(4, 65, 4);
    assert_eq!(reg().get(place("barrel", wall, N, 0.0, 80.0), "facing"), Some("up"));
}

// ---------------- 几个人开同一个箱子 ----------------

/// 有人打开（`open`）或者关上：这一下出的开关声，和 `p` 的盖子最后被告知开还是关（没告知是 None）。
fn view(g: &mut Game, m: &Menu, open: bool) -> (Vec<String>, Option<bool>) {
    g.lv.events.clear();
    edit(g, |e| e.view(m, open));
    let sounds = g.sounds().into_iter().map(|s| s.0).filter(|n| n.ends_with(".open") || n.ends_with(".close")).collect();
    let lid = g.lv.events.iter().filter_map(|e| if let Event::Lid { pos, open } = e { (*pos == m.pos()).then_some(*open) } else { None }).last();
    (sounds, lid)
}

// village-blocks / 几个人开同一个箱子 / 两个人先后开关木桶
#[test]
fn 两个人先后开关木桶() {
    let mut g = game();
    put(&mut g, BIN, state("barrel", &[("open", "false")]));
    let m = Menu::Chest(BIN, None);
    for (who, open, sounds, after) in [("甲开", true, vec!["block.barrel.open"], "true"), ("乙开", true, vec![], "true"), ("甲关", false, vec![], "true"), ("乙关", false, vec!["block.barrel.close"], "false")] {
        assert_eq!(view(&mut g, &m, open).0, sounds, "{who}：声音");
        assert_eq!(prop(&g, BIN, "open"), after, "{who}：以后的 open");
    }
}

// village-blocks / 几个人开同一个箱子 / 两个人开箱子和末影箱（正文里还有潜影盒）
#[test]
fn 两个人开箱子和末影箱() {
    for (name, m) in [("chest", Menu::Chest(BIN, None)), ("ender_chest", Menu::Ender(BIN)), ("shulker_box", Menu::Chest(BIN, None))] {
        let mut g = game();
        put(&mut g, BIN, block(name));
        let (opened, closed) = (format!("block.{name}.open"), format!("block.{name}.close"));
        assert_eq!(view(&mut g, &m, true), (vec![opened], Some(true)), "{name}：甲开，响一声，盖子打开");
        for (who, open) in [("乙开", true), ("甲关", false)] {
            let (sounds, lid) = view(&mut g, &m, open);
            assert!(sounds.is_empty(), "{name}：{who}不出声，听到 {sounds:?}");
            assert_ne!(lid, Some(false), "{name}：{who}的时候盖子不合上");
        }
        assert_eq!(view(&mut g, &m, false), (vec![closed], Some(false)), "{name}：乙关，响一声，盖子合上");
    }
}

// ---------------- 给模组的方法 ----------------

// village-blocks / 给模组的方法 / 模组放和拿
#[test]
fn 模组放和拿() {
    let mut g = game();
    put(&mut g, BIN, bin(0));
    let (mut seeds, mut stone) = (seed().unwrap(), rock().unwrap());
    seeds.count = 2;
    assert!(edit(&mut g, |e| e.insert_compost(BIN, &mut seeds)), "种子放得进去");
    assert_eq!((seeds.count, level(&g, BIN)), (1, "1"), "用掉一个，桶是 1 级");
    assert!(!edit(&mut g, |e| e.insert_compost(BIN, &mut stone)), "石头放不进去");
    assert_eq!((stone.count, level(&g, BIN)), (1, "1"), "石头没有用掉，桶没变");

    g.lv.events.clear();
    assert!(!edit(&mut g, |e| e.extract_compost(BIN)), "没熟的拿不出来");
    assert!(g.drops().is_empty(), "也不掉东西：{:?}", g.drops());

    put(&mut g, BIN, bin(8));
    g.lv.events.clear();
    assert!(edit(&mut g, |e| e.extract_compost(BIN)), "8 级的拿得出来");
    let out = thrown(&g);
    let [(pos, "bone_meal", 1)] = out[..] else { panic!("应掉出一个骨粉，是 {out:?}") };
    assert!(pos.floor().as_ivec3() == BIN + IVec3::Y, "应在桶上面，在 {pos}");
    assert_eq!(level(&g, BIN), "0");
}
