//! 场景测试：织布机的规则（openspec 变更 vanilla-extra-loom，specs/vanilla-extra-loom/spec.md）。
//! 右键、点格子、按按钮都走 `game::Game` 收动作的那条路，打开界面走服务端的 `server::action::opened`。界面的样子和滚动在
//! `loom_screen.rs`，和官方 jar 对照的在 `loom_jar.rs`，场景「联机」在 `crates/client/src/scenario_loom.rs`。
//!
//! 期望值来自规格和 26.3 `LoomMenu`。格子编号：0 旗帜，1 染料，2 旗帜图案，3 结果，4 起是背包 27 格，31 起是快捷栏 9 格。

use crate::banners::{Flat, game as world_with_player, stack, use_on};
use game::menu::ContainerInput::{self, Pickup, PickupAll, QuickMove, Throw};
use game::{Action, Game, NoHost, Show};
use glam::IVec3;
use modtest::{RulesDir, sim};
use sim::commands::snbt;
use sim::components;
use sim::item::{Name, Slot, Stack};
use sim::menu::{MenuKey, MenuTypes};
use sim::player::GameMode;
use sim::uses::Menu;
use std::collections::BTreeSet;
use vanilla_extra::banner::{COLORS, Layer, layers, set_layers};
use vanilla_extra::loom::{NO_ITEM_REQUIRED, selectable};
use world::{AIR, BlockId, reg};

/// 织布机在这里，玩家在它的 −Z 那边 2 格。
const AT: IVec3 = IVec3::new(0, 65, 3);
pub const BANNER: i16 = 0;
pub const DYE: i16 = 1;
pub const PATTERN: i16 = 2;
const RESULT: i16 = 3;
/// 背包第一格（`Inventory::items` 的 9）。
const BACKPACK: i16 = 4;
/// 快捷栏第一格（`Inventory::items` 的 0）。
const HOTBAR: i16 = 31;

/// 十种旗帜图案（物品名去掉 `_banner_pattern`）→ 带的那种图案（26.3 `data/minecraft/tags/banner_pattern/pattern_item/`）。
pub const PATTERN_ITEMS: [(&str, &str); 10] = [
    ("field_masoned", "bricks"),
    ("bordure_indented", "curly_border"),
    ("flower", "flower"),
    ("creeper", "creeper"),
    ("skull", "skull"),
    ("mojang", "mojang"),
    ("globe", "globe"),
    ("piglin", "piglin"),
    ("flow", "flow"),
    ("guster", "guster"),
];

/// 不带命名空间的图案名。
pub fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

pub fn layer(pattern: &str, color: &str) -> Layer {
    Layer::new(pattern, color).unwrap_or_else(|| panic!("造不出 {color} 的 {pattern}"))
}

/// `count` 面 `color` 色的旗，带 `n` 层图案，每层都不一样。
pub fn banner(color: &str, n: usize, count: u8) -> Stack {
    let all = [("creeper", "red"), ("border", "black"), ("stripe_top", "lime"), ("cross", "blue"), ("rhombus", "yellow"), ("skull", "pink"), ("gradient", "cyan")];
    let mut s = stack(&format!("{color}_banner"), count);
    if n > 0 {
        set_layers(&mut s, &all[..n].iter().map(|(p, c)| layer(p, c)).collect::<Vec<_>>());
    }
    assert_eq!(layers(&s).len(), n, "前提：带着 {n} 层");
    s
}

/// `s` 出的结果：1 面，最上面多一层，别的都照旧。
pub fn woven(s: &Stack, pattern: &str, color: &str) -> Stack {
    let mut out = Stack { count: 1, ..s.clone() };
    let mut l = layers(s);
    l.push(layer(pattern, color));
    set_layers(&mut out, &l);
    out
}

/// 圆形是基本图案里的第几个。
pub fn circle() -> usize {
    NO_ITEM_REQUIRED.iter().position(|n| short(n) == "circle").expect("基本图案里应有圆形")
}

fn pattern_item(name: &str) -> Stack {
    stack(&format!("{name}_banner_pattern"), 1)
}

/// 有一台织布机的一局。
pub struct Table {
    pub g: Game,
    w: Flat,
    key: MenuKey,
    _rules: RulesDir,
}

