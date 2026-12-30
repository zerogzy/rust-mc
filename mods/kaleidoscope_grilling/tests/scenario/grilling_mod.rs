//! kaleidoscope-grilling：森罗烧烤（`specs/kaleidoscope-grilling`）。

use crate::rig::*;
use game::menu::SlotRef;
use glam::{DVec3, IVec3};
use kaleidoscope_cookery::hand::{num, on, set_num, withb};
use kaleidoscope_cookery::stove::{oil_of, oil_pot};
use kaleidoscope_grilling::net::Ask;
use kaleidoscope_grilling::rack::memory;
use kaleidoscope_grilling::rec::{self, Rec, is_hot, rec, set_hot};
use kaleidoscope_grilling::skewer::{cooked_of, is_raw, split, thread};
use kaleidoscope_grilling::spice;
use kaleidoscope_grilling::table::TABLE;
use modapi::{Effect, Slot, Stack};
use sim::mob::Kind;
use sim::player::GameMode;
use std::collections::BTreeMap;
use world::{AIR, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"kaleidoscope_grilling"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"kaleidoscope_grilling"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.name.starts_with(NS)), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.name.starts_with(NS)), "引擎自己的注册表里不应有它的物品");
    assert_eq!(Effect::parse("dragon_blood"), None);
}

/// 场景「装上」
#[test]
fn 装上() {
    install();
    assert_eq!((TABLE.blocks.len(), TABLE.items.len()), (17, 97));
    for b in &TABLE.blocks {
        assert!(reg().default_of(&format!("{NS}{}", b.name)).is_some(), "没有方块 {}", b.name);
    }
    for i in &TABLE.items {
        st(&i.name, 1);
    }
    let raw: Vec<_> = TABLE.items.iter().filter(|i| i.name.starts_with("raw_") && i.name.ends_with("_skewer")).collect();
    assert!(raw.len() >= 18);
    for i in raw {
        // 生串都能上烤架，烤好的认得
        let s = st(&i.name, 1).unwrap();
        if is_raw(&s) {
            let to = cooked_of(s.name()).expect("烤得熟");
            assert!(Stack::named(to, 1).is_some(), "{} 烤成不认得的 {to}", i.name);
        }
    }
    for e in ["numb", "heavy_metal", "heavy_metal_poisoning", "dragon_blood", "invincible"] {
        effect(e);
    }
}

fn item(name: &str) -> Stack {
    st(name, 1).unwrap()
}

/// 从引擎搬过来的（`thread_beef_skewer`）。场景「穿一串牛肉」
#[test]
fn 穿一串牛肉() {
    let (stick, beef, chili) = (st("stick", 5).unwrap(), item("beef_chunks"), item("red_chili"));
    let a = thread(&stick, &beef, 4, "").expect("木棍穿牛肉块");
    assert_eq!(short(&Some(a.clone())), Some(("unfinished_skewer", 1)));
    let b = thread(&a, &chili, 5, "").unwrap();
    let c = thread(&b, &beef, 6, "").unwrap();
    assert_eq!(short(&Some(c.clone())), Some(("raw_beef_skewer", 1)));
    assert_eq!(rec(&c).ings.len(), 3);
    assert!(is_raw(&c));
    assert_eq!(cooked_of(c.name()), Some("kaleidoscope_grilling:grilled_beef_skewer"));
    assert_eq!(split(&c).unwrap().len(), 4);
    // 不在哪个配方里的东西穿不上
    assert!(thread(&stick, &item("dirt"), 4, "").is_none());
    // 三块乱穿 = 秘制串
    let d = thread(&stick, &chili, 4, "").unwrap();
    let d = thread(&d, &chili, 4, "").unwrap();
    let d = thread(&d, &chili, 4, "Player").unwrap();
    assert_eq!(short(&Some(d.clone())), Some(("secret_skewer", 1)));
    assert_eq!(rec(&d).maker, "Player");
    // 热的：按 100 刻往下取整
    let mut e = item("grilled_beef_skewer");
    set_hot(&mut e, 2050);
    assert!(is_hot(&e, 1000) && !is_hot(&e, 2000));
    assert!(rec::clear_expired(&mut e, 2000));
    assert_eq!(e, item("grilled_beef_skewer"), "凉了就和普通的一样");
}

