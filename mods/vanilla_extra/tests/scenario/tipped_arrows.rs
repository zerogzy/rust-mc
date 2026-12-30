//! 场景测试：药箭（openspec 变更 vanilla-extra-tipped-arrows，specs/tipped-arrows/spec.md）。这里是合成；数据包和模组 jar 里的
//! 这一类配方在 `crates/sim/tests/integration_mods/item_tags.rs`。
//!
//! 期望值照规格和 26.3 `ImbueRecipe`：九格都有东西，中间一格是 `source`，其余八格是 `material`，产出只从中间那格拷药水内容。
//! 配方在官方 jar 里（`data/minecraft/recipe/tipped_arrow.json`），找不到就失败。

use crate::brewing::{edit, held_by};
use crate::potions::{Flat, POTIONS, filled, give, holding, inst, item, potion, stack, state};
use crate::vanilla_extra::game;
use game::access::edit as edit_world;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, NoHost};
use glam::IVec3;
use modtest::sim;
use sim::alchemy::PotionContents;
use sim::item::{Slot, Stack, title_id};
use sim::player::GameMode;
use sim::rules::rules;
use sim::uses::Menu;
use world::reg;

/// 正中间那一格。
const CENTRE: usize = 4;

// ---------------- 辅助 ----------------

fn jar() {
    assets::find_jar(None).expect("药箭的配方在官方 26.3 jar 里，这组测试要它");
}

fn arrow(n: u8) -> Slot {
    Some(stack("arrow", n))
}

fn lingering(name: &str) -> Slot {
    Some(filled("lingering_potion", name))
}

/// 八支装着这种药水的药箭。
fn eight(name: &str) -> Slot {
    Some(potion(name).stack(item("tipped_arrow"), 8))
}

/// 中间放 `centre`，周围八格都放 `around`。
fn ring(centre: Slot, around: Slot) -> [Slot; 9] {
    let mut grid = [around; 9];
    grid[CENTRE] = centre;
    grid
}

/// 换掉第 `i` 格。
fn with(mut grid: [Slot; 9], i: usize, s: Slot) -> [Slot; 9] {
    grid[i] = s;
    grid
}

fn around() -> impl Iterator<Item = usize> {
    (0..9).filter(|&i| i != CENTRE)
}

/// 工作台里这样摆合成出什么。格子要先摆好（摆的时候装好了模组），这里才看规则表。
fn craft(grid: [Slot; 9]) -> Slot {
    jar();
    rules().craft(&grid, 3)
}

/// 前提：好的摆法合得出来，这样"没有产出"才说明问题。
fn assert_recipe_is_there() {
    assert_eq!(craft(ring(lingering("swiftness"), arrow(1))), eight("swiftness"), "前提：配方读进来了");
}

/// 开着工作台的一局。
struct Table {
    g: game::Game,
    w: Flat,
}

const FRONT: IVec3 = IVec3::new(0, 64, 2);

impl Table {
    fn open() -> Self {
        jar();
        let hooks = game().0.hooks;
        let (mut g, mut w) = holding(GameMode::Survival, stack("dirt", 1));
        g.inv = Default::default();
        g.lv.set_hooks(hooks);
        edit_world(&mut w, &mut g.lv, |e| e.set(FRONT, state("crafting_table")));
        g.open_menu(Menu::Craft(FRONT), state("crafting_table"), &mut w);
        let mut t = Self { g, w };
        t.tick();
        t
    }

    fn tick(&mut self) {
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
    }

    fn click(&mut self, at: SlotRef, input: ContainerInput) {
        let slot_num = self.g.menu.slots.iter().position(|&s| s == at).unwrap_or_else(|| panic!("菜单里应有 {at:?}")) as i16;
        let container_id = self.g.menu.id;
        self.g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input }, &mut self.w);
    }

    /// 一格一格拿在鼠标上放进去。
    fn lay(&mut self, grid: [Slot; 9]) {
        for (i, s) in grid.into_iter().enumerate() {
            self.g.inv.carried = s;
            self.click(SlotRef::Craft(i), ContainerInput::Pickup);
            assert_eq!(self.g.inv.carried, None, "前提：第 {i} 格整叠放得下");
        }
        assert_eq!(self.g.inv.craft, grid, "前提：九格摆好了");
    }

    /// 物品栏里的东西。
    fn bag(&self) -> Vec<Stack> {
        self.g.inv.items.iter().flatten().copied().collect()
    }
}

