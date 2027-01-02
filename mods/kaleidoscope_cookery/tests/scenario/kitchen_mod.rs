//! kaleidoscope-cookery：森罗厨房（`specs/kaleidoscope-cookery`）。

use crate::rig::*;
use game::menu::SlotRef;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use kaleidoscope_cookery::hand::{num, on, pack, set_num, withb};
use kaleidoscope_cookery::lunch;
use kaleidoscope_cookery::net::Ask;
use kaleidoscope_cookery::recipes::{self, Tool};
use kaleidoscope_cookery::stove::{oil_of, oil_pot, oily};
use kaleidoscope_cookery::table::TABLE;
use modapi::{Effect, Slot, Stack};
use sim::mob::Kind;
use sim::player::GameMode;
use sim::vitals::Cause;
use std::collections::BTreeMap;
use world::{AIR, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"kaleidoscope_cookery"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"kaleidoscope_cookery"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.name.starts_with(NS)), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.name.starts_with(NS)), "引擎自己的注册表里不应有它的物品");
    assert_eq!(Effect::parse("satiated_shield"), None);
}

/// 场景「装上」：表里的方块、物品都注册了，每样厨具都有配方，配方的料和成品都认得。
#[test]
fn 装上() {
    install();
    assert_eq!((TABLE.blocks.len(), TABLE.items.len()), (121, 208));
    for b in &TABLE.blocks {
        assert!(reg().default_of(&format!("{NS}{}", b.name)).is_some(), "没有方块 {}", b.name);
    }
    for i in &TABLE.items {
        st(&i.name, 1);
    }
    for tool in [Tool::Pot, Tool::Stockpot, Tool::Steamer, Tool::Millstone, Tool::Board, Tool::Teapot] {
        let mut n = 0;
        for r in recipes::all(tool) {
            assert!(!r.outs.is_empty() && r.ins.iter().all(|i| !i.is_empty()), "{tool:?} 第 {n} 条配方有认不得的东西");
            n += 1;
        }
        assert!(n > 0, "{tool:?} 一条配方也没有");
    }
    for e in ["flatulence", "tundra_strider", "warmth", "satiated_shield", "vigor", "sulfur", "mustard", "preservation", "hinder", "projectile_dodge", "instant_smelting", "vitality"] {
        effect(e);
    }
    assert_eq!(sim::rules::rules().fuel(st("oil", 1).unwrap().id), 1600, "油能烧");
}

/// 菜刀、镰刀是 `SwordItem`：打一下 1 点、挖一块 2 点；锅铲是 `ShovelItem`，反过来。
#[test]
fn 掉几点耐久() {
    install();
    let knives = ["diamond_kitchen_knife", "gold_kitchen_knife", "iron_kitchen_knife"].map(|n| (n, 1, 2));
    let want = [&knives[..], &[("kitchen_shovel", 2, 1), ("netherite_kitchen_knife", 1, 2), ("sickle", 1, 2)]].concat();
    assert_eq!(modtest::wearing("kaleidoscope_cookery"), want);
}

/// 点着的炉灶上摆一个 `what`。
fn on_fire(r: &mut Rig, what: &str) -> IVec3 {
    r.put(withb(block("stove"), "lit", true), [3, 64, 0]);
    r.put(block(what), [3, 65, 0])
}

/// 场景「点火和灭火」
#[test]
fn 点火和灭火() {
    let mut r = Rig::new();
    let p = r.put(block("stove"), [3, 64, 0]);
    assert!(!on(r.at(p), "lit"));
    let s = r.click(p, st("flint_and_steel", 1), false).unwrap();
    assert!(on(r.at(p), "lit"));
    assert_eq!(s.damage, 1, "打火石应少了耐久");
    r.click(p, st("kitchen_shovel", 1), false);
    assert!(!on(r.at(p), "lit"), "铲子应能灭火");
}

