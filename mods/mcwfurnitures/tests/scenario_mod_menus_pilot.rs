//! 场景测试：试点 Macaw 家具的菜单和柜台（openspec 变更 mod-menus，规格 `mod-menus`「试点 Macaw 家具的菜单和界面」、
//! `mod-capabilities`「试点 Macaw 家具的柜台」）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装没有 jar 的家具模组（CI 上没有 jar 也要跑）。
//!
//! 这里是不读模组 jar 的 5 个场景，和正文里标题不画的那一条；「界面和贴图」要读 jar，在 `jar_menu_texture.rs`。
//!
//! 约定：
//! - 注册表在本测试二进制里装一次，只有家具模组；测试世界是 `modtest::Flat`（y < 64 是石头，其余空气）；
//! - 方块用 `Edits::set` 放，方块实体由它自己建出来；
//! - 期望值一律来自规格。

use modapi::client::menu::MenuScreens;
use modapi::{BlockId,DVec3, Env, IVec3, MenuKey, MenuType, MenuTypes, MoveTo, SlotAt, Stack, reg};
use modtest::sim::level::{Level, View};
use modtest::sim::mob::Mobs;
use modtest::sim::place::{Edits, N, Use};
use modtest::sim::player::{GameMode, Player};
use modtest::sim::uses::{Did, Hand, Menu};
use modtest::{Flat, Game, RulesDir};
use std::sync::Arc;
use world::blocks::flag;

const P0: IVec3 = IVec3::new(0, 64, 0);
const COUNTER: &str = "mcwfurnitures:oak_drawer_counter";
const MENU: &str = "mcwfurnitures:example_chest";

/// 装上只有家具模组的全局注册表，一个进程只装一次；装不上时 panic。
fn install() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&mcwfurnitures::MOD])) {
        panic!("装不上家具模组：{e}");
    }
}

/// 建一局，只有家具模组；玩家站在 (0.5,64,-4.5)，生存模式，空手。规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    install();
    let rules = RulesDir::new();
    let hooks = Arc::new(modapi::build(&[&mcwfurnitures::MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let mut lv = Level::new(1);
    lv.set_hooks(hooks.clone());
    lv.clock = 6000;
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(hooks.clone());
    let player = Player::new(DVec3::new(0.5, 64.0, -4.5), GameMode::Survival);
    let g = Game { world: Flat::default(), lv, mobs, hooks, player, held: None, offhand: None, armor: [const { None }; 4], sneaking: false, life: Default::default(), prey: false, struck: Vec::new(), shot: Vec::new() };
    (g, rules)
}

/// 开一批改动，做完写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, b) in l {
        g.world.set(IVec3::from(p), b);
    }
    r
}

/// 方块 `name` 的默认状态，再把 `props` 里的属性设成给的值；每个属性都确认设上了。
fn state(name: &str, props: &[(&str, &str)]) -> BlockId {
    let r = reg();
    let mut id = r.default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"));
    for &(k, v) in props {
        id = r.with(id, k, v);
        assert_eq!(r.get(id, k), Some(v), "前提：{name} 的属性 {k} 应是 {v}");
    }
    id
}

fn item(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

/// 在 `p` 放下方块（`Edits::set`），确认放成了。
fn set(g: &mut Game, p: IVec3, id: BlockId) {
    edit(g, |e| e.set(p, id));
    assert_eq!(g.world.block(p), id, "前提：{p} 的方块应放下了");
}

/// `p` 这一格容器里的东西：(第几格, 物品名, 数量)。没有方块实体时 panic。
fn contents(g: &Game, p: IVec3) -> Vec<(usize, &'static str, u8)> {
    let be = g.lv.entities.get(&p).unwrap_or_else(|| panic!("{p} 没有方块实体"));
    be.items.iter().enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s.name(), s.count))).collect()
}

