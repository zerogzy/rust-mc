//! 场景测试：盾牌这件物品和给盾牌装饰（openspec 变更 vanilla-extra-shields，specs/vanilla-extra-shields/spec.md 的
//! 「盾牌物品」「给盾牌装饰」），不读官方 jar 的。按官方配方合成、官方标签里的材料在 `shields_jar`。

use crate::banners::{game, line, stack, tick, use_on};
use crate::vanilla_extra::setup;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, PlayerAct};
use glam::IVec3;
use modtest::sim;
use sim::anvil::forge;
use sim::commands::nbt::Tag;
use sim::commands::snbt;
use sim::components;
use sim::enchantment::ENCHANTMENTS;
use sim::item::{Name, Slot, Stack, insert};
use sim::item_use::{GRAY, hover_text};
use sim::player::GameMode;
use sim::rules::rules;
use sim::text::item_key;
use vanilla_extra::banner::{COLORS, Layer, Pattern, layers, set_layers};

const BASE_COLOR: &str = "minecraft:base_color";

pub fn shield() -> Stack {
    stack("shield", 1)
}

fn set(s: &mut Stack, key: &str, v: Tag) {
    components::apply(s, &[(key.to_string(), Some(v))].into());
}

/// 底色是 `color`、没有图案的盾牌。
fn dyed(color: &str) -> Stack {
    let mut s = shield();
    set(&mut s, BASE_COLOR, Tag::String(color.into()));
    assert_eq!(base(&s).as_deref(), Some(color), "前提：底色写上了");
    s
}

pub fn base(s: &Stack) -> Option<String> {
    components::get(s, BASE_COLOR).map(|t| t.as_str().expect("底色是一个词").to_string())
}

fn two_layers() -> Vec<Layer> {
    [("minecraft:creeper", "white"), ("minecraft:border", "black")].map(|(p, c)| Layer::new(p, c).expect("造得出这一层")).to_vec()
}

fn with_layers(mut s: Stack) -> Stack {
    set_layers(&mut s, &two_layers());
    assert!(layers(&s) == two_layers(), "前提：带着两层");
    s
}

/// 没有图案的旗。
fn blank(color: &str) -> Stack {
    let s = stack(&format!("{color}_banner"), 1);
    assert!(layers(&s).is_empty(), "前提：旗上没有图案");
    s
}

/// 带两层图案的红旗。
fn red_banner() -> Stack {
    with_layers(blank("red"))
}

/// 掉了 10 点耐久、叫"门"的盾牌。
fn door() -> Stack {
    let s = Stack { damage: 10, ..shield() }.with_title(Name::new("门"));
    assert!(layers(&s).is_empty() && base(&s).is_none(), "前提：盾牌上没有图案和底色");
    s
}

// ---------------- 盾牌物品 ----------------

// vanilla-extra-shields / 盾牌物品 / 需求正文：耐久 336
#[test]
fn 耐久是336() {
    let s = shield();
    assert_eq!(s.durability(), 336);
    assert_eq!(s.clone().wear(335), Some(Stack { damage: 335, ..s.clone() }), "还剩 1 点");
    assert_eq!(s.wear(336), None, "用坏了");
}

// vanilla-extra-shields / 盾牌物品 / 需求正文：只叠 1 个
#[test]
fn 只叠一个() {
    let s = shield();
    assert_eq!(s.max(), 1);
    let mut slots: [Slot; 2] = [const { None }; 2];
    assert_eq!([0; 3].map(|_| insert(&mut slots, s.clone())), [0, 0, 1], "两格放两面，第三面放不下");
    assert_eq!(slots, std::array::from_fn::<_, 2, _>(|_| Some(s.clone())));
}

// vanilla-extra-shields / 盾牌物品 / 合成和修理（铁砧）
#[test]
fn 木板在铁砧上修盾牌() {
    let worn = Stack { damage: 200, ..shield() };
    // 一块修 336 / 4 = 84 点：200 → 116 → 32 → 0
    for (planks, damage, used) in [(1, 116, 1), (2, 32, 2), (3, 0, 3), (64, 0, 3)] {
        let got = forge(Some(worn.clone()), Some(stack("oak_planks", planks)), "", "");
        assert_eq!(got, (Some(Stack { damage, ..worn.clone() }), used), "放 {planks} 块木板");
    }
    for other in ["iron_ingot", "stick", "stone", "oak_log"] {
        assert_eq!(forge(Some(worn.clone()), Some(stack(other, 64)), "", ""), (None, 0), "{other} 修不了");
    }
    assert_eq!(forge(Some(shield()), Some(stack("oak_planks", 1)), "", ""), (None, 0), "没掉耐久的不用修");
}

/// 显示的名字；要翻译的是它的键。
fn name(s: &Stack) -> String {
    components::name(s, &|key, _| key.to_string()).map_or_else(|| item_key("item", s.name()), |n| n.0)
}

