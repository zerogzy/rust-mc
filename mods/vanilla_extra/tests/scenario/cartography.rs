//! 场景测试：制图台（openspec 变更 vanilla-extra-cartography，specs/vanilla-extra-cartography/spec.md）「制图台的界面」「制图台做什么」。
//! 右键、点格子都走 `game::Game` 收动作的那条路，打开界面走服务端的 `server::action::opened`。界面的样子在 `cartography_screen.rs`，
//! 场景「专用服务器」在 `crates/client/src/scenario_cartography.rs`。
//!
//! 期望值来自规格和 26.3 `CartographyTableMenu`。格子编号：0 地图，1 材料，2 结果，3 起是背包 27 格，30 起是快捷栏 9 格。
//! 新地图在点的那一下里就要建好，所以点完直接看，不走刻。

use crate::banners::{Flat, game as world_with_player, stack, use_on};
use game::menu::ContainerInput::{self, Clone as Copy, Pickup, QuickMove, Swap, Throw};
use game::{Action, Game, NoHost, Show};
use glam::IVec3;
use modtest::{RulesDir, sim};
use sim::Blocks;
use sim::item::{Name, Slot, Stack};
use sim::map::{Map, MapBanner};
use sim::menu::{MenuKey, MenuTypes};
use sim::player::GameMode;
use sim::uses::Menu;
use world::{AIR, BlockId, STONE, reg};

/// 制图台在这里，玩家在它的 −Z 那边 2 格。
const AT: IVec3 = IVec3::new(0, 65, 3);
const MAP: i16 = 0;
const ADDITIONAL: i16 = 1;
const RESULT: i16 = 2;
/// 背包第一格（`Inventory::items` 的 9）。
const BACKPACK: i16 = 3;
/// 快捷栏第一格（`Inventory::items` 的 0）。
const HOTBAR: i16 = 30;

/// 有一张制图台的一局。
struct Table {
    g: Game,
    w: Flat,
    key: MenuKey,
    _rules: RulesDir,
}

impl Table {
    /// 制图台放好了，还没打开。
    fn closed(mode: GameMode) -> Table {
        let (mut g, mut w) = world_with_player(mode);
        // 菜单类型的编号按装的先后排，要和 `setup` 装的一样
        let rules = RulesDir::new();
        let built = modtest::Game::new(&[&modtest::TEST_A, &modtest::TEST_B, &vanilla_extra::MOD], rules.path()).expect("启动成功");
        g.lv.set_hooks(built.hooks.clone());
        g.mobs.set_hooks(built.hooks.clone());
        let key = MenuTypes::of(&built.hooks).by_name("minecraft:cartography_table").expect("应登记了制图台的菜单");
        w.0.insert(AT.to_array(), table());
        Table { g, w, key, _rules: rules }
    }

    fn new() -> Table {
        Table::mode(GameMode::Survival)
    }

    /// 打开了界面。
    fn mode(mode: GameMode) -> Table {
        let mut t = Table::closed(mode);
        t.open();
        t
    }

    /// 右键制图台朝玩家的那一面，走一刻，界面开着。
    #[track_caller]
    fn open(&mut self) {
        use_on(&mut self.g, &mut self.w, AT, -IVec3::Z);
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        let want = Menu::Block(AT, self.key, table());
        assert_eq!(server::action::opened(&mut self.g, &mut self.w, &round), [(self.g.id, want)], "右键应打开制图台的界面");
        assert_eq!(self.g.menu.menu, Some(want));
        assert_eq!(self.g.menu.slots.len(), 39, "三格加玩家的 36 格");
    }

    fn close(&mut self) {
        self.g.act(Action::ContainerClose { container_id: self.g.menu.id }, &mut self.w);
        assert_eq!(self.g.menu.menu, None, "前提：关上了");
    }