/// 往锅里刷油、放三块生牛肉，翻 `stir` 下。
fn fry(r: &mut Rig, stir: usize) -> IVec3 {
    let p = on_fire(r, "pot");
    assert_eq!(short(&r.click(p, st("beef", 1), false)), Some(("beef", 1)), "没刷油放不进去");
    assert!(r.click(p, st("oil", 1), false).is_none(), "油应用掉了");
    assert!(on(r.at(p), "has_oil"));
    for i in 0..3 {
        assert!(r.click(p, st("beef", 1), false).is_none());
        assert_eq!(r.slot(p, i), Some(("beef", 1)));
    }
    // 头一下是开炒，后面的才算翻
    for _ in 0..=stir {
        r.click(p, st("kitchen_shovel", 1), false);
    }
    p
}

/// 场景「炒菜」
#[test]
fn 炒菜() {
    let mut r = Rig::new();
    let p = fry(&mut r, 3);
    r.run(150);
    assert_eq!(r.g.lv.entities[&p].data[0], 1, "还没炒好");
    r.run(60);
    assert_eq!(r.g.lv.entities[&p].data[0], 2, "200 刻应炒好了");
    r.sweep();
    r.click(p, st("kitchen_shovel", 1), true);
    // 潜行时走的是铲子自己的反应，给的东西下一刻才到
    r.run(1);
    assert_eq!(r.loose().get("cooked_beef"), Some(&3), "{:?}", r.loose());
    assert!(!on(r.at(p), "has_oil"), "盛走以后锅是空的");
}

/// 场景「要碗的菜」
#[test]
fn 要碗的菜() {
    let mut r = Rig::new();
    let p = on_fire(&mut r, "pot");
    r.click(p, st("oil", 1), false);
    for name in ["beef", "beef", "beef", "red_chili", "red_chili", "red_chili"] {
        r.click(p, st(name, 1), false);
    }
    for _ in 0..4 {
        r.click(p, st("kitchen_shovel", 1), false);
    }
    r.run(210);
    r.sweep();
    r.click(p, st("kitchen_shovel", 1), true);
    assert_eq!(r.loose().get("braised_beef"), None, "没有碗盛不出来");
    r.click(p, st("bowl", 1), false);
    assert_eq!(r.loose().get("braised_beef"), Some(&1), "{:?}", r.loose());
    assert_eq!(r.loose().get("bowl"), None, "碗应用掉了");
}

/// 场景「没翻够」
#[test]
fn 没翻够() {
    let mut r = Rig::new();
    let p = fry(&mut r, 1);
    r.run(210);
    r.sweep();
    r.click(p, st("bowl", 1), false);
    assert_eq!(r.loose().get("suspicious_stir_fry"), Some(&1), "{:?}", r.loose());
}

/// 场景「炒糊了」
#[test]
fn 炒糊了() {
    let mut r = Rig::new();
    let p = fry(&mut r, 3);
    r.run(210 + 800);
    assert_eq!(r.g.lv.entities[&p].data[0], 3, "放着不管应糊了");
    r.sweep();
    r.run(400);
    let coal = r.loose().get("charcoal").copied().unwrap_or(0);
    assert!((1..=3).contains(&coal), "应剩几块木炭：{:?}", r.loose());
    assert_eq!(r.g.lv.entities[&p].data[0], 0);
}

/// 场景「没有火」
#[test]
fn 没有火() {
    let mut r = Rig::new();
    let p = r.put(block("pot"), [3, 65, 0]);
    assert_eq!(short(&r.click(p, st("oil", 1), false)), Some(("oil", 1)), "下面没有火刷不了油");
    assert!(!on(r.at(p), "has_oil"));
}