/// 场景「副手穿、潜行拆」
#[test]
fn 副手穿和拆() {
    let mut r = Rig::new();
    r.g.inv.offhand = st("stick", 2);
    // 收回来的木棍落在第一个空格，别落进手里
    r.g.inv.selected = 8;
    for name in ["beef_chunks", "red_chili", "beef_chunks"] {
        r.use_item(st(name, 1));
        r.run(5);
        assert_eq!(short(&r.held()), None, "{name} 应用掉了");
    }
    let all = |r: &Rig| {
        let mut m = r.loose();
        if let Some((n, k)) = short(&r.g.inv.offhand) {
            *m.entry(n).or_insert(0) += k as u32;
        }
        m
    };
    let got = all(&r);
    assert_eq!((got.get("raw_beef_skewer"), got.get("stick")), (Some(&1), Some(&1)), "{got:?}");
    // 拆：三块料加一根木棍
    r.sweep();
    let whole = thread(&thread(&thread(&item("stick"), &item("beef_chunks"), 4, "").unwrap(), &item("red_chili"), 4, "").unwrap(), &item("beef_chunks"), 4, "").unwrap();
    r.g.inv.offhand = Some(whole);
    r.sneak(true);
    r.g.act(game::Action::UseItem, &mut r.w);
    r.run(2);
    let got = all(&r);
    assert_eq!((got.get("beef_chunks"), got.get("red_chili"), got.get("stick")), (Some(&2), Some(&1), Some(&1)), "{got:?}");
}

fn pot_of(n: u16, ty: u8) -> Slot {
    Some(oil_pot(item("oil_pot"), n, ty))
}

/// 一瓶摇匀的调料，除了三样底料再加 `more`。
fn spices(more: &[&str]) -> Slot {
    let season = spice::BASE.iter().chain(more).map(|s| s.to_string()).collect();
    Some(rec::put(item("special_seasoning"), &Rec { season, ..Rec::default() }))
}

/// 点着的烤架上放好三串生牛肉串。
fn loaded(r: &mut Rig) -> IVec3 {
    let p = r.put(block("grill"), [3, 64, 0]);
    assert_eq!(short(&r.click(p, st("raw_beef_skewer", 3), false)), Some(("raw_beef_skewer", 3)), "没点着放不上");
    r.click(p, st("flint_and_steel", 1), false);
    assert!(on(r.at(p), "lit"));
    assert!((0..3).all(|_| r.click(p, st("raw_beef_skewer", 1), false).is_none()));
    assert_eq!(short(&r.click(p, st("raw_beef_skewer", 1), false)), Some(("raw_beef_skewer", 1)), "一次烤三串");
    p
}

fn flip(r: &mut Rig, p: IVec3, n: usize) {
    for _ in 0..n {
        r.click(p, None, false);
        r.run(21);
    }
}

/// 场景「烤三串」：刷油、翻四下（两下之间隔 20 刻）、撒料、拿走；潜行全拿。
#[test]
fn 烤三串() {
    let mut r = Rig::new();
    let p = loaded(&mut r);
    assert_eq!(oil_of(&r.click(p, pot_of(2, 1), false).unwrap()).0, 2, "三串要三份油");
    assert_eq!(oil_of(&r.click(p, pot_of(10, 2), false).unwrap()), (7, 2));
    r.click(p, None, false);
    r.click(p, None, false);
    assert_eq!(r.g.lv.entities[&p].data[0] >> 8, 1, "冷却里翻不动");
    r.run(21);
    flip(&mut r, p, 3);
    assert_eq!((r.g.lv.entities[&p].data[0] & 15, r.g.lv.entities[&p].data[0] >> 8), (2, 4), "翻够四下应等着撒料");
    // 没撒料拿不走
    assert!(r.click(p, None, false).is_none());
    let left = r.click(p, spices(&["redstone"]), false).expect("调料瓶还在");
    assert_eq!(spice::left(&left), 13);
    r.sweep();
    assert_eq!(short(&r.click(p, None, false)), Some(("grilled_beef_skewer", 1)));
    let s = r.held().unwrap();
    let now = r.g.lv.time;
    assert!(rec(&s).hot > now + 11800 && rec(&s).hot <= now + 12000, "秘制辣椒油热 12000 刻：{} / {now}", rec(&s).hot);
    assert_eq!(rec(&s).season.len(), 4);
    r.sweep();
    r.click(p, None, true);
    assert_eq!(r.loose().get("grilled_beef_skewer"), Some(&2), "潜行应全拿：{:?}", r.loose());
}