    fn click(&mut self, slot: i16, button: u8, input: ContainerInput) {
        self.g.act(Action::ContainerClick { container_id: self.g.menu.id, slot_num: slot, button_num: button, input }, &mut self.w);
    }

    /// 走一刻，返回这一刻里制图台响了几声；都在制图台那里。
    fn tick(&mut self) -> usize {
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        let all = round.shows.iter().filter_map(|s| match s {
            Show::Sound { sound, pos, .. } if sound.ends_with("ui.cartography_table.take_result") => Some(*pos),
            _ => None,
        });
        let at = AT.as_dvec3() + 0.5;
        all.inspect(|p| assert!(p.distance(at) < 1.0, "声音在 {p}，应在制图台那里")).count()
    }

    fn slot(&self, slot: i16) -> Slot {
        self.g.menu.get(&self.g.inv, self.g.menu.slots[slot as usize])
    }

    /// 鼠标拿着 `s` 左键点 `slot`，返回鼠标上剩的，鼠标清空。
    fn put(&mut self, slot: i16, s: Stack) -> Slot {
        self.g.inv.carried = Some(s);
        self.click(slot, 0, Pickup);
        self.g.inv.carried.take()
    }

    /// 两个原料格放上东西，都放得进。
    #[track_caller]
    fn load(&mut self, map: Stack, additional: Stack) {
        for (slot, s) in [(MAP, map), (ADDITIONAL, additional)] {
            assert_eq!(self.put(slot, s.clone()), None, "前提：{} 放得进第 {slot} 格", s.name());
            assert_eq!(self.slot(slot), Some(s));
        }
    }

    /// 世界里新加一张画过、带一面旗帜标记的图，返回编号。
    fn draw(&mut self, scale: u8) -> u32 {
        let mut m = Map::new(0.5, 0.5, scale);
        // 有画过的，也有没画到的
        m.pixels.iter_mut().enumerate().for_each(|(i, p)| *p = (i % 7) as u8 * 4);
        m.banners = vec![MapBanner { pos: IVec3::new(3, 64, 5), color: 14, name: Name::new("家") }];
        self.g.lv.add_map(m)
    }

    fn drawn(&self, id: u32) -> &Map {
        self.g.lv.map(id).unwrap_or_else(|| panic!("世界里应有 {id} 号地图"))
    }

    /// 物品栏里地图的编号，排好序。
    fn have(&self) -> Vec<(u32, u8)> {
        let mut v: Vec<_> = self.g.inv.items.iter().flatten().filter(|s| s.name() == "filled_map").map(|s| (s.tag, s.count)).collect();
        v.sort();
        v
    }

    fn count(&self, name: &str) -> u32 {
        self.g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
    }
}

fn table() -> BlockId {
    reg().default_of("cartography_table").expect("应有制图台")
}

/// `n` 张编号 `id` 的地图。
fn map(id: u32, n: u8) -> Stack {
    Stack { tag: id, ..stack("filled_map", n) }
}

// ---------------- 制图台的界面 ----------------

// vanilla-extra-cartography / 制图台的界面 / 格子收什么
#[test]
fn what_the_slots_accept() {
    let mut t = Table::new();
    let id = t.draw(0);
    let cases = [
        (MAP, map(id, 1), true),
        // 没有编号的已填地图：原版认 `minecraft:map_id` 组件
        (MAP, map(0, 1), false),
        (MAP, stack("map", 1), false),
        (MAP, stack("paper", 1), false),
        (ADDITIONAL, stack("paper", 1), true),
        (ADDITIONAL, stack("map", 1), true),
        (ADDITIONAL, stack("glass_pane", 1), true),
        (ADDITIONAL, stack("stone", 1), false),
        (ADDITIONAL, map(id, 1), false),
        (RESULT, map(id, 1), false),
        (RESULT, stack("paper", 1), false),
    ];
    for (slot, s, takes) in cases {
        let left = t.put(slot, s.clone());
        let want = if takes { (Some(s.clone()), None) } else { (None, Some(s.clone())) };
        assert_eq!((t.slot(slot), left), want, "往第 {slot} 格放 {} {}", s.name(), s.tag);
        t.g.inv.craft = Default::default();
    }
}