/// 场景「炖一锅饭」
#[test]
fn 炖一锅饭() {
    let mut r = Rig::new();
    let p = on_fire(&mut r, "stockpot");
    assert_eq!(short(&r.click(p, st("water_bucket", 1), false)), Some(("bucket", 1)));
    assert!(r.click(p, st("rice", 1), false).is_none());
    r.run(200);
    assert_eq!(r.g.lv.entities[&p].data[0], 1, "没盖盖子不炖");
    assert!(r.click(p, st("stockpot_lid", 1), false).is_none());
    assert!(on(r.at(p), "has_lid"));
    r.run(110);
    assert_eq!(r.g.lv.entities[&p].data[0], 3, "100 刻应炖好了");
    assert_eq!(short(&r.click(p, None, false)), Some(("stockpot_lid", 1)), "空手揭盖，盖子到手里");
    r.sweep();
    r.click(p, st("bowl", 1), false);
    assert_eq!(r.loose().get("cooked_rice"), Some(&1), "{:?}", r.loose());
    assert_eq!(r.g.lv.entities[&p].data[0], 0, "盛完应空了");
}

/// 场景「对不上配方的汤」
#[test]
fn 对不上配方的汤() {
    let mut r = Rig::new();
    let p = on_fire(&mut r, "stockpot");
    r.click(p, st("water_bucket", 1), false);
    r.click(p, st("dirt", 1), false);
    r.click(p, st("stockpot_lid", 1), false);
    r.run(320);
    r.click(p, None, false);
    r.sweep();
    r.click(p, st("bowl", 1), false);
    // 引擎还没有谜之炖菜，拿蘑菇煲顶着
    let stew = if Stack::named("suspicious_stew", 1).is_some() { "suspicious_stew" } else { "mushroom_stew" };
    assert_eq!(r.loose().get(stew), Some(&1), "{:?}", r.loose());
}

/// 场景「蒸馒头」：半个蒸笼 4 格，盖上盖子才蒸；叠成整个是 8 格。
#[test]
fn 蒸馒头() {
    let mut r = Rig::new();
    let p = on_fire(&mut r, "steamer");
    assert!(on(r.at(p), "half"), "放一个是半个");
    assert_eq!(short(&r.click(p, st("raw_dough", 6), false)), Some(("raw_dough", 2)), "半个只放得下 4 个");
    assert!(r.click(p, st("steamer", 1), false).is_none());
    assert!(!on(r.at(p), "half"), "再放一个叠成整个");
    assert!(r.click(p, st("raw_dough", 2), false).is_none(), "上层还放得下");
    r.click(p, None, true);
    assert!(on(r.at(p), "has_lid"));
    r.run(1100);
    assert_eq!(r.slot(p, 0), Some(("raw_dough", 1)), "1200 刻才好");
    r.run(120);
    for i in 0..6 {
        assert_eq!(r.slot(p, i), Some(("mantou", 1)), "第 {i} 格");
    }
    r.sweep();
    r.click(p, None, true);
    r.click(p, None, false);
    assert_eq!(r.loose().get("mantou"), Some(&6), "{:?}", r.loose());
}

/// 场景「牛拉磨」
#[test]
fn 牛拉磨() {
    let mut r = Rig::new();
    let p = r.place(st("millstone", 1), [4, 64, 4]);
    let parts = (-1..=1).flat_map(|x| (-1..=1).map(move |z| p + IVec3::new(x, 0, z))).filter(|q| reg().block(r.at(*q)).name == "kaleidoscope_cookery:millstone").count();
    assert_eq!(parts, 9, "石磨应占 3×3");
    assert_eq!(r.prop(p, "part"), Some("center"));
    // 没有牲口拉着不磨
    assert_eq!(short(&r.click(p, st("wheat", 10), false)), Some(("wheat", 2)), "一次磨 8 个");
    let was = r.g.lv.entities[&p].data[0];
    r.run(40);
    assert_eq!(r.g.lv.entities[&p].data[0], was, "没有牲口不应动");
    r.g.player.pos = DVec3::new(0.5, 64.0, -20.5);
    r.g.mobs.spawn(Kind::Cow, p.as_dvec3() + DVec3::new(0.5, 1.5, 0.5), false, false);
    r.sweep();
    r.run(40);
    assert_eq!(r.g.lv.entities[&p].data[3], 1, "踩上去应拴住了");
    r.run(400);
    assert_eq!(r.loose().get("flour"), Some(&8), "{:?}", r.loose());
    assert_eq!(r.slot(p, 0), None);
}

