//! 场景测试：药箭（openspec 变更 vanilla-extra-tipped-arrows，specs/tipped-arrows/spec.md）：合成、射中、扎久了失效、发射器。
//! 模组 jar 里的 `crafting_imbue` 配方在 `crates/sim/tests/integration_mods/item_tags.rs`；弓挑哪支箭、捡回来在 `player_bow`；
//! 粒子和别人看得到在 `crates/client/src/scenario_vanilla_extra.rs`。
//!
//! 期望值照规格和 26.3 `ImbueRecipe`（九格都有东西，中间一格是 `source`，其余八格是 `material`，产出只从中间那格拷药水内容）、
//! `Arrow`、`AbstractArrow`、`ProjectileDispenseBehavior`、`DamageSource`。
//! 配方在官方 jar 里（`data/minecraft/recipe/tipped_arrow.json`），找不到就失败。

use crate::brewing::{edit, held_by};
use crate::potions::{Flat, POTIONS, filled, give, holding, inst, item, on_me, potion, stack, state};
use crate::thrown_potions::{field, heard, join_as, on_mob, tick};
use crate::vanilla_extra::{self, finalized, game, scene};
use game::access::edit as edit_world;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, NoHost, PlayerAct, Pointed, Show};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::alchemy::PotionContents;
use sim::attribute::Attribute;
use sim::commands::Me;
use sim::gamerules::{Difficulty, Rule};
use sim::item::{Name, Slot, Stack};
use sim::mob::{Arrow, Kind, Pickup, Shot, flag};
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
    let mut grid = std::array::from_fn(|_| around.clone());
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
        for (i, s) in grid.iter().cloned().enumerate() {
            self.g.inv.carried = s;
            self.click(SlotRef::Craft(i), ContainerInput::Pickup);
            assert_eq!(self.g.inv.carried, None, "前提：第 {i} 格整叠放得下");
        }
        assert_eq!(self.g.inv.craft, grid, "前提：九格摆好了");
    }

    /// 物品栏里的东西。
    fn bag(&self) -> Vec<Stack> {
        self.g.inv.items.iter().flatten().cloned().collect()
    }
}

// ---------------- 合成 ----------------

// tipped-arrows / 合成药箭 / 迅捷之箭
#[test]
fn eight_arrows_around_a_lingering_potion() {
    let grid = ring(lingering("swiftness"), arrow(1));
    assert_eq!(craft(grid.clone()), eight("swiftness"));
    let all = sim::enchantment::Enchantments::default();
    assert_eq!(rules().craft_all(&grid, 3, &all), [eight("swiftness").expect("有八支")], "只有这一种产出");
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
        assert_eq!(Some(&out), eight(id).as_ref(), "{id}");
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
    let bottle = filled("lingering_potion", "swiftness").with_title(Name::new("rmc-test-瓶"));
    let named = stack("arrow", 1).with_title(Name::new("rmc-test-箭"));
    assert_eq!(craft(ring(Some(bottle), Some(named))), eight("swiftness"));
}

// tipped-arrows / 合成药箭 / 摆错了（中间不是滞留药水）
#[test]
fn wrong_centre_makes_nothing() {
    assert_recipe_is_there();
    let wrong = [Some(filled("splash_potion", "swiftness")), Some(filled("potion", "swiftness")), arrow(1), eight("swiftness").and_then(|s| s.with(1)), None];
    for centre in wrong {
        assert_eq!(craft(ring(centre.clone(), arrow(1))), None, "中间是 {:?}", centre.map(|s| s.name()));
    }
}

// tipped-arrows / 合成药箭 / 摆错了（滞留药水不在正中间）
#[test]
fn a_potion_off_centre_makes_nothing() {
    assert_recipe_is_there();
    for i in around() {
        assert_eq!(craft(with(std::array::from_fn(|_| arrow(1)), i, lingering("swiftness"))), None, "滞留药水在第 {i} 格");
    }
}