// vanilla-extra-cartography / 制图台的界面：需求里的"手上拿着方块时也 SHALL 打开界面、不往上放"
#[test]
fn opens_with_a_block_in_hand() {
    let mut t = Table::closed(GameMode::Survival);
    t.g.inv.items[0] = Some(stack("stone", 5));
    // 对照：右键旁边的石头放得下
    let other = AT + IVec3::X * 2;
    t.w.0.insert(other.to_array(), STONE);
    use_on(&mut t.g, &mut t.w, other, -IVec3::Z);
    let front = |t: &Table, p: IVec3| t.w.block(p.x, p.y, p.z - 1);
    assert_eq!((front(&t, other), t.count("stone")), (STONE, 4), "前提：手上的石头放得下");

    t.open();
    assert_eq!((front(&t, AT), t.count("stone")), (AIR, 4), "没有放在制图台上");
    assert_eq!(t.w.block(AT.x, AT.y, AT.z), table(), "制图台没变");
}

// vanilla-extra-cartography / 制图台的界面 / 关上还东西
#[test]
fn closing_gives_the_inputs_back() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 1), stack("paper", 5));
    assert!(t.slot(RESULT).is_some(), "前提：结果格里显示着放大的");
    t.close();
    assert_eq!((t.have(), t.count("paper")), (vec![(id, 1)], 5), "两样都回到物品栏");
    assert!(t.g.inv.craft.iter().all(|s| s.is_none()), "原料格里不应还有一份");
    assert_eq!(t.g.lv.maps.len(), 1, "没有多出地图");
    assert!(t.g.drops.list.is_empty(), "放得下，不应掉出来");
}

// vanilla-extra-cartography / 制图台的界面 / Shift 点击
#[test]
fn shift_clicks() {
    let mut t = Table::new();
    let id = t.draw(0);
    let (m, paper, stone) = (map(id, 1), stack("paper", 1), stack("stone", 7));
    t.g.inv.items[9..12].clone_from_slice(&[Some(m.clone()), Some(paper.clone()), Some(stone.clone())]);

    t.click(BACKPACK, 0, QuickMove);
    assert_eq!((t.slot(MAP), t.slot(BACKPACK)), (Some(m), None), "地图进地图格");
    t.click(BACKPACK + 1, 0, QuickMove);
    assert_eq!((t.slot(ADDITIONAL), t.slot(BACKPACK + 1)), (Some(paper), None), "纸进材料格");
    t.click(BACKPACK + 2, 0, QuickMove);
    assert_eq!((t.slot(HOTBAR), t.slot(BACKPACK + 2)), (Some(stone.clone()), None), "石头从背包到快捷栏");
    t.click(HOTBAR, 0, QuickMove);
    assert_eq!((t.slot(BACKPACK), t.slot(HOTBAR)), (Some(stone), None), "石头从快捷栏到背包");

    t.click(RESULT, 0, QuickMove);
    assert_eq!(t.have(), [(id + 1, 1)], "结果进物品栏，是新的一张");
    // 倒着找空格子（moveItemStackTo(stack, 3, 39, true)）
    assert_eq!(t.slot(HOTBAR + 8), Some(map(id + 1, 1)), "快捷栏最后一格");
    assert_eq!([t.slot(MAP), t.slot(ADDITIONAL), t.slot(RESULT)], [const { None }; 3], "三格都空了");
    assert_eq!(t.drawn(id + 1).scale, 1);
}