impl Table {
    /// 生存模式，打开了界面，物品栏是空的。
    pub fn new() -> Table {
        let (mut g, mut w) = world_with_player(GameMode::Survival);
        // 菜单类型的编号按装的先后排，要和 `setup` 装的一样
        let rules = RulesDir::new();
        let built = modtest::Game::new(&[&modtest::TEST_A, &modtest::TEST_B, &vanilla_extra::MOD], rules.path()).expect("启动成功");
        g.lv.set_hooks(built.hooks.clone());
        g.mobs.set_hooks(built.hooks.clone());
        let key = MenuTypes::of(&built.hooks).by_name("minecraft:loom").expect("应登记了织布机的菜单");
        w.0.insert(AT.to_array(), loom());
        let mut t = Table { g, w, key, _rules: rules };
        t.open();
        t
    }

    /// 右键织布机朝玩家的那一面，走一刻，界面开着。
    #[track_caller]
    fn open(&mut self) {
        use_on(&mut self.g, &mut self.w, AT, -IVec3::Z);
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        let want = Menu::Block(AT, self.key, loom());
        assert_eq!(server::action::opened(&mut self.g, &mut self.w, &round), [(self.g.id, want)], "右键应打开织布机的界面");
        assert_eq!(self.g.menu.menu, Some(want));
        assert_eq!(self.g.menu.slots.len(), 40, "四格加玩家的 36 格");
    }

    fn click(&mut self, slot: i16, button: u8, input: ContainerInput) {
        self.g.act(Action::ContainerClick { container_id: self.g.menu.id, slot_num: slot, button_num: button, input }, &mut self.w);
    }

    fn button(&mut self, button_id: i32) {
        self.g.act(Action::ContainerButtonClick { container_id: self.g.menu.id, button_id }, &mut self.w);
    }

    /// 走一刻，返回这一刻里织布机响了几声；都在织布机那里。
    fn tick(&mut self) -> usize {
        let round = self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        let all = round.shows.iter().filter_map(|s| match s {
            Show::Sound { sound, pos, .. } if sound.ends_with("ui.loom.take_result") => Some(*pos),
            _ => None,
        });
        let at = AT.as_dvec3() + 0.5;
        all.inspect(|p| assert!(p.distance(at) < 1.0, "声音在 {p}，应在织布机那里")).count()
    }

    pub fn slot(&self, slot: i16) -> Slot {
        self.g.menu.get(&self.g.inv, self.g.menu.slots[slot as usize])
    }

    /// 三个原料格。
    fn inputs(&self) -> [Slot; 3] {
        [BANNER, DYE, PATTERN].map(|s| self.slot(s))
    }

    /// 选中了第几种，没选是 -1：发给客户端的那一个字节。
    #[track_caller]
    fn selected(&self) -> i8 {
        let [b] = self.g.menu.payload[..] else { panic!("应正好一个字节，是 {:?}", self.g.menu.payload) };
        b as i8
    }

    /// 鼠标拿着 `s` 左键点 `slot`，返回鼠标上剩的（或者换出来的），鼠标清空。
    pub fn put(&mut self, slot: i16, s: Stack) -> Slot {
        self.g.inv.carried = Some(s);
        self.click(slot, 0, Pickup);
        self.g.inv.carried.take()
    }

    /// 空着手左键点 `slot`，返回拿到的，鼠标清空。
    fn pick(&mut self, slot: i16) -> Slot {
        assert_eq!(self.g.inv.carried, None, "前提：空着手");
        self.click(slot, 0, Pickup);
        self.g.inv.carried.take()
    }

    /// 几个原料格换成这些东西，都放得进。
    #[track_caller]
    fn load(&mut self, items: &[Stack]) {
        self.g.inv.craft = Default::default();
        for (slot, s) in items.iter().enumerate() {
            assert_eq!(self.put(slot as i16, s.clone()), None, "前提：{} 放得进第 {slot} 格", s.name());
            assert_eq!(self.slot(slot as i16).as_ref(), Some(s));
        }
    }

    /// 物品栏 36 格里有几个 `s` 这样的。
    fn count(&self, s: &Stack) -> u32 {
        self.g.inv.items.iter().flatten().filter(|i| Stack { count: s.count, ..(**i).clone() } == *s).map(|i| i.count as u32).sum()
    }