// vanilla-extra-shields / 盾牌物品 / 名字
#[test]
fn 按底色叫名字() {
    assert_eq!(name(&shield()), "item.minecraft.shield");
    assert_eq!(name(&dyed("red")), "item.minecraft.shield.red");
    for c in COLORS {
        assert_eq!(name(&dyed(c)), format!("item.minecraft.shield.{c}"));
    }
    // `ItemStack.getHoverName` 先看起的名字
    assert_eq!(name(&dyed("red").with_title(Name::new("门"))), "门");
}

// vanilla-extra-shields / 盾牌物品 / 需求正文：提示框列出图案
// 图案直接写在物品上，翻译键不用到官方 jar 里查
#[test]
fn 提示框列出图案() {
    assert_eq!(hover_text(&shield(), false), [], "没有图案");
    assert_eq!(hover_text(&dyed("red"), false), [], "只有底色");

    let mut s = dyed("red");
    // 八层只列六行（`BannerPatternLayers.addToTooltip`）
    let all: Vec<Layer> = (0..8)
        .map(|i| Layer { pattern: Pattern::Direct { asset_id: "minecraft:creeper".into(), translation_key: format!("test.pattern.{i}") }, color: i as u8 })
        .collect();
    for n in [2, 8] {
        set_layers(&mut s, &all[..n]);
        assert_eq!(layers(&s).len(), n, "前提：{n} 层都在");
        let want: Vec<String> = (0..n.min(6)).map(|i| format!("test.pattern.{i}.{}", COLORS[i])).collect();
        let lines = hover_text(&s, false);
        assert_eq!(lines.iter().map(line).collect::<Vec<_>>(), want.iter().map(|k| (k.as_str(), GRAY)).collect::<Vec<_>>(), "{n} 层");
    }
}

// vanilla-extra-shields / 盾牌物品 / 需求正文：按右键不会换到副手的格子里
#[test]
fn 右键不换到副手() {
    let (mut g, mut w) = game(GameMode::Survival);
    let plate = stack("iron_chestplate", 1);
    g.inv.items[0] = Some(plate.clone());
    g.act(Action::UseItem, &mut w);
    assert_eq!((g.inv.items[0].clone(), g.inv.armor[2].clone()), (None, Some(plate)), "前提：这样按右键能穿上胸甲");

    let s = shield();
    for mode in [GameMode::Survival, GameMode::Creative] {
        for off in [None, Some(stack("stick", 1))] {
            // 对着天、对着地面
            for ground in [false, true] {
                let (mut g, mut w) = game(mode);
                (g.inv.items[0], g.inv.offhand) = (Some(s.clone()), off.clone());
                let before = (g.inv.items.clone(), g.inv.offhand.clone(), g.inv.armor.clone());
                if ground {
                    use_on(&mut g, &mut w, IVec3::new(0, 63, 2), IVec3::Y);
                }
                g.act(Action::UseItem, &mut w);
                let why = format!("{mode:?}，副手 {off:?}，对着地面 {ground}");
                assert_eq!((g.inv.items.clone(), g.inv.offhand.clone(), g.inv.armor.clone()), before, "刚按下：{why}");
                for _ in 0..10 {
                    tick(&mut g, &mut w);
                }
                g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
                tick(&mut g, &mut w);
                assert_eq!((g.inv.items, g.inv.offhand, g.inv.armor), before, "松开以后：{why}");
            }
        }
    }
}

// vanilla-extra-shields / 举盾挡伤害（正文：按住右键举着，松手放下；空着的主手轮到副手，对着地面也举）
#[test]
fn 按住右键举起来() {
    setup();
    let s = Stack::named("shield", 1).expect("应有盾牌");
    for (main, off, holding) in [(Some(s.clone()), None, 1), (None, Some(s.clone()), 2), (Stack::named("iron_sword", 1), Some(s.clone()), 2), (Some(s.clone()), Some(s), 1)] {
        for ground in [false, true] {
            let why = format!("主手 {main:?}，副手 {off:?}，对着地面 {ground}");
            let (mut g, mut w) = game(GameMode::Survival);
            (g.inv.items[0], g.inv.offhand) = (main.clone(), off.clone());
            if ground {
                use_on(&mut g, &mut w, IVec3::new(0, 63, 2), IVec3::Y);
            } else {
                g.act(Action::UseItem, &mut w);
            }
            for _ in 0..200 {
                tick(&mut g, &mut w);
                assert_eq!(g.player.holding, holding, "一直举着：{why}");
            }
            g.act(Action::PlayerAction { action: PlayerAct::ReleaseUseItem, pos: IVec3::ZERO, direction: IVec3::ZERO }, &mut w);
            tick(&mut g, &mut w);
            assert_eq!(g.player.holding, 0, "松手放下：{why}");
        }
    }
}