// vanilla-extra-cartography / 制图台的界面 / Shift 一次拿好几张
#[test]
fn shift_takes_a_new_map_each_time() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 3), stack("paper", 3));
    t.click(RESULT, 0, QuickMove);
    assert_eq!(t.have(), [(id + 1, 1), (id + 2, 1), (id + 3, 1)], "三张，编号各不相同");
    for (n, _) in t.have() {
        assert_eq!(t.drawn(n).scale, 1, "{n} 号");
    }
    assert_eq!(t.g.lv.maps.len(), 4, "正好多三张");
    assert_eq!([t.slot(MAP), t.slot(ADDITIONAL)], [const { None }; 2], "两个原料格都空了");
}

// ---------------- 制图台做什么 ----------------

// vanilla-extra-cartography / 制图台做什么 / 放大
#[test]
fn paper_zooms_out() {
    let mut t = Table::new();
    let id = t.draw(0);
    let was = t.drawn(id).clone();
    t.load(map(id, 1), stack("paper", 1));
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried, Some(map(id + 1, 1)), "新编号，编号上没有留着标记");
    let new = t.drawn(id + 1);
    assert_eq!((new.scale, new.locked), (1, false));
    assert!(new.pixels.iter().all(|&p| p == 0), "画面是空的");
    assert_eq!(new.center, Map::new(0.5, 0.5, 1).center, "对齐到大一级的格子");
    assert_eq!(*t.drawn(id), was, "原来那张没有变");
    assert_eq!([t.slot(MAP), t.slot(ADDITIONAL)], [const { None }; 2], "各用掉一个");
}

// vanilla-extra-cartography / 制图台做什么 / 放大到头
#[test]
fn level_four_is_the_end() {
    let mut t = Table::new();
    let (three, four) = (t.draw(3), t.draw(4));
    t.load(map(four, 1), stack("paper", 1));
    assert_eq!(t.slot(RESULT), None);
    t.click(RESULT, 0, Pickup);
    assert_eq!((t.g.inv.carried.clone(), t.slot(MAP)), (None, Some(map(four, 1))), "什么也拿不到，原料还在");
    t.g.inv.craft = Default::default();
    t.load(map(three, 1), stack("paper", 1));
    assert!(t.slot(RESULT).is_some(), "对照：第 3 级的还能放大");
}

// vanilla-extra-cartography / 制图台做什么 / 锁住
#[test]
fn glass_pane_locks() {
    let mut t = Table::new();
    let id = t.draw(2);
    let was = t.drawn(id).clone();
    t.load(map(id, 1), stack("glass_pane", 1));
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried, Some(map(id + 1, 1)), "新编号，编号上没有留着标记");
    let new = t.drawn(id + 1);
    assert!(new.locked, "锁住了");
    assert!(new.pixels == was.pixels, "画面一样");
    assert_eq!((new.center, new.scale, &new.banners), (was.center, 2, &was.banners), "中心、比例、旗帜标记一样");
    assert_eq!(*t.drawn(id), was, "原来那张没有变，也没有锁");
    assert_eq!([t.slot(MAP), t.slot(ADDITIONAL)], [const { None }; 2], "各用掉一个");
}

// vanilla-extra-cartography / 制图台做什么 / 锁住的只能复制
#[test]
fn locked_maps_can_only_be_copied() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.g.lv.maps[id as usize - 1].locked = true;
    for (item, want) in [("paper", None), ("glass_pane", None), ("map", Some(map(id, 2)))] {
        t.g.inv.craft = Default::default();
        t.load(map(id, 1), stack(item, 1));
        assert_eq!(t.slot(RESULT), want, "锁住的加 {item}");
    }
}

// vanilla-extra-cartography / 制图台做什么 / 复制
#[test]
fn empty_map_copies() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 3), stack("map", 2));
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried, Some(map(id, 2)));
    assert_eq!((t.slot(MAP), t.slot(ADDITIONAL)), (Some(map(id, 2)), Some(stack("map", 1))));
    assert_eq!(t.g.lv.maps.len(), 1, "复制的还是那一张图");
}