    /// 物品栏 36 格里一共几件东西。
    fn total(&self) -> u32 {
        self.g.inv.items.iter().flatten().map(|i| i.count as u32).sum()
    }
}

fn loom() -> BlockId {
    reg().default_of("loom").expect("应有织布机")
}

// vanilla-extra-loom / 织布机的规则 / 每种图案（基本的 32 种）
#[test]
fn every_basic_pattern() {
    let mut t = Table::new();
    let names: BTreeSet<&str> = NO_ITEM_REQUIRED.iter().map(|n| short(n)).collect();
    assert_eq!(names.len(), 32, "前提：32 种各不相同");
    let white = stack("white_banner", 1);
    t.load(&[white.clone(), stack("red_dye", 1)]);
    assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "没选的时候没有结果");
    for (i, name) in NO_ITEM_REQUIRED.iter().enumerate() {
        t.button(i as i32);
        assert_eq!(t.selected(), i as i8, "选 {name}");
        assert_eq!(t.slot(RESULT), Some(woven(&white, name, "red")), "选 {name}");
    }
    assert_eq!(t.inputs(), [Some(white), Some(stack("red_dye", 1)), None], "只是选，不用掉东西");
}

// vanilla-extra-loom / 织布机的规则 / 每种图案（十种旗帜图案）
#[test]
fn every_pattern_item() {
    let mut t = Table::new();
    let white = stack("white_banner", 1);
    for (item, pattern) in PATTERN_ITEMS {
        t.load(&[white.clone(), stack("red_dye", 1)]);
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "前提：放 {item} 以前没选");
        assert_eq!(t.put(PATTERN, pattern_item(item)), None, "前提：{item} 放得进");
        assert_eq!(t.selected(), 0, "{item}：自动选中");
        assert_eq!(t.slot(RESULT), Some(woven(&white, pattern, "red")), "{item}");
    }
}

// vanilla-extra-loom / 织布机的规则：需求里的"图案格空着时能选 32 种，放着旗帜图案时只有它带的那种"；旗或染料缺一样时没有
#[test]
fn selectable_patterns() {
    let (b, d) = (Some(stack("white_banner", 1)), Some(stack("red_dye", 1)));
    assert_eq!(selectable(&[b.clone(), d.clone(), None]), NO_ITEM_REQUIRED);
    for (item, pattern) in PATTERN_ITEMS {
        let only: Vec<&str> = selectable(&[b.clone(), d.clone(), Some(pattern_item(item))]).iter().map(|n| short(n)).collect();
        assert_eq!(only, [pattern], "{item}");
    }
    for missing in [[None, d.clone(), None], [b, None, None], [None, None, None], [None, d, Some(pattern_item("creeper"))]] {
        assert!(selectable(&missing).is_empty(), "{missing:?}");
    }
}

// vanilla-extra-loom / 织布机的规则：需求里的"旗上原来的图案、名字和别的组件都留着，新的一层在最上面，颜色是染料的"
#[test]
fn keeps_everything_on_the_banner() {
    const LORE: &str = "minecraft:lore";
    let mut home = banner("blue", 2, 3).with_title(Name::new("家"));
    let lore = snbt::parse(r#"["旧"]"#).expect("写法是对的");
    components::apply(&mut home, &[(LORE.to_string(), Some(lore.clone()))].into());
    let mut t = Table::new();
    for color in COLORS {
        t.load(&[home.clone(), stack(&format!("{color}_dye"), 1)]);
        t.button(circle() as i32);
        let out = t.slot(RESULT).unwrap_or_else(|| panic!("{color}：应有结果"));
        assert_eq!((out.name(), out.count, out.title()), ("blue_banner", 1, home.title()),"{color}：还是蓝旗，名字还在");
        assert_eq!(layers(&out), [layer("creeper", "red"), layer("border", "black"), layer("circle", color)], "{color}：新的一层在最上面");
        assert!(components::get(&out, LORE).is_some_and(|l| components::equal(&l, &lore)), "{color}：别的组件还在");
        assert_eq!(t.slot(BANNER), Some(home.clone()), "{color}：放着的旗没有变");
    }
}

// vanilla-extra-loom / 织布机的规则 / 最多 6 层
#[test]
fn six_layers_at_most() {
    let mut t = Table::new();
    let (five, six) = (banner("white", 5, 1), banner("white", 6, 1));
    let red = stack("red_dye", 1);
    let i = circle() as i32;
    t.load(&[five.clone(), red.clone()]);
    t.button(i);
    assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, Some(woven(&five, "circle", "red"))), "5 层的");
    assert_eq!(layers(&t.slot(RESULT).unwrap()).len(), 6);
    // 选着的时候换成 6 层的
    assert_eq!(t.put(BANNER, six), Some(five), "前提：换上了");
    assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "换成 6 层的");

    // 指令给得出 7 层的，一样不行
    for n in [6, 7] {
        t.load(&[banner("white", n, 1), red.clone()]);
        t.button(i);
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "{n} 层的，选圆形");
        assert_eq!(t.pick(RESULT), None, "{n} 层的，拿不到东西");
        assert_eq!(t.put(PATTERN, pattern_item("creeper")), None, "前提：放得进");
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "{n} 层的，放旗帜图案");
    }
}