/// 场景「切菜」
#[test]
fn 切菜() {
    let mut r = Rig::new();
    let p = r.put(block("chopping_board"), [3, 64, 0]);
    assert!(r.click(p, st("raw_dough", 1), false).is_none());
    for _ in 0..4 {
        r.click(p, st("iron_kitchen_knife", 1), false);
    }
    r.run(1);
    assert_eq!(r.loose().get("raw_noodles"), None, "切够了还要再点一下");
    r.click(p, None, false);
    r.run(1);
    assert_eq!(r.loose().get("raw_noodles"), Some(&3), "{:?}", r.loose());
}

/// 场景「油壶」
#[test]
fn 油壶() {
    let mut r = Rig::new();
    let p = r.put(block("oil_pot"), [3, 64, 0]);
    for _ in 0..4 {
        assert!(r.click(p, st("oil", 64), false).is_none());
    }
    assert_eq!(short(&r.click(p, st("oil", 64), false)), Some(("oil", 64)), "满 256 灌不进");
    assert_eq!(short(&r.click(p, None, false)), Some(("oil", 64)));
    // 装着油的壶往锅里刷，少一份
    let pan = on_fire(&mut r, "pot");
    let pot = oil_pot(st("oil_pot", 1).unwrap(), 5, 0);
    let left = r.click(pan, Some(pot), false).expect("油壶还在");
    assert_eq!(oil_of(&left), (4, 0));
    assert!(on(r.at(pan), "has_oil"));
}

/// 场景「搪瓷盆和铲子」
#[test]
fn 搪瓷盆和铲子() {
    let mut r = Rig::new();
    let p = r.put(withb(block("enamel_basin"), "has_lid", false), [3, 64, 0]);
    assert!(r.click(p, st("oil", 3), false).is_none());
    assert_eq!(num(r.at(p), "oil_count"), 3);
    let s = r.click(p, st("kitchen_shovel", 1), false).unwrap();
    assert!(oily(&s), "铲子应蘸上油");
    assert_eq!(num(r.at(p), "oil_count"), 2);
    let pan = on_fire(&mut r, "pot");
    let s = r.click(pan, Some(s), false).unwrap();
    assert!(!oily(&s) && on(r.at(pan), "has_oil"), "油应刷到锅里");
}

/// 场景「一口一口吃」
#[test]
fn 一口一口吃() {
    let mut r = Rig::new();
    let p = r.put(block("fondant_pie"), [3, 64, 0]);
    r.g.player.vitals.food = 0;
    r.g.player.vitals.saturation = 0.0;
    r.click(p, None, false);
    assert_eq!(num(r.at(p), "bites"), 1);
    // 饥饿值和效果是命令，下一刻才算上
    r.run(1);
    assert_eq!(r.g.player.vitals.food, 5);
    assert!(r.has("satiated_shield"), "应带上饱腹代偿");
    for _ in 0..12 {
        r.click(p, None, false);
    }
    assert_eq!(r.at(p), AIR, "吃光了再点一下应收走盘子");
}

/// 场景「种番茄」
#[test]
fn 种番茄() {
    let mut r = Rig::new();
    r.put(block("farmland"), [3, 63, 0]);
    let p = r.place(st("tomato_seed", 1), [3, 64, 0]);
    assert_eq!(reg().block(r.at(p)).name, "kaleidoscope_cookery:tomato_crop");
    for _ in 0..30 {
        r.click(p, st("bone_meal", 1), false);
    }
    let full = reg().block(r.at(p));
    assert_eq!(full.name, "kaleidoscope_cookery:tomato_crop");
    assert_eq!(num(r.at(p), "age"), 7, "30 份骨粉应催熟了");
    r.sweep();
    r.smash(p);
    assert!(r.loose().get("tomato").is_some_and(|n| *n > 0), "{:?}", r.loose());
}

// ---- 便当袋 ----