/// 场景「烤糊」
#[test]
fn 烤糊() {
    let mut r = Rig::new();
    let p = loaded(&mut r);
    r.run(810);
    r.sweep();
    assert_eq!(short(&r.click(p, None, false)), Some(("dark_grilling", 1)));
    r.sweep();
    r.run(410);
    let coal = r.loose().get("charcoal").copied().unwrap_or(0);
    assert!((1..=2).contains(&coal), "再放着应成木炭：{:?}", r.loose());
    assert_eq!(r.slot(p, 1), None);
}

/// 场景「半生不熟拆掉」
#[test]
fn 半生不熟拆掉() {
    let mut r = Rig::new();
    let p = loaded(&mut r);
    r.click(p, pot_of(3, 1), false);
    r.sweep();
    r.smash(p);
    assert_eq!(r.loose().get("mysterious_skewer"), Some(&3), "{:?}", r.loose());
}

/// 压 `n` 下铁砧。
fn press(r: &mut Rig, p: IVec3, n: usize) {
    for _ in 0..n {
        r.click(p, st("anvil", 1), false);
        r.run(11);
    }
}

/// 场景「榨油」：四块油饼，铁砧四下，旁边的大缸多 4 桶菜籽油，吐四块油渣。
#[test]
fn 榨油() {
    let mut r = Rig::new();
    let p = r.put(block("oil_press"), [3, 64, 0]);
    r.click(p, st("oil_cake", 3), false);
    press(&mut r, p, 1);
    assert_eq!(r.g.lv.entities[&p].data[1], 0, "不满四块压不了");
    for _ in 0..3 {
        r.click(p, st("oil_cake", 1), false);
    }
    assert_eq!(num(r.at(p), "cake_count"), 4);
    press(&mut r, p, 4);
    r.run(12);
    // 没有大缸就等着
    assert_eq!(r.g.lv.entities[&p].data[3], 1);
    let vat = r.put(block("big_vat"), [5, 64, 0]);
    r.edit(|e| _ = e.entity(vat));
    r.sweep();
    r.click(p, None, false);
    r.run(1);
    assert_eq!(r.g.lv.entities[&vat].data[..2], [4000, 2]);
    assert_eq!(r.g.lv.entities[&p].data, [0; 4]);
    assert_eq!(r.loose().get("oil_residue"), Some(&4), "{:?}", r.loose());
}

/// 场景「大缸」
#[test]
fn 大缸() {
    let mut r = Rig::new();
    let p = r.put(block("big_vat"), [3, 64, 0]);
    for _ in 0..8 {
        assert_eq!(short(&r.click(p, st("canola_oil_bucket", 1), false)), Some(("bucket", 1)));
    }
    assert_eq!(short(&r.click(p, st("canola_oil_bucket", 1), false)), Some(("canola_oil_bucket", 1)), "8 桶就满了");
    assert_eq!(short(&r.click(p, st("water_bucket", 1), false)), Some(("water_bucket", 1)), "不能混着装");
    assert_eq!(oil_of(&r.click(p, pot_of(0, 0), false).unwrap()), (64, 1), "油壶一次舀满");
    assert_eq!(r.g.lv.entities[&p].data[..2], [0, 0]);
}

/// 场景「油桶倒进油壶」
#[test]
fn 油桶倒进油壶() {
    let mut r = Rig::new();
    let p = r.put(block("oil_pot"), [3, 64, 0]);
    assert_eq!(short(&r.click(p, st("secret_chili_oil_bucket", 1), false)), Some(("bucket", 1)));
    assert_eq!((r.prop(p, "grilling_oil"), r.g.lv.entities[&p].data[0]), (Some("secret_chili"), 8));
    assert_eq!(short(&r.click(p, st("oil", 1), false)), Some(("oil", 1)), "装着别的油不收动物油");
    // 副手拿着油壶，主手一桶
    r.g.inv.offhand = pot_of(8, 1);
    r.use_item(st("canola_oil_bucket", 1));
    r.run(1);
    assert_eq!(r.g.inv.offhand.map(|s| oil_of(&s)), Some((16, 1)));
}

// ---- 厨具架 ----