// ---------------- 合成 ----------------

// tipped-arrows / 合成药箭 / 迅捷之箭
#[test]
fn eight_arrows_around_a_lingering_potion() {
    let grid = ring(lingering("swiftness"), arrow(1));
    assert_eq!(craft(grid), eight("swiftness"));
    assert_eq!(rules().craft_all(&grid, 3), [eight("swiftness").expect("有八支")], "只有这一种产出");
}

// tipped-arrows / 合成药箭 / 迅捷之箭（在工作台里取出来）
#[test]
fn taking_the_arrows_uses_one_of_each() {
    let mut t = Table::open();
    t.lay(ring(lingering("swiftness"), arrow(2)));
    t.click(SlotRef::Result, ContainerInput::Pickup);
    assert_eq!(t.g.inv.carried, eight("swiftness"));
    // 滞留药水没有合成后剩下的东西，中间就空了
    assert_eq!(t.g.inv.craft, ring(None, arrow(1)), "九格各少一个");
    t.click(SlotRef::Result, ContainerInput::Pickup);
    assert_eq!(t.g.inv.carried, eight("swiftness"), "没有药水了，再点拿不到");
    assert_eq!(t.g.inv.craft, ring(None, arrow(1)));
    assert_eq!(t.bag(), [], "只到鼠标上");
}