fn bag(items: &[Slot]) -> Slot {
    Some(pack(st("transmutation_lunch_bag", 1).unwrap(), items))
}

fn inside(s: &Slot) -> Vec<(&'static str, u8)> {
    lunch::items(&s.clone().expect("袋子还在")).iter().filter_map(short).collect()
}

/// 场景「装便当」
#[test]
fn 装便当() {
    install();
    let mut items = vec![None; lunch::SLOTS];
    assert_eq!(lunch::add(&mut items, st("bread", 10).unwrap()), 10);
    assert_eq!(lunch::add(&mut items, st("stone", 10).unwrap()), 0, "吃不了的装不进");
    assert_eq!(lunch::add(&mut items, st("transmutation_lunch_bag", 1).unwrap()), 0, "袋子不能套袋子");
    assert_eq!(short(&lunch::take(&mut items)), Some(("bread", 10)));
}

/// 场景「吃到饱」
#[test]
fn 吃到饱() {
    let mut r = Rig::new();
    r.g.player.vitals.food = 6;
    r.use_item(bag(&[st("bread", 10)]));
    r.run(80);
    assert_eq!(r.g.player.vitals.food, 20);
    // 5 点一个：吃 3 个到 20 就停
    assert_eq!(inside(&r.held()), [("bread", 7)]);
}

/// 场景「倒空便当袋」：潜行挥一下全倒回背包；站着不倒。
#[test]
fn 倒空便当袋() {
    let mut r = Rig::new();
    r.hold(bag(&[st("bread", 10), st("apple", 3)]), false);
    r.ask(Ask::Empty);
    assert_eq!(inside(&r.held()).len(), 2, "没潜行不倒");
    r.sneak(true);
    r.ask(Ask::Empty);
    assert_eq!(inside(&r.held()), []);
    assert_eq!((r.loose().get("bread"), r.loose().get("apple")), (Some(&10), Some(&3)), "{:?}", r.loose());
}

/// 从引擎搬过来的：潜行按住左键挖方块，袋子倒空了，方块照挖。
#[test]
fn 倒空便当袋再挖() {
    let mut r = Rig::new();
    let p = r.put(block("dirt"), [3, 64, 0]);
    r.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, -1.5);
    r.hold(bag(&[st("bread", 10)]), true);
    r.g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos: p, direction: IVec3::Y }, &mut r.w);
    r.ask(Ask::Empty);
    assert_eq!(inside(&r.held()), []);
    r.run(40);
    assert_eq!(r.at(p), AIR, "倒空以后应接着挖");
    assert_eq!(short(&r.held()), Some(("transmutation_lunch_bag", 1)));
}

/// 场景「扔包子」
#[test]
fn 扔包子() {
    let mut r = Rig::new();
    r.hold(st("baozi", 3), true);
    r.ask(Ask::Throw);
    assert_eq!(short(&r.held()), Some(("baozi", 2)));
    r.sneak(false);
    r.ask(Ask::Throw);
    assert_eq!(short(&r.held()), Some(("baozi", 2)), "没潜行不扔");
}

// ---- 效果 ----

/// 场景「饱腹代偿」
#[test]
fn 饱腹代偿() {
    let mut r = Rig::new();
    r.g.player.affect(effect("satiated_shield"), 200, 0);
    r.run(1);
    let (health, tired) = (r.g.player.vitals.health, r.g.player.vitals.exhaustion);
    r.g.player.hurt(Cause::Cactus, 4.0);
    assert_eq!(r.g.player.vitals.health, health, "伤害应全挡掉");
    r.run(1);
    let v = &r.g.player.vitals;
    // 挡 4 点扣 8 点消耗：每 4 点换 1 点饱和或饥饿
    assert!(v.exhaustion > tired || v.saturation < 5.0, "应用饥饿来抵：{} / {}", v.exhaustion, v.saturation);
    let mut r = Rig::new();
    r.run(1);
    r.g.player.hurt(Cause::Cactus, 4.0);
    assert_eq!(r.g.player.vitals.health, 16.0, "没有效果照样受伤");
    // `/kill` 挡不住（`SatiatedShieldEvent` 看 `bypasses_invulnerability`）
    r.g.player.affect(effect("satiated_shield"), 200, 0);
    r.g.allow_commands = true;
    r.g.command("kill @s", &mut r.w, &|k: &str, _: &[String]| k.to_string());
    assert_eq!(r.g.player.vitals.dead.as_deref(), Some("death.attack.genericKill"));
}