/// 架子：第 0 格油壶、第 5 格打火石。
fn rack(r: &mut Rig) -> IVec3 {
    let p = r.put(block("advanced_rack"), [1, 64, -1]);
    r.edit(|e| {
        let b = e.entity(p);
        b.items.resize(18, None);
        b.items[0] = pot_of(5, 0);
        b.items[5] = st("flint_and_steel", 1);
    });
    p
}

/// 场景「快捷换」：拿到手上，手上原来的进背包；再换回来放回原格。
#[test]
fn 快捷换() {
    let mut r = Rig::new();
    let p = rack(&mut r);
    r.hold(st("stone", 3), false);
    r.ask(Ask::Swap(p.to_array(), 5));
    assert_eq!(short(&r.held()), Some(("flint_and_steel", 1)));
    assert_eq!(r.loose().get("stone"), Some(&3), "手上的应进背包");
    assert_eq!(r.slot(p, 5), None);
    assert_eq!(memory(&r.g.player).0[r.g.inv.selected], Some((p.to_array(), 5)));
    r.ask(Ask::Swap(p.to_array(), 0));
    assert_eq!(short(&r.held()), Some(("oil_pot", 1)));
    assert_eq!(r.slot(p, 5), Some(("flint_and_steel", 1)), "应还回原格");
}

/// 场景「全收回去、忘掉一格」
#[test]
fn 全收回去() {
    let mut r = Rig::new();
    let p = rack(&mut r);
    r.ask(Ask::Swap(p.to_array(), 5));
    r.ask(Ask::Deposit(p.to_array()));
    assert_eq!((short(&r.held()), r.slot(p, 5)), (None, Some(("flint_and_steel", 1))));
    r.ask(Ask::Swap(p.to_array(), 5));
    r.ask(Ask::Forget(p.to_array(), 5));
    assert_eq!(r.slot(p, 14), None, "过滤应忘掉了");
}

/// 场景「离得太远」：8 格以外、不是架子的都不理。
#[test]
fn 离得太远() {
    let mut r = Rig::new();
    let p = rack(&mut r);
    r.g.player.pos = DVec3::new(20.5, 64.0, 0.5);
    for (at, k) in [(p, 5), (IVec3::new(20, 64, 0), 0), (p, 200)] {
        r.ask(Ask::Swap(at.to_array(), k));
        assert_eq!(short(&r.held()), None);
    }
    assert_eq!(r.slot(p, 5), Some(("flint_and_steel", 1)));
}

/// 场景「热菜并到一起」：按件数平均剩下的热度。
#[test]
fn 热菜并到一起() {
    let mut r = Rig::new();
    r.g.lv.time = 1000;
    let hot = |n: u8, until| {
        let mut s = st("grilled_beef_skewer", n).unwrap();
        set_hot(&mut s, until);
        Some(s)
    };
    r.g.inv.items[3] = hot(1, 2000);
    r.g.inv.carried = hot(3, 6000);
    r.ask(Ask::Merge(3));
    let s = r.g.inv.items[3].clone().unwrap();
    // (1000×1 + 5000×3) / 4 = 4000
    assert_eq!((s.count, rec(&s).hot), (4, 5000));
    assert_eq!(r.g.inv.carried, None);
    // 凉的不和热的并
    r.g.inv.carried = st("grilled_beef_skewer", 1);
    r.ask(Ask::Merge(3));
    assert_eq!(short(&r.g.inv.carried), Some(("grilled_beef_skewer", 1)));
}

/// 场景「热着吃」：撒的红石给速度；凉了就没有。
#[test]
fn 热着吃() {
    for hot in [true, false] {
        let mut r = Rig::new();
        r.g.player.vitals.food = 5;
        let mut s = rec::put(item("grilled_beef_skewer"), &Rec { season: vec!["redstone".into()], ..Rec::default() });
        if hot {
            set_hot(&mut s, r.g.lv.time + 5000);
        }
        r.use_item(Some(s));
        r.run(120);
        assert_eq!(short(&r.held()), None, "应吃完了");
        assert!(r.g.player.vitals.food > 5);
        assert_eq!(r.g.player.vitals.has(Effect::Speed), hot);
    }
}

// ---- 种的 ----