// vanilla-extra-loom / 织布机的规则 / 拿走
#[test]
fn taking_the_result() {
    let mut t = Table::new();
    let creeper = pattern_item("creeper");
    let (white, red) = (|n| stack("white_banner", n), |n| stack("red_dye", n));
    let out = woven(&white(1), "creeper", "red");
    t.load(&[white(2), red(2), creeper.clone()]);
    assert_eq!((t.selected(), t.slot(RESULT), t.tick()), (0, Some(out.clone()), 0), "前提：有结果，还没响过");

    assert_eq!(t.pick(RESULT).as_ref(), Some(&out));
    assert_eq!(t.inputs(), [Some(white(1)), Some(red(1)), Some(creeper.clone())], "第一次以后");
    assert_eq!((t.selected(), t.slot(RESULT)), (0, Some(out.clone())), "结果还在");
    assert_eq!(t.tick(), 1, "响一声");

    assert_eq!(t.pick(RESULT), Some(out));
    assert_eq!(t.inputs(), [None, None, Some(creeper)], "第二次以后");
    assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "没有选中的，没有结果");
    assert_eq!(t.tick(), 1, "又响一声");
    assert_eq!((t.pick(RESULT), t.tick()), (None, 0), "没有了，点了也不响");
}

// vanilla-extra-loom / 织布机的规则 / 拿走：基本图案的，哪样先用完都不选了，补上也要重新选
#[test]
fn running_out_clears_the_selection() {
    let i = circle();
    for (banners, dyes) in [(3, 2), (2, 3)] {
        let mut t = Table::new();
        t.load(&[stack("white_banner", banners), stack("red_dye", dyes)]);
        t.button(i as i32);
        assert!(t.pick(RESULT).is_some(), "前提：第一份");
        assert_eq!(t.selected(), i as i8, "{banners} 面旗 {dyes} 个染料：都还有，还选着");
        assert!(t.pick(RESULT).is_some(), "前提：第二份");
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "{banners} 面旗 {dyes} 个染料：用完了一样");
        let (slot, s) = if banners > dyes { (DYE, stack("red_dye", 1)) } else { (BANNER, stack("white_banner", 1)) };
        assert_eq!(t.put(slot, s), None, "前提：原来那格是空的");
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "补上以后要重新选");
        t.button(i as i32);
        assert!(t.slot(RESULT).is_some(), "重新选了又有");
    }
}

// vanilla-extra-loom / 织布机的规则 / 拿走：声音同一刻只放一次（26.3 `LoomMenu.lastSoundTime`）
#[test]
fn sounds_once_per_tick() {
    let mut t = Table::new();
    t.load(&[stack("white_banner", 8), stack("red_dye", 8), pattern_item("skull")]);
    assert_eq!(t.tick(), 0, "前提：放进去不响");
    for _ in 0..2 {
        assert!(t.pick(RESULT).is_some());
    }
    assert_eq!(t.slot(DYE).map(|s| s.count), Some(6), "前提：同一刻里拿了两次");
    assert_eq!(t.tick(), 1, "同一刻只响一声");
    assert_eq!(t.tick(), 0, "没再拿");
    assert!(t.pick(RESULT).is_some());
    assert_eq!(t.tick(), 1, "下一刻再拿再响");
}