/// 场景「温暖」
#[test]
fn 温暖() {
    for lit in [true, false] {
        let mut r = Rig::new();
        r.put(withb(block("stove"), "lit", lit), [2, 64, -2]);
        r.g.player.vitals.health = 10.0;
        // 不让自然回血掺进来
        r.g.player.vitals.food = 10;
        r.g.player.affect(effect("warmth"), 200, 0);
        r.run(61);
        let got = r.g.player.vitals.health;
        assert!(if lit { (12.0..=14.0).contains(&got) } else { got == 10.0 }, "炉灶点着={lit}：{got}");
    }
}

/// 场景「放屁蹿高」
#[test]
fn 放屁蹿高() {
    for has in [true, false] {
        let mut r = Rig::new();
        if has {
            r.g.player.affect(effect("flatulence"), 200, 0);
        }
        r.run(2);
        // 只按下键：玩家自己那份由走路那一步更新，按下的那一刻才看得出来
        r.g.hands_on.keys.shift = true;
        let mut top = r.g.player.pos.y;
        for _ in 0..10 {
            r.run(1);
            top = top.max(r.g.player.pos.y);
        }
        assert_eq!(top > 64.5, has, "最高到 {top}");
    }
}

/// 拿铁镐挖一块 `ore`，身上带着 `amp` 级即时熔炼（None 没有）。
fn mine(ore: &str, amp: Option<u8>, tool: &str) -> std::collections::HashMap<&'static str, u32> {
    mine_in(&mut Rig::new(), ore, amp, tool)
}

fn mine_in(r: &mut Rig, ore: &str, amp: Option<u8>, tool: &str) -> std::collections::HashMap<&'static str, u32> {
    r.sweep();
    if let Some(a) = amp {
        r.g.player.affect(effect("instant_smelting"), 6000, a);
    }
    let p = r.put(block(ore), [3, 64, 0]);
    r.dig(p, st(tool, 1));
    r.run(1);
    r.loose()
}

/// kaleidoscope-drops / 瞬间熔炼 / 铁矿变铁锭
#[test]
fn 铁矿变铁锭() {
    let got = mine("iron_ore", Some(0), "iron_pickaxe");
    assert_eq!((got.get("iron_ingot"), got.get("raw_iron")), (Some(&1), None), "{got:?}");
}

/// kaleidoscope-drops / 瞬间熔炼 / 只换前 a+1 个、等级越高换得越多
#[test]
fn 只换前几个() {
    for amp in [0u8, 2] {
        let mut seen = 0;
        // 一直用同一局，随机数才往下走
        let mut r = Rig::new();
        for _ in 0..30 {
            let got = mine_in(&mut r, "copper_ore", Some(amp), "iron_pickaxe");
            let (ingot, raw) = (got.get("copper_ingot").copied().unwrap_or(0), got.get("raw_copper").copied().unwrap_or(0));
            let k = ingot + raw;
            assert!((2..=5).contains(&k), "铜矿石掉 2～5 个：{got:?}");
            assert_eq!(ingot, k.min(amp as u32 + 1), "{amp} 级，一共 {k} 个：{got:?}");
            seen += (k > amp as u32 + 1) as u32;
        }
        assert!(seen > 0, "30 块里应遇到过换不完的");
    }
}

/// kaleidoscope-drops / 瞬间熔炼 / 不是矿不换、没有效果不换
#[test]
fn 不该换的不换() {
    let got = mine("sand", Some(0), "iron_shovel");
    assert_eq!((got.get("sand"), got.get("glass")), (Some(&1), None), "{got:?}");
    let got = mine("iron_ore", None, "iron_pickaxe");
    assert_eq!((got.get("raw_iron"), got.get("iron_ingot")), (Some(&1), None), "{got:?}");
}