/// 从引擎搬过来的（`grilling_pepper_and_houttuynia`）。场景「花椒树」
#[test]
fn 花椒树() {
    let mut r = Rig::new();
    for x in -3..4 {
        for z in -3..4 {
            r.put(block("grass_block"), [x, 63, z]);
        }
    }
    let p = r.put(block("pepper_sapling"), [0, 64, 0]);
    r.g.player.pos = DVec3::new(0.5, 64.0, -20.5);
    for _ in 0..60 {
        r.edit(|e| _ = e.bone_meal(p, 2));
    }
    assert_eq!(reg().block(r.at(p)).name, "kaleidoscope_grilling:pepper_log");
    let leaves: Vec<IVec3> = (-1..2).flat_map(|x| (-1..2).flat_map(move |z| (64..70).map(move |y| IVec3::new(x, y, z)))).filter(|q| reg().block(r.at(*q)).name == "kaleidoscope_grilling:pepper_leaves").collect();
    assert!(leaves.len() >= 9, "{}", leaves.len());
    // 挂着花椒的点一下摘下来
    let q = leaves[0];
    let id = withb(r.at(q), "has_pepper", true);
    r.put(id, q.to_array());
    r.click(q, None, false);
    r.run(1);
    assert_eq!(r.prop(q, "has_pepper"), Some("false"));
    assert!(r.loose().get("sichuan_pepper").is_some_and(|n| (1..=2).contains(n)), "{:?}", r.loose());
}

/// 场景「折耳根」：红的长大还是红的；种出来三成是红的。
#[test]
fn 折耳根() {
    let mut r = Rig::new();
    r.put(set_num(block("farmland"), "moisture", 7), [3, 63, 3]);
    let p = r.put(withb(block("houttuynia_crop"), "red_variant", true), [3, 64, 3]);
    r.edit(|e| _ = e.bone_meal(p, 2));
    assert_eq!(reg().block(r.at(p)).name, "kaleidoscope_grilling:houttuynia_crop");
    assert!(on(r.at(p), "red_variant") && num(r.at(p), "age") > 0);
    // 种在耕地上：三成是红的
    let red = (0..60).filter(|i| {
        let at = [i % 10, 64, 6 + i / 10];
        r.put(set_num(block("farmland"), "moisture", 7), [at[0], 63, at[2]]);
        let q = r.place(st("houttuynia", 1), at);
        r.prop(q, "red_variant").expect("应种上了") == "true"
    });
    let n = red.count();
    assert!((6..=32).contains(&n), "60 棵里红的 {n} 棵");
}

/// 场景「剥花椒木」
#[test]
fn 剥花椒木() {
    let mut r = Rig::new();
    let p = r.put(block("pepper_log"), [3, 64, 0]);
    let axe = r.click(p, st("iron_axe", 1), false).unwrap();
    r.run(1);
    assert_eq!(reg().block(r.at(p)).name, "stripped_oak_log");
    assert_eq!(r.held().map_or(axe.damage, |s| s.damage), 1);
}

// ---- 掉落 ----

const CROPS: [&str; 3] = ["canola_seeds", "sweet_potato", "onion"];