// tipped-arrows / 合成药箭 / 摆错了（少一支箭，或者有一格不是箭）
#[test]
fn a_broken_ring_makes_nothing() {
    assert_recipe_is_there();
    let good = ring(lingering("swiftness"), arrow(1));
    let wrong = [None, Some(stack("stick", 1)), lingering("swiftness"), eight("swiftness").and_then(|s| s.with(1)), Some(stack("tipped_arrow", 1))];
    for i in around() {
        for s in &wrong {
            assert_eq!(craft(with(good.clone(), i, s.clone())), None, "第 {i} 格是 {:?}", s.as_ref().map(|s| s.name()));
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
    let want = stack("arrow", 1);
    assert_eq!(held_by(&g, at), std::array::from_fn::<_, 8, _>(|_| want.clone()), "九格各少一个");
    let out = g.drops();
    let want = eight("swiftness").expect("有八支");
    assert!(out.iter().all(|s| s.same(&want)), "只扔迅捷之箭：{out:?}");
    assert_eq!(out.iter().map(|s| s.count).sum::<u8>(), 8);
}

// ---------------- 射中 ----------------

/// `MobEffects.POISON`、`SLOWNESS` 的颜色；算出来的是不透明的，最高 8 位是 FF（`PotionContents.getColorOptional`）。
const POISON: i32 = 0xFF87_A363_u32 as i32;
const SLOWNESS: i32 = 0xFF8B_AFE0_u32 as i32;
/// 靶子站的地方，甲在 (0.5, 64, 0.5) 朝它看。
const TARGET: DVec3 = DVec3::new(0.5, 64.0, 3.5);
/// 这么快的箭打中时伤害正好是 2，见 [`hit`] 返回的。
const SOFT: f64 = 0.8;

/// 一支装着这种药水的药箭。
fn tipped(name: &str) -> Stack {
    filled("tipped_arrow", name)
}

/// 一支只有自己加的效果的药箭。
fn custom(effects: Vec<sim::effect::MobEffectInstance>) -> Stack {
    let mut s = stack("tipped_arrow", 1);
    PotionContents { custom_effects: effects, ..Default::default() }.put(&mut s);
    s
}

fn shots(g: &game::Game) -> Vec<Shot> {
    g.mobs.shots.iter().filter(|s| s.arrow.is_some()).cloned().collect()
}

/// 甲不偏不倚地射出一支，不暴击。
fn loose(g: &mut game::Game, s: Stack, speed: f64) {
    (g.player.y_rot, g.player.x_rot) = (0.0, 10.0);
    let id = g.mobs.shoot_arrow_by_player(g.id, &g.player, s.id, speed, 0.0, false, Pickup::Allowed);
    g.mobs.set_pickup_item(id, s);
}

/// 牛是底层自带的，不在按全名登记的那些里。
fn kind(name: &str) -> Kind {
    if name == "cow" { Kind::Cow } else { vanilla_extra::kind(name) }
}

/// 一只走不动的，站在 [`TARGET`]。
fn target(g: &mut game::Game, name: &str) -> u32 {
    let id = g.mobs.spawn(kind(name), TARGET, false, false);
    g.mobs.get_mut(id).unwrap().set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    id
}

/// 站回原处走一刻，免得被打退了、自己走开了。
fn step(g: &mut game::Game, w: &mut Flat, id: u32) {
    let m = g.mobs.get_mut(id).expect("靶子还在");
    (m.pos, m.vel, m.on_ground) = (TARGET, DVec3::ZERO, true);
    tick(g, w);
}

/// 射一支，飞到打中为止。返回没算护甲的伤害（`AbstractArrow.onHitEntity`：ceil(速度 × 2)）。
#[track_caller]
fn hit(g: &mut game::Game, w: &mut Flat, id: u32, s: Stack, speed: f64) -> f32 {
    loose(g, s, speed);
    for _ in 0..20 {
        let [s] = &shots(g)[..] else { panic!("前提：只飞着一支") };
        step(g, w, id);
        if shots(g).is_empty() {
            return (s.vel.length() as f32 as f64 * 2.0).ceil() as f32;
        }
    }
    panic!("20 刻没打中：{:?}", shots(g));
}

/// 掉了多少血。牛满血 10 点，僵尸 20 点。
fn lost(g: &game::Game, id: u32) -> f32 {
    let m = g.mobs.get(id).expect("靶子还在");
    let full = if m.kind == kind("cow") { 10.0 } else { 20.0 };
    full - m.health
}

/// 僵尸有 2 点护甲：这么多箭伤真的掉多少（`CombatRules.getDamageAfterAbsorb`）。
fn through_zombie(raw: f32) -> f32 {
    raw * (1.0 - (2.0 - raw / 2.0).max(2.0 * 0.2) / 25.0)
}

#[track_caller]
fn near(got: f32, want: f32) {
    assert!((got - want).abs() < 1e-3, "是 {got}，应是 {want}");
}

/// 刚给上的效果：等级一样，刻数一样或者已经走了一刻。
#[track_caller]
fn assert_given(got: Option<(i32, u8)>, ticks: i32, amp: u8) {
    let (left, a) = got.expect("应有效果");
    assert!(a == amp && (ticks - 1..=ticks).contains(&left), "是 {left} 刻、等级 {a}，应是 {ticks} 刻、等级 {amp}");
}

// tipped-arrows / 药箭射中 / 中毒（真的拉弓）
#[test]
fn a_real_shot_poisons_a_cow() {
    let (mut g, mut w) = field();
    g.inv.items[0] = Some(stack("bow", 1));
    g.inv.items[9] = Some(Stack { count: 2, ..tipped("poison") });
    let cow = target(&mut g, "cow");
    g.player.x_rot = 15.0;
    g.act(Action::UseItem, &mut w);
    // 只拉 10 刻：拉满的一箭能射死牛
    for _ in 0..10 {
        step(&mut g, &mut w, cow);
    }
    g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
    for _ in 0..20 {
        step(&mut g, &mut w, cow);
        if lost(&g, cow) > 0.0 {
            // 900 × 0.125，往下取整
            assert_given(on_mob(&g, cow, "poison"), 112, 0);
            assert_eq!(g.inv.items[9], Some(tipped("poison")), "少一支");
            assert!(shots(&g).is_empty(), "打中了就没了");
            return;
        }
    }
    panic!("20 刻没打中牛：{:?}", shots(&g));
}

// tipped-arrows / 药箭射中（需求正文：带的每一种效果都给）
#[test]
fn every_effect_is_given() {
    let (mut g, mut w) = field();
    let cow = target(&mut g, "cow");
    hit(&mut g, &mut w, cow, tipped("turtle_master"), SOFT);
    assert_given(on_mob(&g, cow, "slowness"), 50, 3);
    assert_given(on_mob(&g, cow, "resistance"), 50, 2);
    assert_eq!(g.mobs.get(cow).unwrap().effects.len(), 2);

    // 药水自己的和另加的都给
    let (mut g, mut w) = field();
    let cow = target(&mut g, "cow");
    let mut both = stack("tipped_arrow", 1);
    PotionContents { potion: Some(potion("poison")), custom_effects: vec![inst("weakness", 800, 1)], ..Default::default() }.put(&mut both);
    hit(&mut g, &mut w, cow, both, SOFT);
    assert_given(on_mob(&g, cow, "poison"), 112, 0);
    assert_given(on_mob(&g, cow, "weakness"), 100, 1);
}

// tipped-arrows / 药箭射中（需求正文：一直有的不打折，再短也至少 1 刻：`MobEffectInstance.withScaledDuration`）
#[test]
fn endless_and_tiny_durations() {
    let arrow = custom(vec![inst("speed", -1, 1), inst("glowing", 4, 0)]);
    assert_eq!(Arrow::effects(&arrow).collect::<Vec<_>>(), [inst("speed", -1, 1), inst("glowing", 1, 0)]);
    let (mut g, mut w) = field();
    let cow = target(&mut g, "cow");
    hit(&mut g, &mut w, cow, arrow, SOFT);
    for _ in 0..5 {
        assert_eq!(on_mob(&g, cow, "speed"), Some((-1, 1)), "一直有");
        step(&mut g, &mut w, cow);
    }
    assert_eq!(on_mob(&g, cow, "glowing"), None, "只有 1 刻");

    // 1 刻的瞬间伤害打完折还是 1 刻，照样作用一次：6 点减去箭伤的 2 点
    let (mut g, mut w) = field();
    let cow = target(&mut g, "cow");
    let raw = hit(&mut g, &mut w, cow, custom(vec![inst("instant_damage", 1, 0)]), SOFT);
    assert_eq!(raw, 2.0, "前提：箭伤 2 点");
    for _ in 0..30 {
        step(&mut g, &mut w, cow);
    }
    near(lost(&g, cow), 6.0);
}

// tipped-arrows / 药箭射中 / 瞬间治疗打僵尸
#[test]
fn healing_hurts_zombies_after_the_arrow() {
    let (mut g, mut w) = field();
    let id = target(&mut g, "zombie");
    let raw = hit(&mut g, &mut w, id, tipped("healing"), SOFT);
    assert_eq!(raw, 2.0, "前提：箭伤 2 点");
    // 无敌时间比的是没算护甲的 2 点，所以魔法伤害是 4 点，不受护甲
    for _ in 0..3 {
        step(&mut g, &mut w, id);
    }
    near(lost(&g, id), through_zombie(2.0) + 4.0);
    for _ in 0..30 {
        step(&mut g, &mut w, id);
    }
    near(lost(&g, id), through_zombie(2.0) + 4.0);
    assert!(g.mobs.get(id).unwrap().effects.is_empty(), "只作用一次，不留在身上");
}

// tipped-arrows / 药箭射中 / 箭伤比瞬时伤害大
#[test]
fn a_harder_arrow_swallows_the_magic() {
    let (mut g, mut w) = field();
    let id = target(&mut g, "zombie");
    let raw = hit(&mut g, &mut w, id, tipped("healing"), 3.2);
    assert!(raw >= 6.0, "前提：箭伤 {raw} 点");
    for _ in 0..30 {
        near(lost(&g, id), through_zombie(raw));
        step(&mut g, &mut w, id);
    }
}

// tipped-arrows / 药箭射中 / 射不伤的（还在无敌时间里的生物）
#[test]
fn no_effect_while_invulnerable() {
    let (mut g, mut w) = field();
    let cow = target(&mut g, "cow");
    // 先挨重的一下，10 刻以内再来一支轻的药箭
    let raw = hit(&mut g, &mut w, cow, stack("arrow", 1), 2.0);
    near(lost(&g, cow), raw);
    loose(&mut g, tipped("poison"), SOFT);
    let bounced = (1..10).any(|_| {
        step(&mut g, &mut w, cow);
        shots(&g).iter().any(|s| s.vel.z < 0.0)
    });
    assert!(bounced, "前提：无敌时间里碰着了，弹回来");
    step(&mut g, &mut w, cow);
    assert_eq!(on_mob(&g, cow, "poison"), None);
    near(lost(&g, cow), raw);
}

/// 乙站在 [`TARGET`]，过了刚进来的那一阵。
fn with_other(mode: GameMode) -> (game::Game, Flat, u32) {
    let (mut g, mut w) = field();
    let yi = join_as(&mut g, Me::new("乙", 2), TARGET, mode);
    for _ in 0..80 {
        tick(&mut g, &mut w);
    }
    (g, w, yi)
}

/// 玩家的血，和身上的中毒。
fn body(g: &game::Game, id: u32) -> (f32, Option<(i32, u8)>) {
    let (v, e) = (&g.body_of(id).expect("在场").vitals, crate::potions::effect("poison"));
    (v.health, v.effects.iter().find(|x| x.0 == e).map(|x| (x.1, x.2)))
}

// tipped-arrows / 药箭射中 / 射不伤的（创造模式的玩家：箭弹开）
#[test]
fn creative_players_shrug_it_off() {
    let (mut g, mut w, yi) = with_other(GameMode::Creative);
    loose(&mut g, tipped("poison"), SOFT);
    let bounced = (0..20).any(|_| {
        tick(&mut g, &mut w);
        assert_eq!(shots(&g).len(), 1, "箭还在");
        shots(&g)[0].vel.z < 0.0
    });
    assert!(bounced, "弹开");
    tick(&mut g, &mut w);
    assert_eq!(body(&g, yi).1, None);
}

// tipped-arrows / 药箭射中（需求正文：射伤玩家；规则 `pvp` 关着射不伤，也就不给：和喷溅药水不一样）
#[test]
fn shooting_another_player() {
    for pvp in [true, false] {
        let (mut g, mut w, yi) = with_other(GameMode::Survival);
        g.lv.game_rules.set(Rule::PVP, pvp as i32);
        assert_eq!(body(&g, yi), (20.0, None), "前提");
        loose(&mut g, tipped("poison"), SOFT);
        let hurt = (0..20).any(|_| {
            tick(&mut g, &mut w);
            body(&g, yi) != (20.0, None)
        });
        assert_eq!(hurt, pvp, "pvp {pvp}");
        if pvp {
            let (health, poison) = body(&g, yi);
            assert_eq!(health, 18.0, "箭伤 2 点");
            assert_given(poison, 112, 0);
        }
    }
}

// tipped-arrows / 药箭射中（需求正文：瞬时效果下一次走效果时作用，伤害只算多出来的；射中的是玩家）
#[test]
fn harming_another_player() {
    let (mut g, mut w, yi) = with_other(GameMode::Survival);
    loose(&mut g, tipped("harming"), SOFT);
    for _ in 0..40 {
        tick(&mut g, &mut w);
    }
    assert!(shots(&g).is_empty(), "前提：射中了");
    // 2 + (6 − 2)
    assert_eq!(body(&g, yi).0, 14.0);
    assert!(g.body_of(yi).unwrap().vitals.effects.is_empty(), "不留在身上");
}

// tipped-arrows / 药箭射中（流浪者射的是普通的箭，另加 600 刻缓慢，不打折：`Stray.getArrow`、`potion_duration_scale` 默认是 1；
// 射中玩家的在 `variants::arrows_carry_effects`）
#[test]
fn a_strays_arrow_is_a_plain_arrow_with_an_effect() {
    let (mut g, _rules) = scene(18_000);
    finalized(&mut g, "stray", 6.0);
    let shot = (0..600).any(|_| {
        g.mob_ticks(1);
        !g.mobs.shots.is_empty()
    });
    assert!(shot, "前提：射了一箭");
    let s = &g.mobs.shots[0];
    let a = s.arrow.as_ref().expect("是箭");
    assert_eq!((s.item, a.stack.name(), a.stack.count), (item("arrow"), "arrow", 1));
    assert_eq!((a.color, a.pickup), (SLOWNESS, Pickup::Disallowed));
    assert_eq!(Arrow::effects(&a.stack).collect::<Vec<_>>(), [inst("slowness", 600, 0)]);
}

// tipped-arrows / 药箭射中（需求正文：射伤了就给，一箭射死的也给：`LivingEntity.addEffect` 不看死活，
// 身体没了的时候 `OozingMobEffect.onMobRemoved` 照样生成 2 只史莱姆）
#[test]
fn oozing_works_on_a_cow_killed_by_the_arrow() {
    for (s, slimes) in [(tipped("oozing"), 2), (stack("arrow", 1), 0)] {
        let (mut g, mut w) = field();
        let cow = target(&mut g, "cow");
        g.mobs.get_mut(cow).unwrap().health = 1.0;
        hit(&mut g, &mut w, cow, s.clone(), SOFT);
        assert!(g.mobs.get(cow).is_some_and(|m| !m.alive()), "前提：一箭射死，身体还在");
        for _ in 0..24 {
            tick(&mut g, &mut w);
        }
        assert!(g.mobs.get(cow).is_none(), "前提：身体没了");
        assert_eq!(g.mobs.list.iter().filter(|m| m.kind == kind("slime")).count(), slimes, "{}", s.name());
    }
}

// ---------------- 颜色 ----------------

/// 剧毒之箭，`custom_color` 写成 `color`。
fn dyed(color: i32) -> Stack {
    give(&format!(r#"tipped_arrow[potion_contents={{potion:"poison",custom_color:{color}}}]"#))
}

// tipped-arrows / 药箭的粒子（需求正文：药水颜色。`custom_color` 写什么就是什么，没写最高 8 位的不补：`PotionContents.getColorOr`）
#[test]
fn custom_colours_keep_their_top_bits() {
    for color in [16_711_680, -65_536, -1] {
        let s = dyed(color);
        let c = PotionContents::of(&s).expect("有药水内容");
        assert_eq!(c.custom_color, Some(color as u32));
        assert_eq!(c.argb() as i32, color);
        assert_eq!(c.color(), color as u32 & 0xFF_FFFF);
        // 写出去再读回来一位不差
        assert_eq!(&PotionContents::read(&c.write()), c);
        let mut again = stack("tipped_arrow", 1);
        PotionContents::read(&c.write()).put(&mut again);
        assert_eq!(again, s);

        let (mut g, _w) = field();
        loose(&mut g, s, SOFT);
        assert_eq!(shots(&g)[0].arrow.as_ref().unwrap().color, color);
    }
}

// ---------------- 扎久了 ----------------

// tipped-arrows / 药箭的粒子 / 药没了（`Arrow.tick`：`inGroundTime` 到 600，换成普通的箭；粒子在客户端的测试里）。
// 看的是药水内容不是颜色：颜色正好是 −1 的也会失效
#[test]
fn the_potion_wears_off_in_the_ground() {
    for (ammo, color) in [(tipped("poison"), POISON), (dyed(-1), -1)] {
        let (mut g, mut w) = field();
        (g.player.y_rot, g.player.x_rot) = (0.0, 30.0);
        let id = g.mobs.shoot_arrow_by_player(g.id, &g.player, ammo.id, 1.5, 0.0, false, Pickup::Allowed);
        g.mobs.set_pickup_item(id, ammo.clone());
        let one = |g: &game::Game| -> (Shot, Arrow) {
            let [s] = &shots(g)[..] else { panic!("应有一支箭") };
            (s.clone(), s.arrow.clone().unwrap())
        };
        assert_eq!(one(&g).1.color, color);
        let landed = (0..60).any(|_| {
            tick(&mut g, &mut w);
            one(&g).1.in_ground
        });
        assert!(landed, "前提：扎在地上");
        for t in 1..=600 {
            tick(&mut g, &mut w);
            let (s, a) = one(&g);
            assert!(a.in_ground, "前提：一直扎着");
            let want = if t < 600 { (ammo.id, ammo.clone(), color) } else { (item("arrow"), stack("arrow", 1), -1) };
            assert_eq!((s.item, a.stack, a.color), want, "颜色 {color}，扎了 {t} 刻");
        }
        let at = one(&g).0.pos;
        g.inv = Default::default();
        g.player.pos = DVec3::new(at.x, 64.0, at.z);
        for _ in 0..2 {
            tick(&mut g, &mut w);
        }
        assert_eq!(g.inv.items.iter().flatten().cloned().collect::<Vec<_>>(), [stack("arrow", 1)], "捡起来是普通的");
    }
}

// ---------------- 发射器 ----------------

/// 朝南的发射器、投掷器放在这。
const BLOCK: IVec3 = IVec3::new(8, 64, 8);
/// 箭从这里出来：`DispenserBlock.getDispensePosition(source, 0.7, (0, 0.1, 0))`。
const MUZZLE: DVec3 = DVec3::new(8.5, 64.6, 9.2);
/// 它前面的靶子。
const FRONT_OF_IT: DVec3 = DVec3::new(8.5, 64.0, 11.0);

/// [`BLOCK`] 放上 `name`，里面有一支 `s`，后面一格是红石块。
fn power(g: &mut game::Game, w: &mut Flat, name: &str, s: Stack) {
    w.0.insert(BLOCK.to_array(), reg().with(state(name), "facing", "south"));
    edit_world(w, &mut g.lv, |e| {
        e.entity(BLOCK).items[4] = Some(s);
        e.set(BLOCK - IVec3::Z, state("redstone_block"));
    });
}

fn empty(g: &mut game::Game, w: &mut Flat) -> bool {
    edit_world(w, &mut g.lv, |e| e.entity(BLOCK).items.iter().all(Option::is_none))
}

/// 走到飞出来一支，返回它和一路上听见看见的。
#[track_caller]
fn launched(g: &mut game::Game, w: &mut Flat) -> (Shot, Vec<Show>) {
    let mut shows = Vec::new();
    for _ in 0..10 {
        shows.extend(tick(g, w));
        if let [s] = &shots(g)[..] {
            return (s.clone(), shows);
        }
    }
    panic!("10 刻没射出来：{:?}", g.drops.list.iter().map(|d| &d.stack).collect::<Vec<_>>());
}

// tipped-arrows / 发射器射箭（需求正文：速度 1.1、散布 6、声音、谁都能捡）
#[test]
fn a_dispenser_shoots_arrows() {
    for s in [stack("arrow", 1), tipped("poison")] {
        let (mut g, mut w) = field();
        power(&mut g, &mut w, "dispenser", s.clone());
        let (shot, shows) = launched(&mut g, &mut w);
        let a = shot.arrow.as_ref().unwrap();
        assert_eq!((shot.item, &a.stack, a.owner, a.pickup, a.crit), (s.id, &s, 0, Pickup::Allowed, false));
        // 已经飞了几刻，倒推回出来那一刻：每刻先走一步，再乘 0.99、往下加 0.05
        let (mut at, mut vel) = (shot.pos, shot.vel);
        for _ in 0..3 {
            if (at - MUZZLE).abs().max_element() < 1e-6 {
                break;
            }
            vel = (vel + DVec3::Y * 0.05) / 0.99;
            at -= vel;
        }
        assert!((at - MUZZLE).abs().max_element() < 1e-6, "从 {MUZZLE} 出来：{at}");
        // `Projectile.shoot`：每个方向最多偏 0.0172275 × 散布
        assert!((vel - DVec3::Z * 1.1).abs().max_element() <= 0.0172275 * 6.0 * 1.1 + 1e-6, "朝南，速度 1.1：{vel}");
        assert_eq!(heard(&shows, "block.dispenser.launch").len(), 1, "发射的声音");
        assert!(empty(&mut g, &mut w), "发射器空了");
        assert!(g.drops.list.is_empty(), "没有当普通东西吐出来");

        // 甲不是射的人，也捡得起来
        let landed = (0..60).any(|_| {
            tick(&mut g, &mut w);
            shots(&g)[0].arrow.as_ref().unwrap().in_ground
        });
        assert!(landed, "前提：扎在地上");
        for _ in 0..10 {
            tick(&mut g, &mut w);
        }
        let at = shots(&g)[0].pos;
        g.inv = Default::default();
        g.player.pos = DVec3::new(at.x, 64.0, at.z);
        for _ in 0..2 {
            tick(&mut g, &mut w);
        }
        assert!(shots(&g).is_empty());
        assert_eq!(g.inv.items.iter().flatten().cloned().collect::<Vec<_>>(), [s]);
    }
}

// tipped-arrows / 发射器射箭 / 射中前面的
#[test]
fn a_dispenser_poisons_the_cow_in_front() {
    let (mut g, mut w) = field();
    let cow = g.mobs.spawn(kind("cow"), FRONT_OF_IT, false, false);
    power(&mut g, &mut w, "dispenser", tipped("poison"));
    for _ in 0..20 {
        let m = g.mobs.get_mut(cow).unwrap();
        (m.pos, m.vel, m.on_ground) = (FRONT_OF_IT, DVec3::ZERO, true);
        tick(&mut g, &mut w);
        if lost(&g, cow) > 0.0 {
            // 速度 1 上下：ceil(速度 × 2)
            assert!([2.0, 3.0].contains(&lost(&g, cow)), "{}", lost(&g, cow));
            assert_given(on_mob(&g, cow, "poison"), 112, 0);
            assert!(shots(&g).is_empty() && empty(&mut g, &mut w), "箭没了，发射器空了");
            return;
        }
    }
    panic!("20 刻没射中牛：{:?}", shots(&g));
}

// tipped-arrows / 发射器射箭（射中玩家：受伤、中毒；射死了说是被箭射死的。26.3 `AbstractArrow.onHitEntity` 没有射的人时
// 把箭自己当凶手，`DamageSource.getLocalizedDeathMessage` 填的是它的名字；药箭的实体也是 `minecraft:arrow`。
// 和平难度也一样伤人：`arrow` 只有活的凶手才跟着难度变，箭不是活的）
#[test]
fn a_dispenser_shoots_a_player() {
    let shot_dead = Some("death.attack.arrow:minecraft:arrow");
    for (difficulty, health, dead) in [(Difficulty::Normal, 20.0, None), (Difficulty::Normal, 1.0, shot_dead), (Difficulty::Peaceful, 20.0, None), (Difficulty::Peaceful, 1.0, shot_dead)] {
        let (mut g, mut w) = field();
        g.lv.difficulty = difficulty;
        g.player.pos = FRONT_OF_IT;
        g.player.vitals.health = health;
        power(&mut g, &mut w, "dispenser", tipped("poison"));
        let hurt = (0..20).any(|_| {
            tick(&mut g, &mut w);
            g.player.vitals.health < health
        });
        assert!(hurt, "前提：射中了");
        assert_eq!(g.player.vitals.dead.as_deref(), dead);
        if dead.is_none() {
            // 速度 1 上下：ceil(速度 × 2)
            assert!([17.0, 18.0].contains(&g.player.vitals.health), "{difficulty:?}：剩 {}", g.player.vitals.health);
            assert_given(on_me(&g, "poison"), 112, 0);
        }
    }
}

/// 甲驯服的一只成年狼，站着。
fn my_wolf(g: &mut game::Game, at: DVec3) -> u32 {
    let (id, owner) = (g.mobs.spawn(Kind::Wolf, at, false, false), g.cmd.me.uuid);
    let m = g.mobs.get_mut(id).unwrap();
    m.set(flag::TAME | flag::KEEP, true);
    m.owner = Some(owner);
    m.health = m.max_hp();
    assert!(g.mobs.owned_by(g.mobs.get(id).unwrap(), g.id), "前提：是甲的");
    id
}

// tipped-arrows / 发射器射箭（射中玩家不算有人打他：`LivingEntity.resolveMobResponsibleForDamage` 只记活的凶手，
// 主人原来的仇家还是仇家）。已经在打的狼本来就不换对手，所以再叫来一只，它得照旧账去打
#[test]
fn a_dispensed_arrow_does_not_distract_the_wolves() {
    let (mut g, mut w) = field();
    g.player.pos = FRONT_OF_IT;
    let place = FRONT_OF_IT + DVec3::Z * 2.0;
    let foe = g.mobs.spawn(Kind::Cow, place, false, false);
    g.mobs.get_mut(foe).unwrap().health = 1000.0;
    // 牛站在原地走一刻
    let pinned = |g: &mut game::Game, w: &mut Flat| {
        let m = g.mobs.get_mut(foe).expect("牛还在");
        (m.pos, m.vel, m.on_ground) = (place, DVec3::ZERO, true);
        tick(g, w);
    };
    let chases = |g: &game::Game, wolf: u32| g.mobs.get(wolf).expect("狼还在").target == foe;

    let first = my_wolf(&mut g, place + DVec3::Z * 3.0);
    g.act(Action::Attack { entity: Pointed::Mob(foe) }, &mut w);
    assert!(g.mobs.get(foe).unwrap().health < 1000.0, "前提：甲打了牛");
    let went = (0..40).any(|_| {
        pinned(&mut g, &mut w);
        chases(&g, first)
    });
    assert!(went, "前提：狼帮忙打牛");

    power(&mut g, &mut w, "dispenser", stack("arrow", 1));
    let hurt = (0..20).any(|_| {
        pinned(&mut g, &mut w);
        g.player.vitals.health < 20.0
    });
    assert!(hurt, "前提：射中了甲");
    assert!(chases(&g, first), "在打的那只不换");

    let second = my_wolf(&mut g, place + DVec3::X * 3.0);
    assert_eq!(g.mobs.get(second).unwrap().target, 0, "前提：刚来，还没有对手");
    let went = (0..40).any(|_| {
        pinned(&mut g, &mut w);
        chases(&g, second)
    });
    assert!(went, "后来的那只也去打牛");
}

// tipped-arrows / 发射器射箭 / 投掷器
#[test]
fn a_dropper_just_drops_them() {
    for s in [stack("arrow", 1), tipped("poison")] {
        let (mut g, mut w) = field();
        power(&mut g, &mut w, "dropper", s.clone());
        for _ in 0..10 {
            tick(&mut g, &mut w);
            assert!(shots(&g).is_empty(), "不射");
        }
        let [d] = &g.drops.list[..] else { panic!("应掉出一样：{:?}", g.drops.list.len()) };
        assert_eq!(d.stack, s);
        assert!(d.pos.z > 9.0, "在前面：{}", d.pos);
        assert!(empty(&mut g, &mut w));
    }
}