// vanilla-extra-shields / 盾牌物品（正文：Shift 点放到空着的副手，占着就照常在物品栏里挪）
#[test]
fn shift点放到副手() {
    for taken in [false, true] {
        let (mut g, mut w) = game(GameMode::Survival);
        g.open_own();
        let other = taken.then(|| stack("torch", 1));
        (g.inv.items[9], g.inv.offhand) = (Some(shield()), other.clone());
        let (container_id, slot_num) = (g.menu.id, g.menu.slots.iter().position(|s| *s == SlotRef::Inv(9)).expect("有这一格") as i16);
        g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::QuickMove }, &mut w);
        assert_eq!(g.inv.items[9], None, "挪走了，副手占着：{taken}");
        assert_eq!(g.inv.offhand, other.or(Some(shield())), "副手占着：{taken}");
        assert_eq!(g.inv.items[..9].contains(&Some(shield())), taken, "占着的去快捷栏");
    }
}

// vanilla-extra-shields / 盾牌物品（正文：对着盔甲架按右键不举）
#[test]
fn 对着盔甲架不举() {
    let (mut g, mut w) = game(GameMode::Survival);
    let pos = glam::DVec3::new(0.5, 64.0, 2.5);
    g.lv.stands.push(sim::things::Stand { pos, old: pos, vel: glam::DVec3::ZERO, yaw: 0.0, gear: [const { None }; 3], hit: 0, on_ground: true, key: 0 });
    g.inv.items[0] = Some(shield());
    g.act(Action::Interact { entity: game::Pointed::Stand(0), location: pos + glam::DVec3::Y }, &mut w);
    tick(&mut g, &mut w);
    assert_eq!((g.player.holding, g.inv.items[0].clone()), (0, Some(shield())), "没举起来，也没放上去");
}

// vanilla-extra-shields / 盾牌物品（正文：创造模式里排在武器和盔甲之间）
#[test]
fn 创造模式里的次序() {
    setup();
    let r = world::reg();
    let tab = r.tabs.iter().find(|t| t.iter().any(|&i| r.items[i as usize].ident.as_str() == "minecraft:shield")).expect("在某一页里");
    let at = |n: &str| tab.iter().position(|&i| r.items[i as usize].ident.as_str() == format!("minecraft:{n}")).unwrap_or_else(|| panic!("这一页没有 {n}"));
    // 底层没有下界合金的，这一页的武器到钻石斧为止
    assert_eq!((at("shield"), at("leather_helmet")), (at("diamond_axe") + 1, at("diamond_axe") + 2), "斧头、盾牌、皮革帽子");
    assert!(at("golden_boots") < at("tnt") && at("egg") < at("bow"), "盔甲、TNT、鸡蛋、弓");
}

// ---------------- 给盾牌装饰 ----------------

/// 三乘三的合成格，东西依次放在不相邻的几格。
pub fn grid(items: &[Stack]) -> [Slot; 9] {
    let mut g = [const { None }; 9];
    for (cell, s) in [1, 6, 8, 3].into_iter().zip(items) {
        g[cell] = Some(s.clone());
    }
    assert_eq!(g.iter().flatten().count(), items.len(), "前提：都摆上了");
    g
}

/// 合出来的是一面盾牌，全部组件和 `want` 一样。
#[track_caller]
fn assert_made(out: Slot, want: &Stack, why: &str) {
    let out = out.unwrap_or_else(|| panic!("应合得出来：{why}"));
    assert_eq!((out.name(), out.count), ("shield", 1), "{why}");
    assert_eq!(components::of_stack(&out), components::of_stack(want), "{why}");
}

// vanilla-extra-shields / 给盾牌装饰 / 装饰
#[test]
fn 任意两格都能装饰() {
    let (shield, banner) = (door(), red_banner());
    let mut want = Stack { damage: 10, ..dyed("red") }.with_title(Name::new("门"));
    set_layers(&mut want, &two_layers());

    let mut tried = 0;
    for w in [2, 3] {
        for a in 0..w * w {
            for b in (0..w * w).filter(|b| *b != a) {
                let mut g: Vec<Slot> = vec![None; w * w];
                (g[a], g[b]) = (Some(shield.clone()), Some(banner.clone()));
                let why = format!("{w}×{w}，盾牌在第 {a} 格，旗在第 {b} 格");
                let out = rules().craft(&g, w);
                assert_made(out.clone(), &want, &why);
                // 上面整个比过，这里照场景里写的再逐条看一遍
                let out = out.unwrap();
                assert_eq!((out.damage, name(&out).as_str(), base(&out).as_deref()), (10, "门", Some("red")), "{why}");
                assert!(layers(&out) == two_layers(), "{why}");
                tried += 1;
            }
        }
    }
    assert_eq!(tried, 4 * 3 + 9 * 8);
}