// vanilla-extra-maps / 复制、锁住探险地图 / 制图台（openspec 变更 vanilla-extra-maps）
//
// 26.3 `CartographyTableMenu`：地图格收带 `map_id` 的；加纸要物品在标签 `extendable_maps` 里（官方 jar 里只有已填地图）；
// 锁住、复制对哪种地图都行，结果是同一种物品，组件照搬
#[test]
fn explorer_maps_copy_and_lock_but_do_not_zoom() {
    let mut t = Table::new();
    let id = t.draw(2);
    t.g.lv.maps[id as usize - 1].unlimited = true;
    let mut one = Stack { tag: id, ..stack("plains_village_map", 1) };
    let mark = sim::commands::snbt::parse(r#"{"+":{type:"minecraft:village_plains",x:20d,z:-10d,rotation:180f}}"#).expect("写法是对的");
    sim::components::apply(&mut one, &[("minecraft:map_decorations".to_string(), Some(mark))].into());

    t.load(one.clone(), stack("paper", 1));
    assert_eq!(t.slot(RESULT), None, "加纸没有结果");
    t.click(RESULT, 0, Pickup);
    assert_eq!((t.g.inv.carried.as_ref(), t.slot(MAP).as_ref(), t.g.lv.maps.len()), (None, Some(&one), 1), "什么也拿不到，原料还在");
    t.g.inv.craft = Default::default();
    t.load(map(id, 1), stack("paper", 1));
    assert!(t.slot(RESULT).is_some(), "对照：同一张图的已填地图能放大");

    t.g.inv.craft = Default::default();
    t.load(one.clone(), stack("map", 1));
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried.take(), Some(Stack { count: 2, ..one.clone() }), "加空地图：两张同编号的，标记也在");
    assert_eq!(t.g.lv.maps.len(), 1, "复制的还是那一张图");

    t.load(one.clone(), stack("glass_pane", 1));
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried.take(), Some(Stack { tag: id + 1, ..one }), "加玻璃板：同一种物品，新编号");
    let (was, new) = (t.drawn(id), t.drawn(id + 1));
    assert!(new.locked && !was.locked, "新的锁住，原来的没有");
    assert!(new.pixels == was.pixels, "画面一样");
    assert_eq!((new.center, new.scale, new.unlimited), (was.center, 2, true), "中心、比例、不限距离都一样");
}

// vanilla-extra-maps / 复制、锁住探险地图 / 制图台：按住 Shift 点背包里的，也进地图格
#[test]
fn explorer_maps_shift_into_the_map_slot() {
    let mut t = Table::new();
    let one = Stack { tag: t.draw(0), ..stack("plains_village_map", 1) };
    t.g.inv.items[9] = Some(one.clone());
    assert_eq!(t.slot(BACKPACK).as_ref(), Some(&one), "前提：在背包第一格");
    t.click(BACKPACK, 0, QuickMove);
    assert_eq!((t.slot(MAP), t.slot(BACKPACK)), (Some(one), None));
}

// vanilla-extra-cartography / 制图台做什么 / 放着不拿
#[test]
fn looking_at_the_result_makes_no_map() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 1), stack("paper", 1));
    assert_eq!(t.slot(RESULT).map(|s| (s.name(), s.count)), Some(("filled_map", 1)), "前提：结果格里有放大的");
    // 放着几刻
    for _ in 0..5 {
        assert_eq!(t.tick(), 0, "没拿，不响");
    }
    t.click(ADDITIONAL, 0, Pickup);
    assert_eq!(t.g.inv.carried, Some(stack("paper", 1)), "前提：纸拿回来了");
    assert_eq!(t.slot(RESULT), None);
    assert_eq!(t.g.lv.maps.len(), 1, "世界里的地图没有多");
}