// vanilla-extra-loom / 织布机的规则 / 拿走：Shift 点一直拿到用完，从结果格丢出去也用掉原料
#[test]
fn other_ways_of_taking() {
    let (white, creeper) = (stack("white_banner", 1), pattern_item("creeper"));
    let out = woven(&white, "creeper", "red");
    let mut t = Table::new();
    t.load(&[stack("white_banner", 3), stack("red_dye", 5), creeper.clone()]);
    t.click(RESULT, 0, QuickMove);
    assert_eq!(t.inputs(), [None, Some(stack("red_dye", 2)), Some(creeper.clone())], "Shift 点");
    // 倒着找空格子（moveItemStackTo(stack, 4, 40, true)），同样的叠在一起
    assert_eq!((t.slot(HOTBAR + 8), t.total()), (Some(Stack { count: 3, ..out.clone() }), 3), "都在快捷栏最后一格");
    assert_eq!((t.selected(), t.tick()), (-1, 1), "一刻里只响一声");

    let mut t = Table::new();
    t.load(&[stack("white_banner", 2), stack("red_dye", 2), creeper.clone()]);
    assert!(t.g.drops.list.is_empty(), "前提：地上没有东西");
    t.click(RESULT, 0, Throw);
    let fell: Vec<&Stack> = t.g.drops.list.iter().map(|d| &d.stack).collect();
    assert_eq!(fell, [&out], "丢出去一面");
    assert_eq!(t.inputs(), [Some(white), Some(stack("red_dye", 1)), Some(creeper)], "丢出去以后");
}

// vanilla-extra-loom / 织布机的规则 / 双击收拢：结果格也算，来回两遍各拿一份（26.3 `doClick` 的 PICKUP_ALL）
#[test]
fn double_click_also_takes_the_result() {
    let creeper = pattern_item("creeper");
    let out = woven(&stack("white_banner", 1), "creeper", "red");
    for (held, taken) in [(1, 2), (14, 2), (15, 1), (16, 0)] {
        let mut t = Table::new();
        t.load(&[stack("white_banner", 4), stack("red_dye", 4), creeper.clone()]);
        t.g.inv.carried = Some(Stack { count: held, ..out.clone() });
        t.click(BACKPACK, 0, PickupAll);
        assert_eq!(t.g.inv.carried, Some(Stack { count: held + taken, ..out.clone() }), "手上原来 {held} 面");
        assert_eq!(t.inputs(), [Some(stack("white_banner", 4 - taken)), Some(stack("red_dye", 4 - taken)), Some(creeper.clone())], "手上原来 {held} 面");
        assert_eq!(t.tick(), (taken > 0) as usize, "手上原来 {held} 面：声音");
    }
}

// vanilla-extra-loom / 织布机的规则 / 双击收拢：双击还有东西的结果格什么也不做
#[test]
fn double_click_on_a_filled_result_does_nothing() {
    let out = woven(&stack("white_banner", 1), "creeper", "red");
    let mut t = Table::new();
    t.load(&[stack("white_banner", 4), stack("red_dye", 4), pattern_item("creeper")]);
    t.g.inv.carried = Some(out.clone());
    t.g.inv.items[9] = Some(Stack { count: 2, ..out.clone() });
    let before = t.inputs();
    t.click(RESULT, 0, PickupAll);
    assert_eq!((t.g.inv.carried.as_ref(), t.slot(BACKPACK), t.inputs()), (Some(&out), Some(Stack { count: 2, ..out.clone() }), before));
}

