//! 场景测试：酿造（openspec 变更 vanilla-extra-brewing，specs/vanilla-extra-brewing/spec.md）。地狱疣和灵魂沙在 `nether_wart`；
//! 界面、存盘、两个人同时看在 `crates/client/src/scenario_vanilla_extra.rs`。
//!
//! 期望值照规格和 26.3 `BrewingStandBlockEntity`、`BrewingStandMenu`、`Player.turtleHelmetTick`。配方在官方 jar 里，所以要酿东西的
//! 测试都要它，找不到就失败；CPU 重的、直接读 jar 的名字以 `jar_` 开头。

use crate::potions::{effect, filled, hand, holding, item, on_me, stack, state};
use crate::vanilla_extra::{game, setup};
use game::access::edit as edit_world;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, NoHost};
use glam::IVec3;
use modtest::commandhost::CommandGame;
use modtest::sim;
use modtest::{Game, RulesDir};
use serde_json::Value;
use sim::commands::{Commands, packs::Packs};
use sim::item::{Name, Slot, Stack};
use sim::level::{Event, View};
use sim::menu::MenuTypes;
use sim::place::Edits;
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::BTreeMap;
use std::sync::Arc;
use vanilla_extra::brewing::{FUEL, INGREDIENT, Stand};
use world::{AIR, STONE, reg};

/// 酿造台放在这。
const AT: IVec3 = IVec3::new(4, 65, 4);

// ---------------- 辅助 ----------------

fn jar() -> std::path::PathBuf {
    assets::find_jar(None).expect("酿造配方在官方 26.3 jar 里，这组测试要它")
}

pub(crate) fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, s) in l {
        g.world.set(p.into(), s);
    }
    r
}

/// 直接换掉 `p` 的第 `i` 格。
fn put(g: &mut Game, p: IVec3, i: usize, s: Slot) {
    edit(g, |e| {
        e.entity(p).items[i] = s;
        e.inventory_changed(p);
    });
}

fn stand_at(g: &mut Game, p: IVec3, items: &[(usize, Stack)]) {
    edit(g, |e| e.set(p, state("brewing_stand")));
    for (i, s) in items.iter().cloned() {
        put(g, p, i, Some(s));
    }
}

/// [`AT`] 有一个酿造台，里面先放好 `items`。
fn with_stand(items: &[(usize, Stack)]) -> (Game, RulesDir) {
    jar();
    let (mut g, rules) = game();
    stand_at(&mut g, AT, items);
    (g, rules)
}

fn slot(g: &Game, i: usize) -> Slot {
    g.lv.entities[&AT].items[i].clone()
}

fn bottles(g: &Game) -> [Slot; 3] {
    [0, 1, 2].map(|i| slot(g, i))
}

/// 还剩几刻、还剩几次燃料。
fn progress(g: &Game) -> (i32, i32) {
    let s = g.lv.entities[&AT].extra.get::<Stand>().expect("酿造台有自己的数据");
    (s.brew_time, s.fuel)
}

/// 直接给几次燃料。
fn fuel(g: &mut Game, uses: i32) {
    let be = g.lv.entities.get_mut(&AT).expect("有酿造台");
    let s = be.extra.get_mut::<Stand>().expect("酿造台有自己的数据");
    (s.fuel, s.total_fuel) = (uses, 20);
}

fn water() -> Stack {
    filled("potion", "water")
}

fn brew(potion: &str) -> Stack {
    filled("potion", potion)
}

/// 响了几次酿好的声音（`levelEvent(1035)`）。
fn dings(g: &Game) -> usize {
    g.lv.events.iter().filter(|e| matches!(e, Event::LevelEvent { event: 1035, pos, .. } if *pos == AT)).count()
}

// ---------------- 酿造 ----------------

// vanilla-extra-brewing / 酿造 / 从水瓶到夜视
#[test]
fn water_to_night_vision() {
    let (mut g, _rules) = with_stand(&[(0, water()), (1, water()), (2, water()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    // 头一刻：用掉烈焰粉存 20 次，马上用掉一次开始数
    g.tick(1);
    assert_eq!((progress(&g), slot(&g, FUEL)), ((400, 19), None));
    g.tick(399);
    assert_eq!((bottles(&g), dings(&g)), (std::array::from_fn::<_, 3, _>(|_| Some(water())), 0), "还差一刻");
    g.tick(1);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(brew("awkward"))));
    assert_eq!((slot(&g, INGREDIENT), dings(&g)), (None, 1));

    put(&mut g, AT, INGREDIENT, Some(stack("golden_carrot", 1)));
    g.tick(400);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(brew("awkward"))), "开始的那刻不算在 400 里");
    g.tick(1);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(brew("night_vision"))));
    assert_eq!((slot(&g, INGREDIENT), progress(&g), dings(&g)), (None, (0, 18), 2));
}