// vanilla-extra-cartography / 制图台做什么 / 直接从结果格丢出去
#[test]
fn thrown_results_are_already_new() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 1), stack("glass_pane", 1));
    assert!(t.g.drops.list.is_empty(), "前提：地上没有东西");
    t.click(RESULT, 0, Throw);
    let fell: Vec<Stack> = t.g.drops.list.iter().map(|d| d.stack.clone()).collect();
    assert_eq!(fell, [map(id + 1, 1)], "掉在地上的已经是新编号");
    assert!(t.drawn(id + 1).locked, "锁住的");
    assert_eq!([t.slot(MAP), t.slot(ADDITIONAL)], [const { None }; 2], "各用掉一个");
}

// vanilla-extra-cartography / 制图台做什么 / 按着 Ctrl 丢结果
#[test]
fn ctrl_drop_throws_until_the_inputs_run_out() {
    // 不按 Ctrl 的是对照：只丢一份
    for (ctrl, times, maps, empties) in [(0, 1, 2, Some(stack("map", 1))), (1, 2, 1, None)] {
        let mut t = Table::new();
        let id = t.draw(0);
        t.load(map(id, 3), stack("map", 2));
        assert!(t.g.drops.list.is_empty(), "前提：地上没有东西");
        t.click(RESULT, ctrl, Throw);
        let fell: Vec<Stack> = t.g.drops.list.iter().map(|d| d.stack.clone()).collect();
        assert_eq!(fell, vec![map(id, 2); times], "按键 {ctrl}：每份 2 张，同一编号");
        assert_eq!((t.slot(MAP), t.slot(ADDITIONAL)), (Some(map(id, maps)), empties), "按键 {ctrl}：剩下的原料");
        assert_eq!((t.g.inv.carried.clone(), t.have()), (None, vec![]), "按键 {ctrl}：没有拿到手里");
        assert_eq!(t.g.lv.maps.len(), 1, "按键 {ctrl}：还是那一张图");
    }
}

// vanilla-extra-cartography / 制图台做什么：design.md D2 里从结果格拿走的另外几条路，数字键、副手键、创造模式复制
#[test]
fn every_way_of_taking_makes_the_new_map_at_once() {
    for (button, input) in [(4, Swap), (40, Swap), (2, Copy)] {
        let mut t = Table::mode(if input == Copy { GameMode::Creative } else { GameMode::Survival });
        let id = t.draw(0);
        t.load(map(id, 1), stack("paper", 1));
        t.click(RESULT, button, input);
        let inv = &t.g.inv;
        let got = match (button, input) {
            (_, Copy) => inv.carried.clone(),
            (40, _) => inv.offhand.clone(),
            (k, _) => inv.items[k as usize].clone(),
        };
        assert_eq!(got.map(|s| (s.name(), s.tag)), Some(("filled_map", id + 1)), "{input:?} {button}：已经是新编号");
        assert_eq!(t.drawn(id + 1).scale, 1, "{input:?} {button}");
        let left = if input == Copy { Some(map(id, 1)) } else { None };
        assert_eq!(t.slot(MAP), left, "{input:?} {button}：复制不用掉原料，别的用掉");
    }
}

// vanilla-extra-cartography / 制图台做什么：需求里的"放 `ui.cartography_table.take_result`，同一刻只放一次"
#[test]
fn sounds_once_per_tick() {
    let mut t = Table::new();
    let id = t.draw(0);
    t.load(map(id, 8), stack("map", 8));
    assert_eq!(t.tick(), 0, "前提：放进去不响");
    // 同一刻里拿两次
    for _ in 0..2 {
        t.click(RESULT, 0, Pickup);
    }
    assert_eq!(t.g.inv.carried, Some(map(id, 4)), "前提：拿了两次");
    assert_eq!(t.tick(), 1, "同一刻只响一声");
    assert_eq!(t.tick(), 0, "没再拿");
    t.click(RESULT, 0, Pickup);
    assert_eq!(t.g.inv.carried, Some(map(id, 6)), "前提：又拿了一次");
    assert_eq!(t.tick(), 1, "下一刻再拿再响");
}