// vanilla-extra-loom / 织布机的规则 / 选中的跟着走
#[test]
fn selection_follows_the_pattern() {
    let mut t = Table::new();
    let (white, red, blue) = (stack("white_banner", 1), stack("red_dye", 1), stack("blue_dye", 1));
    let i = circle();
    assert_ne!(i, 0, "前提：圆形不是第一个，和自动选中的分得开");
    t.load(&[white.clone(), red.clone()]);
    t.button(i as i32);
    assert_eq!(t.slot(RESULT), Some(woven(&white, "circle", "red")), "前提：选了圆形");

    assert_eq!(t.put(DYE, blue), Some(red), "前提：换上了蓝的");
    assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, Some(woven(&white, "circle", "blue"))), "换染料");
    // 换一面旗也一样
    let black = stack("black_banner", 1);
    assert_eq!(t.put(BANNER, black.clone()), Some(white), "前提：换上了黑的");
    assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, Some(woven(&black, "circle", "blue"))), "换旗");

    let creeper = pattern_item("creeper");
    assert_eq!(t.put(PATTERN, creeper.clone()), None, "前提：放得进");
    assert_eq!((t.selected(), t.slot(RESULT)), (0, Some(woven(&black, "creeper", "blue"))), "放进苦力怕");
    assert_eq!(t.pick(PATTERN), Some(creeper), "前提：拿走了");
    assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "拿走以后不选");
}

// vanilla-extra-loom / 织布机的规则 / 什么能放
#[test]
fn what_the_slots_accept() {
    let mut t = Table::new();
    let mut cases = vec![(pattern_item("creeper"), PATTERN), (stack("stone", 1), -1), (stack("white_wool", 1), -1)];
    for color in COLORS {
        cases.push((stack(&format!("{color}_banner"), 1), BANNER));
        cases.push((stack(&format!("{color}_dye"), 1), DYE));
    }
    cases.extend(PATTERN_ITEMS.map(|(item, _)| (pattern_item(item), PATTERN)));
    for (s, own) in cases {
        for slot in [BANNER, DYE, PATTERN, RESULT] {
            let left = t.put(slot, s.clone());
            let want = if slot == own { (Some(&s), None) } else { (None, Some(&s)) };
            assert_eq!((t.slot(slot).as_ref(), left.as_ref()), want, "往第 {slot} 格放 {}", s.name());
            t.g.inv.craft = Default::default();
        }
    }
}

// vanilla-extra-loom / 织布机的规则 / 什么能放（Shift 点）
#[test]
fn shift_clicks() {
    let mut t = Table::new();
    let (flag, dye, pattern, stone) = (stack("white_banner", 2), stack("red_dye", 5), pattern_item("creeper"), stack("stone", 7));
    t.g.inv.items[9..13].clone_from_slice(&[Some(flag.clone()), Some(dye.clone()), Some(pattern.clone()), Some(stone.clone())]);
    for (k, s) in [&flag, &dye, &pattern].into_iter().enumerate() {
        let from = BACKPACK + k as i16;
        t.click(from, 0, QuickMove);
        assert_eq!((t.slot(k as i16).as_ref(), t.slot(from)), (Some(s), None), "{} 进自己的格子", s.name());
    }
    t.click(BACKPACK + 3, 0, QuickMove);
    assert_eq!((t.slot(HOTBAR), t.slot(BACKPACK + 3)), (Some(stone.clone()), None), "石头从背包到快捷栏");
    t.click(HOTBAR, 0, QuickMove);
    assert_eq!((t.slot(BACKPACK), t.slot(HOTBAR)), (Some(stone), None), "石头从快捷栏到背包");
    assert_eq!(t.inputs(), [Some(flag.clone()), Some(dye.clone()), Some(pattern.clone())], "石头不进原料格");

    // 从原料格往回：从背包第一格起找空的（moveItemStackTo(stack, 4, 40, false)）
    for (k, s) in [&flag, &dye, &pattern].into_iter().enumerate() {
        let to = BACKPACK + 1 + k as i16;
        t.click(k as i16, 0, QuickMove);
        assert_eq!((t.slot(k as i16), t.slot(to).as_ref()), (None, Some(s)), "{} 回到背包", s.name());
    }

    // 从快捷栏点也进原料格
    t.g.inv.items = [const { None }; 36];
    t.g.inv.items[0] = Some(dye.clone());
    t.click(HOTBAR, 0, QuickMove);
    assert_eq!((t.slot(DYE), t.total()), (Some(dye), 0), "快捷栏里的染料");
}