// vanilla-extra-brewing / 酿造 / 只换对得上的
#[test]
fn only_matching_bottles_change() {
    let (night, glass) = (brew("night_vision"), stack("glass_bottle", 1));
    let (mut g, _rules) = with_stand(&[(0, water()), (1, night.clone()), (2, glass.clone()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    g.tick(401);
    assert_eq!(bottles(&g), [Some(brew("awkward")), Some(night), Some(glass)]);
}

// vanilla-extra-brewing / 酿造 / 半路换材料（26.3：换了的那一刻归零，下一刻重新开始）
#[test]
fn changing_the_ingredient_starts_over() {
    let (mut g, _rules) = with_stand(&[(0, water()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    g.tick(201);
    assert_eq!(progress(&g), (200, 19), "前提：酿到第 200 刻");
    // 水瓶加糖是平凡的药水
    put(&mut g, AT, INGREDIENT, Some(stack("sugar", 1)));
    g.tick(1);
    assert_eq!(progress(&g), (0, 19));
    g.tick(1);
    assert_eq!(progress(&g), (400, 18), "另外用掉一次");
    g.tick(399);
    assert_eq!(slot(&g, 0), Some(water()), "重新数满 400 刻");
    g.tick(1);
    assert_eq!(slot(&g, 0), Some(brew("mundane")));
}

// vanilla-extra-brewing / 酿造 / 半路换材料（只是多放几个同样的不算换）
#[test]
fn adding_more_of_the_same_ingredient_keeps_going() {
    let (mut g, _rules) = with_stand(&[(0, water()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    g.tick(201);
    put(&mut g, AT, INGREDIENT, Some(stack("nether_wart", 5)));
    g.tick(200);
    assert_eq!((slot(&g, 0), slot(&g, INGREDIENT)), (Some(brew("awkward")), Some(stack("nether_wart", 4))));
    assert_eq!(progress(&g), (0, 19));
}

// vanilla-extra-brewing / 酿造（需求正文：没有一个瓶子对得上了就归零，用掉的次数不退）
#[test]
fn taking_every_bottle_stops_it_without_a_refund() {
    let (mut g, _rules) = with_stand(&[(0, water()), (1, water()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    g.tick(201);
    put(&mut g, AT, 0, None);
    g.tick(1);
    assert_eq!(progress(&g), (199, 19), "还有一瓶，接着酿");
    put(&mut g, AT, 1, None);
    g.tick(1);
    assert_eq!(progress(&g), (0, 19));
    g.tick(500);
    assert_eq!((progress(&g), slot(&g, INGREDIENT), dings(&g)), ((0, 19), Some(stack("nether_wart", 1)), 0));
    // 放回去从头来
    put(&mut g, AT, 0, Some(water()));
    g.tick(1);
    assert_eq!(progress(&g), (400, 18));
}

// vanilla-extra-brewing / 酿造 / 半路放瓶子
#[test]
fn a_bottle_added_late_is_brewed_too() {
    let (mut g, _rules) = with_stand(&[(0, water()), (INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 1))]);
    g.tick(301);
    put(&mut g, AT, 2, Some(water()));
    g.tick(100);
    assert_eq!(bottles(&g), [Some(brew("awkward")), None, Some(brew("awkward"))]);
    assert_eq!(progress(&g), (0, 19));
}

// vanilla-extra-brewing / 酿造 / 没有燃料
#[test]
fn nothing_happens_without_fuel() {
    let (mut g, _rules) = with_stand(&[(0, water()), (INGREDIENT, stack("nether_wart", 1))]);
    g.tick(500);
    assert_eq!(g.lv.entities[&AT].items, [Some(water()), None, None, Some(stack("nether_wart", 1)), None]);
    assert_eq!((progress(&g), dings(&g)), ((0, 0), 0));
}

// vanilla-extra-brewing / 酿造（最后一次燃料开始的那一锅照样酿完，下一锅才停）
#[test]
fn the_last_use_of_fuel_finishes_its_brew() {
    let (mut g, _rules) = with_stand(&[(0, water()), (INGREDIENT, stack("nether_wart", 1))]);
    fuel(&mut g, 1);
    g.tick(1);
    assert_eq!(progress(&g), (400, 0));
    g.tick(400);
    assert_eq!(slot(&g, 0), Some(brew("awkward")));
    put(&mut g, AT, INGREDIENT, Some(stack("golden_carrot", 1)));
    g.tick(500);
    assert_eq!((slot(&g, 0), slot(&g, INGREDIENT)), (Some(brew("awkward")), Some(stack("golden_carrot", 1))), "没有燃料了");
}

// vanilla-extra-brewing / 酿造 / 龙息剩下瓶子
#[test]
fn dragon_breath_leaves_its_bottle() {
    let glass = stack("glass_bottle", 1);
    for (breaths, left, dropped) in [(1, glass.clone(), vec![]), (2, stack("dragon_breath", 1), vec![glass])] {
        let (mut g, _rules) = with_stand(&[(0, filled("splash_potion", "night_vision")), (INGREDIENT, stack("dragon_breath", breaths)), (FUEL, stack("blaze_powder", 1))]);
        g.tick(400);
        assert_eq!(g.drops(), [], "前提：还没酿好");
        // 只多走一刻：剩下的那瓶下一刻会不会接着酿和这条无关
        g.tick(1);
        assert_eq!(slot(&g, 0), Some(filled("lingering_potion", "night_vision")));
        assert_eq!(slot(&g, INGREDIENT), Some(left), "{breaths} 瓶龙息");
        assert_eq!(g.drops(), dropped, "{breaths} 瓶龙息");
    }
}

/// 官方 jar 里的全部酿造配方：文件名、json。
fn official() -> Vec<(String, Value)> {
    let pack = modjar::pack::Pack::open(&jar()).unwrap_or_else(|e| panic!("打不开官方 jar：{e}"));
    let list: Vec<(String, Value)> = pack
        .data("recipe", ".json")
        .filter(|(id, _)| id.starts_with("minecraft:brewing/"))
        .map(|(id, file)| (id, serde_json::from_slice(&pack.read(&file).expect("读得出来")).expect("是 json")))
        .collect();
    assert_eq!(list.len(), 279, "官方 jar 里的酿造配方");
    list
}

fn text<'a>(v: &'a Value, at: &str) -> &'a str {
    v.pointer(at).and_then(Value::as_str).unwrap_or_else(|| panic!("配方里没有 {at}：{v}"))
}

/// 配方里写的一瓶。
fn bottle(v: &Value, id: &str, contents: &str) -> Stack {
    let short = |s: &str| s.trim_start_matches("minecraft:").to_string();
    filled(&short(text(v, id)), &short(text(v, contents)))
}

// vanilla-extra-brewing / 酿造 / 配方照官方（同一种材料的三条一锅，几十个酿造台一起酿）
#[test]
fn jar_every_official_recipe_brews() {
    let mut by_reagent: BTreeMap<String, Vec<(String, Stack, Stack)>> = BTreeMap::new();
    for (id, v) in official() {
        let (from, to) = (bottle(&v, "/input/item", "/input/potion_contents/potions"), bottle(&v, "/output/id", "/output/components/minecraft:potion_contents/potion"));
        by_reagent.entry(text(&v, "/reagent/item").to_string()).or_default().push((id, from, to));
    }
    let (mut g, _rules) = game();
    let mut stands = Vec::new();
    for (reagent, list) in &by_reagent {
        for three in list.chunks(3) {
            // 12 × 12 的格子，隔一格放一个
            let n = stands.len() as i32;
            let p = IVec3::new(n % 12 * 2 - 12, 65, n / 12 * 2 - 12);
            let mut items = vec![(INGREDIENT, stack(reagent, 1)), (FUEL, stack("blaze_powder", 1))];
            items.extend(three.iter().enumerate().map(|(i, r)| (i, r.1.clone())));
            stand_at(&mut g, p, &items);
            stands.push((p, three));
        }
    }
    g.tick(401);
    let mut wrong = Vec::new();
    for (p, three) in stands {
        for (i, (id, from, to)) in three.iter().enumerate() {
            let got = g.lv.entities[&p].items[i].clone();
            if got != Some(to.clone()) {
                wrong.push(format!("{id}：放进去 {from:?}，应得到 {to:?}，实际是 {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{} 条不对：\n{}", wrong.len(), wrong.join("\n"));
}

// ---------------- 菜单 ----------------

/// 开着酿造台菜单的一局。
struct Bench {
    g: game::Game,
    w: crate::potions::Flat,
}

const FRONT: IVec3 = IVec3::new(0, 64, 2);

impl Bench {
    fn open(items: &[(usize, Stack)]) -> Self {
        jar();
        let hooks = game().0.hooks;
        let key = MenuTypes::of(&hooks).by_name("minecraft:brewing_stand").expect("酿造台有菜单");
        let (mut g, mut w) = holding(GameMode::Survival, stack("dirt", 1));
        g.inv = Default::default();
        g.lv.set_hooks(hooks);
        edit_world(&mut w, &mut g.lv, |e| {
            e.set(FRONT, state("brewing_stand"));
            for (i, s) in items.iter().cloned() {
                e.entity(FRONT).items[i] = Some(s);
            }
        });
        g.open_menu(Menu::Mod(FRONT, key), state("brewing_stand"), &mut w);
        let mut b = Self { g, w };
        assert_eq!(b.g.menu.slots.len(), 41, "五格加玩家的 36 格");
        b.tick();
        b
    }

    fn tick(&mut self) {
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
    }

    fn click(&mut self, at: SlotRef, input: ContainerInput) {
        let slot_num = self.g.menu.slots.iter().position(|&s| s == at).unwrap_or_else(|| panic!("菜单里应有 {at:?}")) as i16;
        let container_id = self.g.menu.id;
        self.g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input }, &mut self.w);
    }

    fn slot(&self, i: usize) -> Slot {
        self.g.lv.entities[&FRONT].items[i].clone()
    }

    fn done(&self) -> bool {
        self.g.cmd.engine.advancement_done("minecraft:nether/brew_potion").expect("官方的进度读进来了")
    }
}

// vanilla-extra-brewing / 酿造台的菜单 / 各放各的
#[test]
fn each_slot_takes_its_own_things() {
    setup();
    let things = [water(), stack("nether_wart", 1), stack("blaze_powder", 1), stack("dirt", 1)];
    for (i, takes) in [(0, [true, false, false, false]), (1, [true, false, false, false]), (2, [true, false, false, false]), (INGREDIENT, [false, true, true, false]), (FUEL, [false, false, true, false])] {
        for (thing, ok) in things.clone().into_iter().zip(takes) {
            let mut b = Bench::open(&[]);
            b.g.inv.carried = Some(thing.clone());
            b.click(SlotRef::Box(i), ContainerInput::Pickup);
            let want = if ok { (Some(thing.clone()), None) } else { (None, Some(thing.clone())) };
            assert_eq!((b.slot(i), b.g.inv.carried), want, "第 {i} 格放 {}", thing.name());
        }
    }
}

// vanilla-extra-brewing / 酿造台的菜单（需求正文：四种瓶子都收，一格一个）
#[test]
fn bottle_slots_hold_one_of_any_bottle() {
    setup();
    for one in [water(), filled("splash_potion", "water"), filled("lingering_potion", "water"), stack("glass_bottle", 1)] {
        let mut b = Bench::open(&[]);
        b.g.inv.carried = Some(one.clone());
        b.click(SlotRef::Box(1), ContainerInput::Pickup);
        assert_eq!(b.slot(1), Some(one));
    }
    let mut b = Bench::open(&[]);
    b.g.inv.carried = Some(stack("glass_bottle", 5));
    b.click(SlotRef::Box(1), ContainerInput::Pickup);
    assert_eq!((b.slot(1), b.g.inv.carried), (Some(stack("glass_bottle", 1)), Some(stack("glass_bottle", 4))));
}

// vanilla-extra-brewing / 酿造台的菜单 / 烈焰粉先当燃料
#[test]
fn blaze_powder_goes_to_fuel_first() {
    setup();
    let powder = |n| Some(stack("blaze_powder", n));
    // 开着菜单先走了一刻，那一刻点着用掉一个
    let mut b = Bench::open(&[(FUEL, stack("blaze_powder", 61))]);
    assert_eq!(b.slot(FUEL), powder(60), "前提：燃料格有 60 个");
    b.g.inv.items[9] = powder(64);
    b.click(SlotRef::Inv(9), ContainerInput::QuickMove);
    assert_eq!((b.slot(FUEL), b.g.inv.items[9].clone(), b.slot(INGREDIENT)), (powder(64), powder(60), None));
    b.click(SlotRef::Inv(9), ContainerInput::QuickMove);
    assert_eq!((b.slot(FUEL), b.g.inv.items[9].clone(), b.slot(INGREDIENT)), (powder(64), None, powder(60)));
}

// vanilla-extra-brewing / 酿造台的菜单 / 一组玻璃瓶
#[test]
fn a_stack_of_glass_bottles_fills_three_slots() {
    setup();
    let mut b = Bench::open(&[]);
    b.g.inv.items[9] = Some(stack("glass_bottle", 10));
    b.click(SlotRef::Inv(9), ContainerInput::QuickMove);
    assert_eq!([0, 1, 2].map(|i| b.slot(i)), std::array::from_fn::<_, 3, _>(|_| Some(stack("glass_bottle", 1))));
    assert_eq!(b.g.inv.items[9], Some(stack("glass_bottle", 7)));
}

// vanilla-extra-brewing / 酿造台的菜单（需求正文：照 `quickMoveStack`；材料、瓶子进各自的格子，别的在背包和快捷栏之间搬，
// 从酿造台里拿出来的从快捷栏最后一格往前放）
#[test]
fn shift_click_moves_the_vanilla_way() {
    setup();
    for (thing, to) in [(stack("nether_wart", 9), INGREDIENT), (water(), 0)] {
        let mut b = Bench::open(&[]);
        b.g.inv.items[20] = Some(thing.clone());
        b.click(SlotRef::Inv(20), ContainerInput::QuickMove);
        assert_eq!((b.slot(to), b.g.inv.items[20].clone()), (Some(thing.clone()), None), "{}", thing.name());
    }
    let dirt = stack("dirt", 5);
    let mut b = Bench::open(&[]);
    b.g.inv.items[20] = Some(dirt.clone());
    b.click(SlotRef::Inv(20), ContainerInput::QuickMove);
    assert_eq!((b.g.inv.items[0].clone(), b.g.inv.items[20].clone()), (Some(dirt.clone()), None), "背包到快捷栏");
    b.click(SlotRef::Inv(0), ContainerInput::QuickMove);
    assert_eq!((b.g.inv.items[0].clone(), b.g.inv.items[9].clone()), (None, Some(dirt)), "快捷栏到背包");

    let mut b = Bench::open(&[(0, brew("awkward")), (INGREDIENT, stack("sugar", 3))]);
    b.click(SlotRef::Box(0), ContainerInput::QuickMove);
    b.click(SlotRef::Box(INGREDIENT), ContainerInput::QuickMove);
    assert_eq!((b.g.inv.items[8].clone(), b.g.inv.items[7].clone()), (Some(brew("awkward")), Some(stack("sugar", 3))));
    assert_eq!((b.slot(0), b.slot(INGREDIENT)), (None, None));
}

// vanilla-extra-brewing / 酿造台的菜单 / 拿走药水算进度
#[test]
fn jar_taking_a_potion_counts() {
    setup();
    for input in [ContainerInput::Pickup, ContainerInput::QuickMove] {
        for (taken, counts) in [(stack("glass_bottle", 1), false), (brew("night_vision"), true)] {
            let mut b = Bench::open(&[(0, taken.clone())]);
            b.g.cmd.engine = Commands::with_packs(Packs::open(None, None).with_jar(Some(jar())), &b.g.lv.hooks);
            b.tick();
            assert!(!b.done(), "前提：还没完成");
            b.click(SlotRef::Box(0), input);
            assert_eq!(b.slot(0), None, "前提：拿走了");
            b.tick();
            assert_eq!(b.done(), counts, "{input:?} 拿走 {}", taken.name());
        }
    }
}

// ---------------- 样子和红石 ----------------

// vanilla-extra-brewing / 酿造台的样子和红石 / 瓶子看得见
#[test]
fn bottles_show_in_the_block_state() {
    let shows = |g: &Game| ["has_bottle_0", "has_bottle_1", "has_bottle_2"].map(|k| reg().get(g.world.block(AT), k).expect("有这个属性") == "true");
    let (mut g, _rules) = with_stand(&[]);
    g.tick(1);
    assert_eq!(shows(&g), [false; 3]);
    put(&mut g, AT, 0, Some(water()));
    put(&mut g, AT, 2, Some(stack("glass_bottle", 1)));
    g.tick(1);
    assert_eq!(shows(&g), [true, false, true]);
    put(&mut g, AT, 0, None);
    g.tick(1);
    assert_eq!(shows(&g), [false, false, true]);
}

// vanilla-extra-brewing / 酿造台的样子和红石 / 比较器
#[test]
fn comparator_reads_how_full_it_is() {
    let (mut g, _rules) = with_stand(&[]);
    // 存着燃料：不然烈焰粉马上被用掉一个，就不满了
    fuel(&mut g, 20);
    // 比较器和线下面要有东西撑着
    for k in [1, 2] {
        g.world.set(AT + IVec3::X * k - IVec3::Y, STONE);
    }
    edit(&mut g, |e| {
        e.set(AT + IVec3::X, reg().parse("minecraft:comparator[facing=west]").expect("有比较器"));
        e.set(AT + IVec3::X * 2, reg().parse("minecraft:redstone_wire").expect("有红石线"));
    });
    let power = |g: &Game| -> u8 { reg().get(g.world.block(AT + IVec3::X * 2), "power").expect("红石线还在").parse().expect("是数字") };
    g.tick(5);
    assert_eq!(power(&g), 0, "空的");
    put(&mut g, AT, 0, Some(brew("night_vision")));
    g.tick(5);
    assert_eq!(power(&g), 3, "一瓶：1/5 × 14 + 1");
    // 夜视药水加地狱疣酿不出东西，放着不动
    for (i, s) in [(1, brew("night_vision")), (2, brew("night_vision")), (INGREDIENT, stack("nether_wart", 64)), (FUEL, stack("blaze_powder", 64))] {
        put(&mut g, AT, i, Some(s));
    }
    g.tick(5);
    assert_eq!(power(&g), 15, "满的");
}

// vanilla-extra-brewing / 酿造台的样子和红石 / 挖掉；需求正文：起过名字的掉落时带着名字
#[test]
fn jar_breaking_it_drops_everything() {
    let inside = [brew("night_vision"), filled("splash_potion", "strong_healing"), filled("lingering_potion", "awkward"), stack("nether_wart", 7), stack("blaze_powder", 9)];
    let all: Vec<(usize, Stack)> = inside.clone().into_iter().enumerate().collect();
    let (mut g, _rules) = with_stand(&all);
    let name = Name::new("药剂师");
    edit(&mut g, |e| e.entity(AT).title = name.clone());
    g.lv.events.clear();
    assert!(g.dig(AT));
    assert_eq!(g.world.block(AT), AIR);
    let mut drops = g.drops();
    for want in inside {
        let i = drops.iter().position(|s| *s == want).unwrap_or_else(|| panic!("应掉出 {want:?}：{drops:?}"));
        drops.remove(i);
    }
    let [stand] = &drops[..] else { panic!("另外只掉酿造台自己：{drops:?}") };
    assert_eq!((stand.name(), stand.count, stand.title().clone()), ("brewing_stand", 1, name));
}

// ---------------- 漏斗 ----------------

/// 在 `p` 放一个朝 `facing` 的漏斗，前几格是 `items`。
fn hopper(g: &mut Game, p: IVec3, facing: &str, items: &[Stack]) {
    edit(g, |e| {
        e.set(p, reg().parse(&format!("minecraft:hopper[facing={facing},enabled=true]")).expect("有漏斗"));
        for (i, s) in items.iter().enumerate() {
            e.entity(p).items[i] = Some(s.clone());
        }
    });
}

pub(crate) fn held_by(g: &Game, p: IVec3) -> Vec<Stack> {
    g.lv.entities[&p].items.iter().flatten().cloned().collect()
}

// vanilla-extra-brewing / 漏斗和酿造台 / 全自动（下面的漏斗等酿好才放：26.3 从下面抽瓶子不看酿没酿，一开始就放着会把水瓶抽走）
#[test]
fn hoppers_run_the_stand() {
    let (above, side, below) = (AT + IVec3::Y, AT - IVec3::X, AT - IVec3::Y);
    let (mut g, _rules) = with_stand(&[]);
    hopper(&mut g, above, "down", &[stack("nether_wart", 2)]);
    hopper(&mut g, side, "east", &[water(), water(), water(), stack("blaze_powder", 3)]);
    // 漏斗 8 刻一个：三瓶、三份烈焰粉（头一份马上烧掉）
    g.tick(60);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(water())));
    assert_eq!((slot(&g, INGREDIENT), slot(&g, FUEL)), (Some(stack("nether_wart", 2)), Some(stack("blaze_powder", 2))));
    assert_eq!((held_by(&g, above), held_by(&g, side)), (vec![], vec![]));
    g.tick(400);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(brew("awkward"))));
    hopper(&mut g, below, "down", &[]);
    g.tick(40);
    assert_eq!(held_by(&g, below), std::array::from_fn::<_, 3, _>(|_| brew("awkward")));
    // 剩下的那个材料、燃料都没被抽走
    assert_eq!(g.lv.entities[&AT].items, [None, None, None, Some(stack("nether_wart", 1)), Some(stack("blaze_powder", 2))]);
}

// vanilla-extra-brewing / 漏斗和酿造台（需求正文：上面只往材料格放，侧面只往瓶子格和燃料格放）
#[test]
fn hoppers_only_reach_their_own_slots() {
    let (above, side) = (AT + IVec3::Y, AT - IVec3::X);
    let (mut g, _rules) = with_stand(&[]);
    let (top, west) = ([water(), stack("dirt", 1)], [stack("nether_wart", 1), stack("dirt", 1)]);
    hopper(&mut g, above, "down", &top);
    hopper(&mut g, side, "east", &west);
    g.tick(60);
    assert_eq!(g.lv.entities[&AT].items, [const { None }; 5]);
    assert_eq!((held_by(&g, above), held_by(&g, side)), (top.to_vec(), west.to_vec()));
}

// vanilla-extra-brewing / 漏斗和酿造台（需求正文：瓶子格有东西时不放）
#[test]
fn hoppers_do_not_add_to_a_full_stand() {
    let side = AT - IVec3::X;
    let glass = stack("glass_bottle", 1);
    let (mut g, _rules) = with_stand(&[(0, glass.clone()), (1, glass.clone()), (2, glass.clone())]);
    hopper(&mut g, side, "east", &[stack("glass_bottle", 4), water()]);
    g.tick(60);
    assert_eq!(bottles(&g), std::array::from_fn::<_, 3, _>(|_| Some(glass.clone())));
    assert_eq!(held_by(&g, side), [stack("glass_bottle", 4), water()]);
}

// vanilla-extra-brewing / 漏斗和酿造台 / 材料抽不走
#[test]
fn hoppers_pull_only_glass_bottles_from_the_ingredient_slot() {
    let below = AT - IVec3::Y;
    let (mut g, _rules) = with_stand(&[(INGREDIENT, stack("nether_wart", 1)), (FUEL, stack("blaze_powder", 5))]);
    hopper(&mut g, below, "down", &[]);
    g.tick(40);
    assert_eq!((slot(&g, INGREDIENT), held_by(&g, below)), (Some(stack("nether_wart", 1)), vec![]));
    put(&mut g, AT, INGREDIENT, Some(stack("glass_bottle", 1)));
    g.tick(40);
    assert_eq!((slot(&g, INGREDIENT), held_by(&g, below)), (None, vec![stack("glass_bottle", 1)]));
}

/// 合成器朝东对着酿造台的西侧，里面一根烈焰棒，通一次电。燃料格原来有 `had` 个；返回后来有什么、扔出来几个烈焰粉。
fn craft_powder_into(had: u8) -> (Slot, u32) {
    let had = (had > 0).then(|| (FUEL, stack("blaze_powder", had)));
    let (mut g, _rules) = with_stand(had.as_slice());
    // 存着燃料，酿造台自己不去用掉一个
    fuel(&mut g, 20);
    let at = AT - IVec3::X;
    edit(&mut g, |e| {
        e.set(at, reg().parse("minecraft:crafter[orientation=east_up,triggered=false,crafting=false]").expect("有合成器"));
        e.entity(at).items[0] = Some(stack("blaze_rod", 1));
    });
    g.lv.events.clear();
    edit(&mut g, |e| e.set(at + IVec3::Z, state("redstone_block")));
    // 通电以后 4 刻才合成
    g.tick(5);
    assert_eq!(held_by(&g, at), [], "前提：烈焰棒用掉了");
    let out = g.drops();
    assert!(out.iter().all(|s| s.name() == "blaze_powder"), "只扔合成出来的：{out:?}");
    assert_eq!(bottles(&g), [const { None }; 3]);
    assert_eq!(slot(&g, INGREDIENT), None, "从侧面进不了材料格");
    (slot(&g, FUEL), out.iter().map(|s| u32::from(s.count)).sum())
}

// vanilla-extra-brewing / 漏斗和酿造台 / 合成器对着酿造台
#[test]
fn a_crafter_fills_the_fuel_slot() {
    assert_eq!(craft_powder_into(0), (Some(stack("blaze_powder", 2)), 0));
}

// vanilla-extra-brewing / 漏斗和酿造台 / 合成器对着酿造台（26.3 `CrafterBlock.dispenseItem`：放不下的照样扔出来）
#[test]
fn a_crafter_throws_out_what_does_not_fit() {
    let full = Some(stack("blaze_powder", 64));
    assert_eq!(craft_powder_into(63), (full.clone(), 1));
    assert_eq!(craft_powder_into(64), (full, 2));
}

// vanilla-extra-brewing / 漏斗和酿造台（村庄、冰屋里的酿造台是地形带来的，还没人打开过）
#[test]
fn a_stand_from_the_terrain_takes_items_at_once() {
    let (mut g, _rules) = game();
    g.world.set(AT, state("brewing_stand"));
    assert!(!g.lv.entities.contains_key(&AT), "前提：还没有方块实体");
    let n = edit(&mut g, |e| e.handler_insert(AT, Some(sim::place::E), &stack("blaze_powder", 1)));
    assert_eq!((n, slot(&g, FUEL)), (1, Some(stack("blaze_powder", 1))));
    g.tick(1);
    assert_eq!(progress(&g).1, 20, "也开始走每刻了");
}

// vanilla-extra-brewing / 酿造台存档 / 用命令看和改
#[test]
fn data_command_reads_and_writes_the_brewing() {
    setup();
    let mut c = CommandGame::new();
    c.ok("setblock ~ ~ ~ brewing_stand");
    c.ok("data merge block ~ ~ ~ {Fuel:7}");
    let mut want = Stand::default();
    want.fuel = 7;
    assert_eq!(c.host.game.lv.entities[&IVec3::new(0, 64, 0)].extra.get::<Stand>(), Some(&want), "别的键不变");
    for (key, value) in [("Fuel", 7), ("total_fuel", 0), ("BrewTime", 0), ("total_brew_time", 0), ("speed_multiplier", 1)] {
        assert_eq!(c.ok(&format!("data get block ~ ~ ~ {key}")), value, "{key}");
    }
    c.ok("data merge block ~ ~ ~ {Fuel:-3}");
    assert_eq!(c.ok("data get block ~ ~ ~ Fuel"), -3, "负的也照样存");
}

// ---------------- 酿造的材料都有 ----------------

// vanilla-extra-brewing / 酿造的材料都有 / 每种材料都拿得到物品（没有一条被跳过：见 jar_every_official_recipe_brews，条条都酿得出）
#[test]
fn jar_every_ingredient_is_an_item() {
    setup();
    let mut missing: Vec<String> = Vec::new();
    for (_, v) in official() {
        for at in ["/input/item", "/reagent/item", "/output/id"] {
            let id = text(&v, at);
            if reg().item(id).is_none() && !missing.iter().any(|m| m == id) {
                missing.push(id.to_string());
            }
        }
    }
    assert!(missing.is_empty(), "没有这些物品：{missing:?}");
}

// vanilla-extra-brewing / 酿造的材料都有 / 合成材料
#[test]
fn jar_ingredients_are_craftable() {
    jar();
    let _ = game();
    let make = |grid: [&str; 9]| {
        let grid = grid.map(|n| if n.is_empty() { None } else { Some(stack(n, 1)) });
        sim::rules::rules().craft(&grid, 3).map(|s| (s.name(), s.count))
    };
    assert_eq!(make(["", "", "", "", "blaze_rod", "", "", "", ""]), Some(("blaze_powder", 2)));
    // 不看摆在哪
    assert_eq!(make(["spider_eye", "brown_mushroom", "", "sugar", "", "", "", "", ""]), Some(("fermented_spider_eye", 1)));
    assert_eq!(make(["", "", "sugar", "", "spider_eye", "", "brown_mushroom", "", ""]), Some(("fermented_spider_eye", 1)));
    let s = "turtle_scute";
    assert_eq!(make([s, s, s, s, "", s, "", "", ""]), Some(("turtle_helmet", 1)));
    assert_eq!(make([s, s, s, s, s, s, "", "", ""]), None, "要摆成头盔");
}

// vanilla-extra-brewing / 酿造的材料都有（需求正文：数值照 26.3 `Items.java`）
#[test]
fn ingredient_properties() {
    setup();
    // `ArmorMaterials.TURTLE_SCUTE`：11 × 25 耐久、护甲 2
    let helmet = stack("turtle_helmet", 1);
    assert_eq!(helmet.durability(), 275);
    let a = sim::armor::armor(helmet.id).expect("是盔甲");
    assert_eq!((a.slot, a.defense, a.toughness), (3, 2.0, 0.0));
    assert_eq!(sim::rules::rules().fuel(item("blaze_rod")), 2400);
    assert_eq!(sim::rules::rules().remainder(item("dragon_breath")), Some(stack("glass_bottle", 1)));
    // `ContextIntProviders.COMPOSTABLE_MEDIUM`：0.65
    assert_eq!(sim::rules::rules().compost(item("nether_wart")), Some(65));
}

/// 戴着海龟壳的玩家，站在平地上。
fn turtle() -> (game::Game, crate::potions::Flat) {
    let hooks: Arc<_> = game().0.hooks;
    let (mut g, w) = holding(GameMode::Survival, stack("dirt", 1));
    g.lv.set_hooks(hooks);
    g.inv.armor[3] = Some(stack("turtle_helmet", 1));
    assert_eq!(hand(&g).name(), "dirt");
    (g, w)
}

fn step(g: &mut game::Game, w: &mut crate::potions::Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

// vanilla-extra-brewing / 酿造的材料都有 / 戴着海龟壳下水（岸上；没有粒子、有图标）
#[test]
fn turtle_helmet_ashore() {
    let (mut g, mut w) = turtle();
    // 头一刻戴上，之后每刻末尾都是满的
    step(&mut g, &mut w);
    for n in 0..30 {
        step(&mut g, &mut w);
        assert_eq!(on_me(&g, "water_breathing"), Some((200, 0)), "第 {n} 刻");
    }
    let f = g.player.vitals.effect_flags(effect("water_breathing"));
    assert_eq!((f.visible, f.show_icon), (false, true));
}

// vanilla-extra-brewing / 酿造的材料都有 / 戴着海龟壳下水（水里）
#[test]
fn turtle_helmet_under_water() {
    let (mut g, mut w) = turtle();
    for _ in 0..5 {
        step(&mut g, &mut w);
    }
    let water = state("water");
    for (x, y, z) in (-2..=2).flat_map(|x| (64..=68).flat_map(move |y| (-2..=2).map(move |z| (x, y, z)))) {
        w.0.insert([x, y, z], water);
    }
    let full = g.player.vitals.air;
    for k in 1..=200 {
        step(&mut g, &mut w);
        let left = (k < 200).then_some((200 - k, 0));
        assert_eq!((on_me(&g, "water_breathing"), g.player.vitals.air), (left, full), "下水第 {k} 刻");
    }
    assert!(g.player.eye_water, "前提：眼睛一直在水里");
    step(&mut g, &mut w);
    assert_eq!(g.player.vitals.air, full - 1, "走完才开始掉氧气");
}