// tipped-arrows / 合成药箭 / 迅捷之箭（按住 Shift 点：一直做到材料用完）
#[test]
fn shift_click_repeats_until_the_potions_run_out() {
    // 滞留药水平时一格只放一瓶，改过 `max_stack_size` 才叠得起来
    let three = give(r#"lingering_potion[potion_contents="swiftness",max_stack_size=16] 3"#);
    assert_eq!(three.count, 3, "前提：三瓶叠在一起");
    for (bottles, batches) in [(lingering("swiftness"), 1), (Some(three), 3)] {
        let mut t = Table::open();
        t.lay(ring(bottles, arrow(5)));
        t.click(SlotRef::Result, ContainerInput::QuickMove);
        assert_eq!(t.g.inv.craft, ring(None, arrow(5 - batches)), "做了 {batches} 次");
        let bag = t.bag();
        let want = eight("swiftness").expect("有八支");
        // 瓶子自己的 `max_stack_size` 不跟到箭上
        assert!(bag.iter().all(|s| s.same(&want)), "都是迅捷之箭：{bag:?}");
        assert_eq!(bag.iter().map(|s| s.count).sum::<u8>(), 8 * batches);
        assert_eq!(t.g.inv.carried, None);
    }
}

// tipped-arrows / 合成药箭 / 迅捷之箭（每一种药水都行）
#[test]
fn every_potion_carries_over() {
    for (id, _, effects) in POTIONS {
        let out = craft(ring(lingering(id), arrow(1))).unwrap_or_else(|| panic!("{id} 应合成得出"));
        assert_eq!(Some(out), eight(id), "{id}");
        let c = PotionContents::of(&out).unwrap_or_else(|| panic!("{id} 的箭应有药水内容"));
        assert_eq!(c.potion, Some(potion(id)));
        let want: Vec<_> = effects.iter().map(|&(name, ticks, amp)| inst(name, ticks, amp)).collect();
        assert_eq!(c.all_effects().collect::<Vec<_>>(), want, "{id} 的效果不打折地记在箭上");
    }
}

// tipped-arrows / 合成药箭 / 迅捷之箭（没有药水内容的滞留药水也是滞留药水：`ImbueRecipe.matches` 只看物品）
#[test]
fn an_empty_lingering_potion_makes_plain_tipped_arrows() {
    assert_eq!(craft(ring(Some(stack("lingering_potion", 1)), arrow(1))), Some(stack("tipped_arrow", 8)));
}

// tipped-arrows / 合成药箭 / 自定义的药水
#[test]
fn custom_contents_carry_over() {
    let both = PotionContents {
        potion: Some(potion("swiftness")),
        custom_color: Some(0x12_3456),
        custom_effects: vec![inst("poison", 200, 1), inst("glowing", 77, 0).visible(false)],
        custom_name: Some("rmc_test".to_string()),
    };
    // 没有底子的药水，只有自己加的
    let only_custom = PotionContents { potion: None, ..both.clone() };
    for want in [both, only_custom] {
        let mut bottle = stack("lingering_potion", 1);
        want.put(&mut bottle);
        let out = craft(ring(Some(bottle), arrow(1))).expect("合成得出");
        assert_eq!((out.name(), out.count), ("tipped_arrow", 8));
        let got = PotionContents::of(&out).expect("箭有药水内容");
        assert_eq!(got, &want);
        assert_eq!(got.color(), 0x12_3456);
        assert_eq!(got.all_effects().collect::<Vec<_>>(), want.all_effects().collect::<Vec<_>>());
    }
}

// tipped-arrows / 合成药箭 / 自定义的药水（`ImbueRecipe.assemble` 只拷药水内容，铁砧起的名字不跟过去；改过名字的箭也还是箭）
#[test]
fn anvil_names_stay_behind() {
    let bottle = Stack { title: title_id("rmc-test-瓶"), ..filled("lingering_potion", "swiftness") };
    let named = Stack { title: title_id("rmc-test-箭"), ..stack("arrow", 1) };
    assert_eq!(craft(ring(Some(bottle), Some(named))), eight("swiftness"));
}

// tipped-arrows / 合成药箭 / 摆错了（中间不是滞留药水）
#[test]
fn wrong_centre_makes_nothing() {
    assert_recipe_is_there();
    let wrong = [Some(filled("splash_potion", "swiftness")), Some(filled("potion", "swiftness")), arrow(1), eight("swiftness").and_then(|s| s.with(1)), None];
    for centre in wrong {
        assert_eq!(craft(ring(centre, arrow(1))), None, "中间是 {:?}", centre.map(|s| s.name()));
    }
}

// tipped-arrows / 合成药箭 / 摆错了（滞留药水不在正中间）
#[test]
fn a_potion_off_centre_makes_nothing() {
    assert_recipe_is_there();
    for i in around() {
        assert_eq!(craft(with([arrow(1); 9], i, lingering("swiftness"))), None, "滞留药水在第 {i} 格");
    }
}

// tipped-arrows / 合成药箭 / 摆错了（少一支箭，或者有一格不是箭）
#[test]
fn a_broken_ring_makes_nothing() {
    assert_recipe_is_there();
    let good = ring(lingering("swiftness"), arrow(1));
    let wrong = [None, Some(stack("stick", 1)), lingering("swiftness"), eight("swiftness").and_then(|s| s.with(1)), Some(stack("tipped_arrow", 1))];
    for i in around() {
        for s in wrong {
            assert_eq!(craft(with(good, i, s)), None, "第 {i} 格是 {:?}", s.map(|s| s.name()));
        }
    }
    assert_eq!(craft(ring(lingering("swiftness"), None)), None, "只有药水");
}

// tipped-arrows / 合成药箭 / 迅捷之箭（合成器）
#[test]
fn a_crafter_makes_them_too() {
    jar();
    let (mut g, _rules) = game();
    let at = IVec3::new(4, 65, 4);
    edit(&mut g, |e| {
        e.set(at, reg().parse("minecraft:crafter[orientation=east_up,triggered=false,crafting=false]").expect("有合成器"));
        for (i, s) in ring(lingering("swiftness"), arrow(2)).into_iter().enumerate() {
            e.entity(at).items[i] = s;
        }
    });
    g.lv.events.clear();
    edit(&mut g, |e| e.set(at + IVec3::Z, state("redstone_block")));
    // 通电以后 4 刻才合成
    g.tick(5);
    assert_eq!(held_by(&g, at), [stack("arrow", 1); 8], "九格各少一个");
    let out = g.drops();
    let want = eight("swiftness").expect("有八支");
    assert!(out.iter().all(|s| s.same(&want)), "只扔迅捷之箭：{out:?}");
    assert_eq!(out.iter().map(|s| s.count).sum::<u8>(), 8);
}