/// 家具模组的 `example_chest`。
fn example_chest(g: &Game) -> (MenuKey, &MenuType) {
    let types = MenuTypes::of(&g.hooks);
    let key = types.by_name(MENU).unwrap_or_else(|| panic!("查不到菜单类型 {MENU}"));
    (key, types.get(key).expect("按句柄应取得到菜单类型"))
}

// ---------------- mod-menus：试点 Macaw 家具的菜单和界面 ----------------

// mod-menus / 试点 Macaw 家具的菜单和界面 / 菜单类型照 jar
#[test]
fn 菜单类型照_jar() {
    let (g, _r) = game();
    let (_, ty) = example_chest(&g);
    assert_eq!(ty.slots.len(), 63, "格子数");
    let at = |i: usize| (ty.slots[i].at, ty.slots[i].x, ty.slots[i].y);
    assert_eq!(at(0), (SlotAt::Player(0), 8, 18), "第 0 个格子");
    assert_eq!(at(26), (SlotAt::Player(26), 152, 54), "第 26 个格子");
    assert_eq!(at(27), (SlotAt::Player(9), 8, 84), "第 27 个格子");
    assert_eq!(at(62), (SlotAt::Player(8), 152, 142), "第 62 个格子");
    // 需求正文：前 27 个 (8, 18) 起 9 列 3 排，指向玩家第 0 到 26 格；接着背包 27 格 (8, 84)，快捷栏 9 格 (8, 142)
    for i in 0..63usize {
        let (player, k, y0) = match i {
            0..27 => (i, i, 18),
            27..54 => (i - 27 + 9, i - 27, 84),
            _ => (i - 54, i - 54, 142),
        };
        let want = (SlotAt::Player(player as u8), 8 + (k % 9) as i16 * 18, y0 + (k / 9) as i16 * 18);
        assert_eq!(at(i), want, "第 {i} 个格子");
    }
}

// mod-menus / 试点 Macaw 家具的菜单和界面 / Shift 点击照 jar
#[test]
fn shift_点击照_jar() {
    let (g, _r) = game();
    let (_, ty) = example_chest(&g);
    let s = item("minecraft:cobblestone", 1);
    let to = |i: usize| (ty.quick_move)(i, &s);
    // 区间不含末尾：27 到 62 是 27..63，0 到 26 是 0..27
    let back = vec![MoveTo::new(27, 63, true)];
    let front = vec![MoveTo::new(0, 27, false)];
    assert_eq!(to(0), back, "第 0 格往 27 到 62 倒着搬");
    assert_eq!(to(30), front, "第 30 格往 0 到 26 顺着搬");
    // 需求正文：前 27 格、后 36 格的边界
    assert_eq!(to(26), back, "第 26 格还是前 27 格");
    assert_eq!(to(27), front, "第 27 格已经是后 36 格");
    assert_eq!(to(62), front, "第 62 格是后 36 格的最后一格");
}

// mod-menus / 试点 Macaw 家具的菜单和界面 /（正文「照 jar」：`FurnitureStorageScreeen.extractLabels` 给的颜色是 4210752，
// 透明度 0，26.3 的 `GuiGraphicsExtractor.text` 不画，所以两行标题看不见。用户 2026-12-25 定的，以原版为准）
#[test]
fn 两行标题照_jar_不画() {
    let (g, _r) = game();
    let screen = MenuScreens::get(&g.hooks, example_chest(&g).0).unwrap_or_else(|| panic!("{MENU} 没有注册界面"));
    assert_eq!(screen.label_color, 4210752, "两行标题的颜色");
    assert_eq!(screen.label_color >> 24, 0, "透明度是 0，画出来看不见");
}