// vanilla-extra-shields / 给盾牌装饰 / 需求正文：附魔留着
#[test]
fn 附魔留着() {
    let mut s = door();
    let unbreaking = snbt::parse(r#"{"minecraft:unbreaking":3}"#).expect("写法是对的");
    set(&mut s, ENCHANTMENTS, unbreaking.clone());
    assert_eq!(components::get(&s, ENCHANTMENTS), Some(unbreaking.clone()), "前提：附上了");
    for items in [[s.clone(), red_banner()], [red_banner(), s]] {
        let out = rules().craft(&grid(&items), 3).expect("应合得出来");
        assert_eq!(components::get(&out, ENCHANTMENTS), Some(unbreaking.clone()));
        assert_eq!((out.damage, name(&out).as_str(), base(&out).as_deref()), (10, "门", Some("red")));
        assert!(layers(&out) == two_layers());
    }
}

// vanilla-extra-shields / 给盾牌装饰 / 需求正文：旗帜用掉
#[test]
fn 旗帜用掉() {
    for banner in [red_banner(), blank("blue")] {
        // 一叠里只用掉一面
        for n in [1, 3] {
            let banner = Stack { count: n, ..banner.clone() };
            for items in [[door(), banner.clone()], [banner.clone(), door()]] {
                let mut g = grid(&items);
                assert!(rules().craft(&g, 3).is_some(), "前提：合得出来");
                let want = g.clone().map(|s| s.filter(|s| s.name() != "shield").and_then(|s| s.with(n - 1)));
                let spill = rules().consume(&mut g);
                assert_eq!((g, spill), (want, vec![]), "{n} 面 {}", banner.name());
            }
        }
    }
}

// vanilla-extra-shields / 给盾牌装饰 / 没有图案的旗帜也行
#[test]
fn 没有图案的旗帜也行() {
    for color in ["blue"].into_iter().chain(COLORS) {
        let want = Stack { damage: 10, ..dyed(color) }.with_title(Name::new("门"));
        for items in [[door(), blank(color)], [blank(color), door()]] {
            let out = rules().craft(&grid(&items), 3);
            assert_made(out.clone(), &want, color);
            assert!(layers(&out.unwrap()).is_empty(), "{color}：没有图案层");
        }
    }
}

// vanilla-extra-shields / 给盾牌装饰 / 需求正文：没有图案的盾牌就行，有底色也算（`ShieldDecorationRecipe.matches` 只看图案层）
#[test]
fn 有底色没图案的盾牌还能装饰() {
    let old = dyed("blue");
    let want = with_layers(dyed("red"));
    for items in [[old.clone(), red_banner()], [red_banner(), old]] {
        assert_made(rules().craft(&grid(&items), 3), &want, "底色换成新旗的");
    }
}

// vanilla-extra-shields / 给盾牌装饰 / 摆错了不成
#[test]
fn 摆错了不成() {
    setup();
    let (s, b) = (shield(), red_banner());
    assert!(rules().craft(&grid(&[s.clone(), b.clone()]), 3).is_some(), "前提：一面盾牌一面旗合得出来");
    let cases = [
        ("盾牌有图案层，没有底色", vec![with_layers(s.clone()), b.clone()]),
        ("盾牌有图案层，也有底色", vec![with_layers(dyed("red")), b.clone()]),
        ("盾牌有图案层，旗没有图案", vec![with_layers(dyed("red")), blank("blue")]),
        ("两面一样的旗", vec![s.clone(), b.clone(), b.clone()]),
        ("两面不一样的旗", vec![s.clone(), b.clone(), blank("blue")]),
        ("两面盾牌", vec![s.clone(), s.clone(), b.clone()]),
        ("两面盾牌，一面有图案", vec![s.clone(), with_layers(s.clone()), b.clone()]),
        ("多一根木棍", vec![s.clone(), b.clone(), stack("stick", 1)]),
        ("多一块木板", vec![s.clone(), b.clone(), stack("oak_planks", 1)]),
        ("只有盾牌", vec![s.clone()]),
        ("只有旗", vec![b.clone()]),
        ("旗换成羊毛", vec![s, stack("red_wool", 1)]),
        ("盾牌换成木棍", vec![stack("stick", 1), b]),
    ];
    for (why, mut items) in cases {
        // 每样东西都轮着当第一个，再倒过来
        for _ in 0..items.len() {
            items.rotate_left(1);
            for back in [false, true] {
                let mut now = items.clone();
                if back {
                    now.reverse();
                }
                assert_eq!(rules().craft(&grid(&now), 3), None, "{why}：{:?}", now.iter().map(Stack::name).collect::<Vec<_>>());
            }
        }
    }
}