// vanilla-extra-loom / 织布机的规则 / 什么能放（Shift 点）：自己的格子占着时不动，不在背包和快捷栏之间挪
// （26.3 `LoomMenu.quickMoveStack` 放不进就返回）
#[test]
fn shift_click_stays_when_the_slot_is_taken() {
    let mut t = Table::new();
    let (inside, more) = (
        [stack("white_banner", 1), stack("red_dye", 1), pattern_item("creeper")],
        [stack("black_banner", 1), stack("blue_dye", 1), pattern_item("skull")],
    );
    t.load(&inside);
    t.g.inv.items[9..12].clone_from_slice(&more.clone().map(Some));
    for (k, s) in more.iter().enumerate() {
        let from = BACKPACK + k as i16;
        t.click(from, 0, QuickMove);
        assert_eq!(t.slot(from).as_ref(), Some(s), "{} 留在原处", s.name());
    }
    assert_eq!(t.inputs(), inside.map(Some), "原料格没有变");
    assert_eq!(t.total(), 3, "物品栏里还是三样");
}

// vanilla-extra-loom / 织布机的规则 / 乱发的按钮
#[test]
fn hostile_buttons() {
    const BAD: [i32; 6] = [-1, 32, 256, 255, i32::MIN, i32::MAX];
    let mut t = Table::new();
    let white = stack("white_banner", 1);
    let i = circle();
    // 什么也没放
    for id in BAD.into_iter().chain([0]) {
        t.button(id);
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "空的，按钮 {id}");
    }
    t.load(&[white.clone(), stack("red_dye", 1)]);
    for id in BAD {
        t.button(id);
        assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "没选的时候，按钮 {id}");
    }
    t.button(i as i32);
    let out = Some(woven(&white, "circle", "red"));
    assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, out.clone()), "前提：选了圆形");
    for id in BAD {
        t.button(id);
        assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, out.clone()), "选着圆形，按钮 {id}");
        t.tick();
        assert_eq!((t.selected(), t.slot(RESULT)), (i as i8, out.clone()), "过一刻，按钮 {id}");
    }
    // 只有一种可选时，第 1 个就已经不在清单里了
    assert_eq!(t.put(PATTERN, pattern_item("creeper")), None, "前提：放得进");
    for id in BAD.into_iter().chain([1, i as i32]) {
        t.button(id);
        assert_eq!((t.selected(), t.slot(RESULT)), (0, Some(woven(&white, "creeper", "red"))), "放着苦力怕，按钮 {id}");
    }
}

// vanilla-extra-loom / 织布机的规则 / 关上
#[test]
fn closing_or_breaking_gives_everything_back() {
    let things = [banner("white", 2, 3), stack("red_dye", 5), pattern_item("creeper")];
    for dug in [false, true] {
        let what = if dug { "挖掉" } else { "关上" };
        let mut t = Table::new();
        t.load(&things);
        assert!(t.slot(RESULT).is_some(), "前提：结果格里有东西");
        assert_eq!(t.total(), 0, "前提：物品栏是空的");
        if dug {
            t.w.0.insert(AT.to_array(), AIR);
            // 下一刻就发现织布机没了
            t.tick();
        } else {
            t.g.act(Action::ContainerClose { container_id: t.g.menu.id }, &mut t.w);
        }
        assert_eq!(t.g.menu.menu, None, "{what}：界面关了");
        for s in &things {
            assert_eq!(t.count(s), s.count as u32, "{what}：{} 都回来了", s.name());
        }
        assert_eq!(t.total(), 3 + 5 + 1, "{what}：没有多出来的，结果没有给");
        assert!(t.g.inv.craft.iter().all(|s| s.is_none()), "{what}：原料格里不应还有一份");
        assert!(t.g.inv.carried.is_none() && t.g.drops.list.is_empty(), "{what}：放得下，不应掉出来");
    }
}

// vanilla-extra-loom / 织布机的规则 / 关上：选中的不留到下一次（26.3 每次打开是新的 `LoomMenu`）
#[test]
fn reopening_starts_unselected() {
    let mut t = Table::new();
    let things = [stack("white_banner", 1), stack("red_dye", 1)];
    t.load(&things);
    t.button(circle() as i32);
    assert!(t.slot(RESULT).is_some(), "前提：选着圆形");
    t.g.act(Action::ContainerClose { container_id: t.g.menu.id }, &mut t.w);
    t.g.inv.items = [const { None }; 36];
    t.open();
    t.load(&things);
    assert_eq!((t.selected(), t.slot(RESULT)), (-1, None), "再打开要重新选");
}