// mod-menus / 试点 Macaw 家具的菜单和界面 / 柜台还是三排箱子
#[test]
fn 柜台还是三排箱子() {
    let (mut g, _r) = game();
    // 前提：example_chest 确实注册了，柜台没用它才有意义
    let key = example_chest(&g).0;
    set(&mut g, P0, state(COUNTER, &[]));
    assert!(g.held.is_none(), "前提：空手");
    let u = Use { pos: P0, face: N, point: P0.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
    let eye = g.player.pos + DVec3::new(0.0, 1.62, 0.0);
    let mut held = None;
    let did = edit(&mut g, |e| {
        let mut h = Hand {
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
            hurt: (modtest::sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        e.use_block(&u, &mut h)
    });
    assert_ne!(did, Did::Open(Menu::Mod(P0, key)), "不应打开 example_chest");
    assert_eq!(did, Did::Open(Menu::Chest(P0, None)), "应打开通用的箱子界面，不带另一半");
    assert_eq!(edit(&mut g, |e| e.entity(P0).items.len()), 27, "三排，每排 9 格");
}

// ---------------- mod-capabilities：试点 Macaw 家具的柜台 ----------------

// mod-capabilities / 试点 Macaw 家具的柜台 / 漏斗放进柜台
#[test]
fn 漏斗放进柜台() {
    let (mut g, _r) = game();
    let hopper = P0 + IVec3::Y;
    set(&mut g, P0, state(COUNTER, &[]));
    set(&mut g, hopper, state("minecraft:hopper", &[("facing", "down")]));
    edit(&mut g, |e| {
        assert!(e.entity(P0).items.iter().all(|s| s.is_none()), "前提：柜台是空的");
        e.entity(hopper).items[0] = Some(item("minecraft:cobblestone", 3));
    });
    let cobble = item("minecraft:cobblestone", 1).name();
    assert_eq!(contents(&g, hopper), [(0, cobble, 3)], "前提：漏斗里有 3 个圆石");
    g.tick(40);
    assert_eq!(contents(&g, P0), [(0, cobble, 3)], "柜台第 0 格应是 3 个圆石，别的格子是空的");
    assert!(contents(&g, hopper).is_empty(), "漏斗应是空的，实际：{:?}", contents(&g, hopper));
}

/// 在 P0 放下 `container`，27 格都塞满石头，再在东边放一个对着它的比较器，走 4 刻；返回比较器的（输出, 亮没亮）。
/// 比较器每次都拆掉重放，读数不会是上一次留下的。
fn comparator_reads(g: &mut Game, container: BlockId) -> (u16, Option<&'static str>) {
    let at = P0 + IVec3::X;
    set(g, at, modapi::AIR);
    set(g, P0, modapi::AIR);
    set(g, P0, container);
    let stone = item("minecraft:stone", 64);
    edit(g, |e| e.entity(P0).items.fill(Some(stone.clone())));
    // facing 是输入那一面：朝西 = 读西边的 P0
    set(g, at, state("minecraft:comparator", &[("facing", "west")]));
    g.tick(4);
    let full: Vec<(usize, &str, u8)> = (0..27).map(|i| (i, stone.name(), 64)).collect();
    assert_eq!(contents(g, P0), full, "前提：27 格都塞满了石头");
    let out = g.lv.entities.get(&at).expect("比较器应有方块实体").data[0];
    (out, reg().get(g.world.block(at), "powered"))
}

// mod-capabilities / 试点 Macaw 家具的柜台 / 比较器读到 0
#[test]
fn 比较器读到_0() {
    let (mut g, _r) = game();
    // 对照：同一个位置、同一个比较器，塞满的原版箱子读到 15，说明比较器接对了
    assert_eq!(comparator_reads(&mut g, state("minecraft:chest", &[])), (15, Some("true")), "对照：塞满的原版箱子");
    let counter = state(COUNTER, &[]);
    assert_eq!(comparator_reads(&mut g, counter), (0, Some("false")), "塞满的柜台应读到 0");
    // 需求正文：hasAnalogOutputSignal 返回真。没登记的方块也读到 0，靠这一条分开
    assert!(reg().state(counter).flag(flag::ANALOG), "柜台的 hasAnalogOutputSignal 应是真");
}