// ---- 草帽、厨刀 ----

const SEEDS: [&str; 8] = ["tomato_seed", "chili_seed", "lettuce_seed", "wild_rice", "tea_seed", "beetroot_seeds", "pumpkin_seeds", "melon_seeds"];

fn extra(drops: &[BTreeMap<&'static str, u32>]) -> [u32; 8] {
    SEEDS.map(|c| drops.iter().filter_map(|m| m.get(c)).sum())
}

/// kaleidoscope-drops / 草帽割草 / 戴草帽挖很多次
#[test]
fn 戴草帽挖很多次() {
    // 八样各自先有八分之一入选，入选的里挑一样：每丛有六成五多出一样，一样平均 800 丛里 66 次
    for hat in ["straw_hat", "straw_hat_flower"] {
        let drops = Rig::new().mow(12345, st(hat, 1), "short_grass", 800, GameMode::Survival);
        for (i, m) in drops.iter().enumerate() {
            assert!(SEEDS.iter().filter_map(|c| m.get(c)).sum::<u32>() <= 1, "{hat} 第 {i} 丛最多多掉一样：{m:?}");
        }
        for (c, k) in SEEDS.iter().zip(extra(&drops)) {
            assert!((33..=100).contains(&k), "{hat}：{c} 多掉了 {k} 次");
        }
    }
}

/// kaleidoscope-drops / 草帽割草 / 同种子结果一样
#[test]
fn 同种子结果一样() {
    let go = || Rig::new().mow(7, st("straw_hat", 1), "short_grass", 100, GameMode::Survival);
    let (a, b) = (go(), go());
    assert_eq!(a, b);
    assert!(extra(&a).iter().sum::<u32>() > 0, "100 丛里应多掉过东西");
}

/// kaleidoscope-drops / 草帽割草 / 没戴草帽、创造模式、不是矮草
#[test]
fn 不该多掉的不多掉() {
    let none = |hat: Slot, grass: &str, mode| extra(&Rig::new().mow(12345, hat, grass, 800, mode));
    assert_eq!(none(None, "short_grass", GameMode::Survival), [0; 8]);
    assert_eq!(none(st("straw_hat", 1), "short_grass", GameMode::Creative), [0; 8]);
    assert_eq!(none(st("straw_hat", 1), "tall_grass", GameMode::Survival), [0; 8]);
}

/// 场景「厨刀杀猪出油」
#[test]
fn 厨刀杀猪出油() {
    let got = Rig::new().kill(Kind::Pig, st("iron_kitchen_knife", 1));
    assert!(got.get("oil").is_some_and(|n| (1..=2).contains(n)), "{got:?}");
    let got = Rig::new().kill(Kind::Pig, st("iron_sword", 1));
    assert_eq!(got.get("oil"), None, "{got:?}");
}

/// 场景「石磨拆掉」：拆哪一格都整个没了，掉一个。
#[test]
fn 石磨拆掉() {
    for d in [IVec3::ZERO, IVec3::new(1, 0, -1)] {
        let mut r = Rig::new();
        let p = r.place(st("millstone", 1), [4, 64, 4]);
        r.sweep();
        r.smash(p + d);
        for x in -1..=1 {
            for z in -1..=1 {
                assert_eq!(r.at(p + IVec3::new(x, 0, z)), AIR);
            }
        }
        assert_eq!(r.loose().get("millstone"), Some(&1), "拆 {d}：{:?}", r.loose());
    }
}

/// 场景「水果篮」：便当袋对着空果篮整袋倒进去。
#[test]
fn 便当袋倒进果篮() {
    let mut r = Rig::new();
    let p = r.put(block("fruit_basket"), [3, 64, 0]);
    let s = r.click(p, bag(&[st("apple", 5)]), false);
    assert_eq!(inside(&s), []);
    assert_eq!(r.slot(p, 0), Some(("apple", 5)));
    let s = r.click(p, s, false);
    assert_eq!(inside(&s), [("apple", 5)], "再点一下装回袋子");
    assert_eq!(r.slot(p, 0), None);
}

/// 联机物品 / 容器内容 / 套着的果篮保留格位和各自的标签。
#[test]
fn 两层果篮的内容走网络组件() {
    use kaleidoscope_cookery::hand::with_note;
    use modapi::NetworkStack;

    server::world::save::install_codecs(install());
    let 空果篮 = |标签: &str| with_note(st("fruit_basket", 1).unwrap(), "果篮标签", Some(&标签));
    let 里面 = 空果篮("里面");
    let 外面 = 空果篮("外面");
    let 苹果 = [None, st("apple", 5)];
    let 内篮 = pack(里面.clone(), &苹果);
    let 外篮 = pack(外面.clone(), &[None, Some(内篮)]);

    let 包 = server::stack::write(&外篮);
    assert!(包.components.iter().any(|(名, _)| 名.as_str() == "rust_mc:inside"), "果篮内容须进入网络组件");
    let 字节 = serde_json::to_vec(&NetworkStack(外篮)).unwrap();
    let NetworkStack(收到) = serde_json::from_slice(&字节).unwrap();
    let [None, Some(内篮)] = 收到.contents() else { panic!("外篮的第二格应是内篮") };
    assert_eq!(内篮.contents(), 苹果.as_slice(), "内篮的苹果和空格应随包到达");
    for (果篮, 空篮) in [(&收到, &外面), (内篮, &里面)] {
        assert_eq!((果篮.id, 果篮.count), (空篮.id, 空篮.count));
        assert_eq!(果篮.comps(), 空篮.comps(), "自定义数据只应保留原有标签");
    }
}

/// 菜的格子数不出圈：每种摆着吃的菜都能从头吃到尾。
#[test]
fn 每种菜都吃得完() {
    let mut r = Rig::new();
    for b in &TABLE.blocks {
        let id = block(&b.name);
        if reg().get(id, "bites").is_none() || kaleidoscope_cookery::table::bite_of(&b.name).is_none() {
            continue;
        }
        let p = r.put(set_num(id, "bites", 0), [3, 64, 0]);
        for _ in 0..20 {
            r.g.player.vitals.food = 0;
            if r.at(p) != AIR {
                r.click(p, None, false);
            }
        }
        assert_eq!(r.at(p), AIR, "{} 吃了 20 下还在", b.name);
    }
}

/// 场景「鼠标上的袋子点格子」（mod-item-actions）：右键有东西的格子装进来，右键空格倒出第一组；左键照平常换。
#[test]
fn 鼠标上的袋子点格子() {
    let mut r = Rig::new();
    r.g.open_own();
    r.g.inv.carried = bag(&[]);
    r.g.inv.items[9] = st("bread", 10);
    r.slot_click(SlotRef::Inv(9), 1);
    assert_eq!((r.g.inv.items[9].clone(), inside(&r.g.inv.carried)), (None, vec![("bread", 10)]));
    r.slot_click(SlotRef::Inv(10), 1);
    assert_eq!((short(&r.g.inv.items[10]), inside(&r.g.inv.carried)), (Some(("bread", 10)), vec![]));
    // 袋子在格子里，拿着东西右键它
    r.g.inv.items[11] = r.g.inv.carried.take();
    r.g.inv.carried = st("apple", 5);
    r.slot_click(SlotRef::Inv(11), 1);
    assert_eq!((r.g.inv.carried, inside(&r.g.inv.items[11])), (None, vec![("apple", 5)]));
    // 装不进的不动
    r.g.inv.carried = st("stone", 5);
    r.slot_click(SlotRef::Inv(11), 1);
    assert_eq!(inside(&if short(&r.g.inv.carried).is_some_and(|s| s.0 == "stone") { r.g.inv.items[11].clone() } else { r.g.inv.carried }), [("apple", 5)]);
}