fn extra(drops: &[BTreeMap<&'static str, u32>]) -> [u32; 3] {
    CROPS.map(|c| drops.iter().filter_map(|m| m.get(c)).sum())
}

/// kaleidoscope-drops / 草帽割草 / 戴草帽挖很多次
#[test]
fn 戴草帽挖很多次() {
    for hat in ["straw_hat", "straw_hat_flower"] {
        let drops = Rig::new().mow(12345, st(hat, 1), "short_grass", 800, GameMode::Survival);
        for (i, m) in drops.iter().enumerate() {
            for c in CROPS {
                assert!(m.get(c).is_none_or(|n| *n <= 1), "{hat} 第 {i} 丛：{c} 每丛最多多掉 1 个：{m:?}");
            }
        }
        let e = extra(&drops);
        for (c, k) in CROPS.iter().zip(e) {
            assert!((50..=150).contains(&k), "{hat}：{c} 多掉了 {k} 次，应在 50 到 150 之间（全部 {e:?}）");
        }
    }
}

/// kaleidoscope-drops / 草帽割草 / 同种子结果一样
#[test]
fn 同种子结果一样() {
    let go = || Rig::new().mow(7, st("straw_hat", 1), "short_grass", 100, GameMode::Survival);
    let (a, b) = (go(), go());
    assert_eq!(a, b, "两边每一丛掉出来的东西应完全一样");
    assert!(extra(&a).iter().sum::<u32>() > 0, "100 丛里应多掉过东西");
}

/// kaleidoscope-drops / 草帽割草 / 没戴草帽、创造模式、不是矮草
#[test]
fn 不该多掉的不多掉() {
    let none = |hat: Slot, grass: &str, mode| extra(&Rig::new().mow(12345, hat, grass, 800, mode));
    assert_eq!(none(None, "short_grass", GameMode::Survival), [0; 3]);
    assert_eq!(none(st("straw_hat", 1), "short_grass", GameMode::Creative), [0; 3]);
    assert_eq!(none(st("straw_hat", 1), "tall_grass", GameMode::Survival), [0; 3]);
}

/// 场景「厨刀宰鸡宰牛」
#[test]
fn 厨刀宰鸡宰牛() {
    for (kind, what) in [(Kind::Chicken, "chicken_wing"), (Kind::Cow, "raw_cow_offal")] {
        let got = Rig::new().kill(kind, st("iron_kitchen_knife", 1));
        assert!(got.get(what).is_some_and(|n| (1..=2).contains(n)), "{got:?}");
        assert_eq!(Rig::new().kill(kind, st("iron_sword", 1)).get(what), None);
    }
}

/// 场景「合成后剩下的」（mod-item-actions）：三根折耳根拌一壶特级辣椒油，油壶还回来，少两份油。
#[test]
fn 凉拌折耳根() {
    let mut r = Rig::new();
    r.g.open_own();
    for i in 0..3 {
        r.g.inv.carried = st("houttuynia", 1);
        r.slot_click(SlotRef::Craft(i), 0);
    }
    r.g.inv.carried = pot_of(5, 3);
    r.slot_click(SlotRef::Craft(3), 0);
    assert_eq!(short(&r.g.menu.result), Some(("cold_houttuynia", 1)));
    r.slot_click(SlotRef::Result, 0);
    assert_eq!(short(&r.g.inv.carried), Some(("cold_houttuynia", 1)));
    assert_eq!(r.g.inv.craft[..3], [const { None }; 3]);
    assert_eq!(r.g.inv.craft[3].clone().map(|s| oil_of(&s)), Some((3, 3)));
}

/// 场景「在叶子里走不快」（mod-block-physics）：花椒叶绊脚、扎人。
#[test]
fn 花椒叶扎人() {
    let mut r = Rig::new();
    let p = r.put(withb(set_num(block("pepper_leaves"), "distance", 1), "persistent", true), [0, 64, -3]);
    r.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    r.run(45);
    assert!(r.g.player.vitals.health < 20.0, "应扎了一下");
}

/// 场景「分两类的架子」（mod-menus）：前五格只收调料，后四格只收厨具。
#[test]
fn 分两类的架子() {
    let mut r = Rig::new();
    let p = r.put(block("advanced_rack"), [3, 64, 3]);
    r.edit(|e| e.entity(p).items.resize(18, None));
    r.click(p, None, false);
    // 界面由服务端照右键的事件打开，这里替它做
    let menu = r.g.hands_on.events.iter().find_map(|e| if let game::interact::Event::Open(m) = e { Some(*m) } else { None }).expect("右键应打开架子");
    let state = r.at(p);
    r.g.open_menu(menu, state, &mut r.w);
    for (what, slot, goes) in [("stone", 0, false), ("stone", 5, false), ("flint_and_steel", 0, false), ("flint_and_steel", 5, true)] {
        r.g.inv.carried = st(what, 1);
        r.slot_click(SlotRef::Box(slot), 0);
        assert_eq!(r.g.inv.carried.is_none(), goes, "{what} 放第 {slot} 格");
    }
    assert_eq!(r.slot(p, 5), Some(("flint_and_steel", 1)));
}

/// 场景「点了没反应的方块」（mod-events）：点石头照样穿一块；点会打开界面的箱子不穿。
#[test]
fn 点着方块穿串() {
    let mut r = Rig::new();
    let stone = r.put(block("stone"), [3, 64, 3]);
    let chest = r.put(block("chest"), [6, 64, 3]);
    r.g.inv.offhand = st("stick", 1);
    assert_eq!(short(&r.click(chest, st("beef_chunks", 1), false)), Some(("beef_chunks", 1)), "箱子那次不该穿");
    r.click(stone, st("beef_chunks", 1), false);
    r.run(1);
    assert_eq!(r.held(), None, "石头那次应穿上");
    assert_eq!(short(&r.g.inv.offhand), Some(("unfinished_skewer", 1)));
}
