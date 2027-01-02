//! farmers-delight：农夫乐事（`specs/farmers-delight`）。

use crate::rig::*;
use farmersdelight::hand::{data, num, set_num};
use farmersdelight::kitchen::Pot;
use farmersdelight::recipes::{cooking, cutting};
use farmersdelight::table::TABLE;
use glam::{DVec3, IVec3};
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Pointed};
use modapi::Effect;
use modapi::client::event::{ClientBus, UiTest, UiTestView};
use sim::collide::BlockHit;
use sim::mob::Kind;
use world::{AIR, BlockId, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"farmersdelight"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"farmersdelight"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.ident.namespace() == "farmersdelight"), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.ident.namespace() == "farmersdelight"), "引擎自己的注册表里不应有它的物品");
    assert_eq!((Effect::parse("nourishment"), Effect::parse("comfort")), (None, None));
}

/// 场景「装上」：表里的方块、物品都注册了，几条配方的材料和成品都认得。
#[test]
fn 装上() {
    install();
    for b in &TABLE.blocks {
        assert!(reg().default_of(&format!("{NS}{}", b.name)).is_some(), "没有方块 {}", b.name);
    }
    for i in &TABLE.items {
        assert_eq!(st(&i.name, 1).unwrap().name(), format!("{NS}{}", i.name));
    }
    effect("nourishment");
    effect("comfort");
    let pot = |list: &[&str]| cooking(&list.iter().map(|n| st(n, 1)).collect::<Vec<_>>()).map(|r| short(&Some(r.out.clone())).unwrap());
    assert_eq!(pot(&["tomato", "tomato"]), Some(("tomato_sauce", 1)));
    assert_eq!(pot(&["rice"]), Some(("cooked_rice", 1)));
    assert_eq!(pot(&["dirt"]), None);
    let cut = |a: &str, b: &str| cutting(st(a, 1).unwrap(), st(b, 1).unwrap()).map(|r| short(&Some(r.out[0].0.clone())).unwrap());
    assert_eq!(cut("cabbage", "iron_knife"), Some(("cabbage_leaf", 2)));
    assert_eq!(cut("cabbage", "iron_pickaxe"), None);
}

/// 刀和平底锅打一下、挖一块各掉 1 点（两种都自己写了 `postHurtEnemy`），别的不掉。
#[test]
fn 掉几点耐久() {
    install();
    assert_eq!(modtest::wearing("farmersdelight"), ["diamond_knife", "flint_knife", "golden_knife", "iron_knife", "netherite_knife", "skillet"].map(|n| (n, 1, 1)));
}

// ---------------- 炉灶和厨锅 ----------------

fn lit_stove(r: &mut Rig, at: [i32; 3]) -> IVec3 {
    r.put(reg().with(block("stove"), "lit", "true"), at)
}

/// 场景「炉灶烤肉」
#[test]
fn 炉灶烤肉() {
    let mut r = Rig::new();
    let p = lit_stove(&mut r, [3, 64, 3]);
    assert!(r.click(p, st("beef", 1), false).is_none(), "生牛肉应放上去了");
    assert_eq!(r.slot(p, 0), Some(("beef", 1)));
    r.run(100);
    assert_eq!(r.slot(p, 0), Some(("beef", 1)), "还没烤好");
    r.run(600);
    assert_eq!(r.slot(p, 0), None);
    assert_eq!(r.loose().get("cooked_beef"), Some(&1), "{:?}", r.loose());
}

/// 场景「站在灶面上」
#[test]
fn 站在灶面上() {
    for (sneak, hurt) in [(false, true), (true, false)] {
        let mut r = Rig::new();
        let p = lit_stove(&mut r, [3, 64, 3]);
        r.run(1);
        r.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        (r.g.player.delta, r.g.player.fall_distance, r.g.player.on_ground) = (DVec3::ZERO, 0.0, true);
        r.g.hands_on.keys.shift = sneak;
        r.g.player.keys.shift = sneak;
        let before = r.g.player.vitals.health;
        r.run(10);
        assert_eq!(r.g.player.vitals.health < before, hurt, "潜行 {sneak}：{before} → {}", r.g.player.vitals.health);
    }
}

/// 在 `under` 上摆一口锅，放两个番茄和一个碗。返回锅的位置。
fn sauce(r: &mut Rig, under: BlockId) -> IVec3 {
    r.put(under, [3, 64, 3]);
    let p = r.put(block("cooking_pot"), [3, 65, 3]);
    r.edit(|e| {
        let be = e.entity(p);
        (be.items[0], be.items[1], be.items[7]) = (st("tomato", 1), st("tomato", 1), st("bowl", 1));
    });
    p
}

/// 带着原料的厨锅从手上放下后，仍有九格并能开始煮。
#[test]
fn 放下带原料的厨锅() {
    let mut r = Rig::new();
    lit_stove(&mut r, [3, 64, 3]);
    let mut contents = vec![None; 8];
    (contents[0], contents[1], contents[7]) = (st("tomato", 1), st("tomato", 1), st("bowl", 1));
    let pot = st("cooking_pot", 1).unwrap().with_contents(contents.clone());
    let p = r.place(Some(pot), [3, 65, 3]);
    assert!(reg().same_block(r.at(p), block("cooking_pot")), "前提：厨锅已放在炉灶上");
    assert!(r.held().is_none(), "前提：手里的厨锅已用掉");

    r.tick();
    contents.push(None);
    assert_eq!(r.g.lv.entities.get(&p).expect("厨锅应有方块实体").items, contents, "走一刻后九格和锅里的东西都应在");
    assert!(r.edit(|e| data::<Pot>(e, p).time) > 0, "放下的厨锅应开始煮");
}

/// 场景「煮一锅」
#[test]
fn 煮一锅() {
    let mut r = Rig::new();
    let p = sauce(&mut r, reg().with(block("stove"), "lit", "true"));
    r.run(90);
    assert_eq!(r.slot(p, 8), None, "还没煮好");
    assert!(r.edit(|e| data::<Pot>(e, p).time) > 50, "应在煮");
    r.run(20);
    assert_eq!((r.slot(p, 0), r.slot(p, 1), r.slot(p, 6), r.slot(p, 7)), (None, None, None, None), "料和碗都用掉了");
    assert_eq!(r.slot(p, 8), Some(("tomato_sauce", 1)));
}

/// 场景「没有热源」
#[test]
fn 没有热源() {
    // 不是热源的，和没点着的炉灶
    let out = reg().with(block("stove"), "lit", "false");
    for under in [block("stone"), out] {
        let mut r = Rig::new();
        let p = sauce(&mut r, under);
        r.run(200);
        assert_eq!((r.slot(p, 0), r.slot(p, 1)), (Some(("tomato", 1)), Some(("tomato", 1))), "底下是 {}", reg().block(under).name);
        assert_eq!((r.slot(p, 6), r.slot(p, 8)), (None, None));
    }
}

// ---------------- 砧板 ----------------

/// 场景「切卷心菜」
#[test]
fn 切卷心菜() {
    let mut r = Rig::new();
    let p = r.put(block("cutting_board"), [3, 64, 3]);
    assert!(r.click(p, st("cabbage", 1), false).is_none());
    assert_eq!(r.slot(p, 0), Some(("cabbage", 1)));
    let knife = r.click(p, st("iron_knife", 1), false).expect("刀还在手里");
    assert_eq!(knife.damage, 1, "刀应磨损 1");
    assert_eq!(r.slot(p, 0), None);
    r.g.inv = Default::default();
    r.run(1);
    assert_eq!(r.loose().get("cabbage_leaf"), Some(&2), "{:?}", r.loose());
}

/// 场景「工具不对」
#[test]
fn 工具不对() {
    let mut r = Rig::new();
    let p = r.put(block("cutting_board"), [3, 64, 3]);
    r.click(p, st("cabbage", 1), false);
    let pick = r.click(p, st("iron_pickaxe", 1), false).expect("镐还在手里");
    assert_eq!((pick.damage, r.slot(p, 0)), (0, Some(("cabbage", 1))));
}

// ---------------- 作物和沃土 ----------------

/// 场景「收番茄」
#[test]
fn 收番茄() {
    let mut r = Rig::new();
    r.put(set_num(block("farmland"), "moisture", 7), [3, 64, 3]);
    let p = r.put(set_num(block("tomatoes"), "age", 3), [3, 65, 3]);
    r.click(p, None, false);
    assert_eq!(num(r.at(p), "age"), 0);
    r.run(1);
    let got = r.loose().get("tomato").copied().unwrap_or(0);
    assert!((1..=2).contains(&got), "应掉 1 到 2 个番茄：{:?}", r.loose());
}

/// 场景「沃土耕地不干」
#[test]
fn 沃土耕地不干() {
    let mut r = Rig::new();
    let p = r.put(set_num(block("rich_soil_farmland"), "moisture", 2), [3, 64, 3]);
    // 对照：普通耕地干成泥土
    let q = r.put(set_num(block("farmland"), "moisture", 2), [6, 64, 3]);
    for _ in 0..20 {
        for t in [p, q] {
            let id = r.at(t);
            r.edit(|e| e.random_tick(t, id));
        }
    }
    assert_eq!(r.at(p), set_num(block("rich_soil_farmland"), "moisture", 0));
    assert_eq!(r.at(q), block("dirt"), "对照：没水的耕地应干成泥土");
}

/// 场景「绳子上的番茄」
#[test]
fn 绳子上的番茄() {
    let mut r = Rig::new();
    r.put(set_num(block("farmland"), "moisture", 7), [3, 64, 3]);
    r.put(set_num(block("tomatoes"), "age", 3), [3, 65, 3]);
    let p = r.put(set_num(block("tomatoes_on_rope"), "age", 3), [3, 66, 3]);
    r.smash(p);
    assert_eq!(reg().block(r.at(p)).name, "farmersdelight:rope", "应剩下绳子");
}

// ---------------- 派、宴席、蛋糕 ----------------

/// 场景「切派」，还有拿刀切蛋糕。
#[test]
fn 切派() {
    let mut r = Rig::new();
    let p = r.put(block("apple_pie"), [3, 64, 3]);
    r.click(p, st("iron_knife", 1), false);
    assert_eq!(num(r.at(p), "bites"), 1);
    r.run(1);
    assert_eq!(r.loose().get("apple_pie_slice"), Some(&1), "{:?}", r.loose());
    let c = r.put(block("cake"), [6, 64, 3]);
    r.click(c, st("iron_knife", 1), false);
    r.run(1);
    assert_eq!(num(r.at(c), "bites"), 1);
    assert_eq!(r.loose().get("cake_slice"), Some(&1), "{:?}", r.loose());
}

/// 场景「盛一份」
#[test]
fn 盛一份() {
    let mut r = Rig::new();
    let full = block("roast_chicken_block");
    let p = r.put(full, [3, 64, 3]);
    let n = num(full, "servings");
    r.click(p, None, false);
    assert_eq!(r.at(p), full, "空手盛不了");
    let got = r.click(p, st("bowl", 1), false);
    assert_eq!(num(r.at(p), "servings"), n - 1);
    assert!(short(&got).is_some_and(|s| s.0 == "roast_chicken") || r.loose().get("roast_chicken") == Some(&1), "应得到一份烤鸡：{got:?} {:?}", r.loose());
}

// ---------------- 效果 ----------------

/// 场景「舒适回血」
#[test]
fn 舒适回血() {
    let heal = |fx: bool| {
        let mut r = Rig::new();
        let v = &mut r.g.player.vitals;
        // 饥饿 10：自己不会回血，也不会掉血
        (v.health, v.food, v.saturation) = (10.0, 10, 0.0);
        if fx {
            r.g.player.affect(effect("comfort"), 200, 0);
        }
        r.run(85);
        r.g.player.vitals.health
    };
    assert_eq!(heal(false), 10.0, "对照：没有舒适不回血");
    assert_eq!(heal(true), 11.0);
}

/// 场景「滋养」
#[test]
fn 滋养() {
    let left = |fx: bool| {
        let mut r = Rig::new();
        let v = &mut r.g.player.vitals;
        (v.food, v.saturation) = (20, 0.0);
        if fx {
            r.g.player.affect(effect("nourishment"), 2000, 0);
        }
        // 疾跑每米消耗 0.1：每刻补上同样多的消耗
        for _ in 0..400 {
            r.g.player.vitals.exhaustion += 0.1;
            r.run(1);
        }
        r.g.player.vitals.food
    };
    assert!(left(false) < 20, "对照：没有滋养会饿");
    assert_eq!(left(true), 20);
}

// ---------------- 刀的掉落 ----------------

/// 场景「收小麦」
#[test]
fn 收小麦() {
    let straw = |tool: &str| {
        let mut r = Rig::new();
        r.put(set_num(block("farmland"), "moisture", 7), [3, 64, 3]);
        let p = r.put(set_num(block("wheat"), "age", 7), [3, 65, 3]);
        r.dig(p, st(tool, 1));
        assert_eq!(r.at(p), AIR);
        r.loose().get("straw").copied().unwrap_or(0)
    };
    assert_eq!((straw("iron_knife"), straw("stick")), (1, 0));
}

/// 场景「宰牛」
#[test]
fn 宰牛() {
    let hide = |tool: &str| {
        let mut r = Rig::new();
        r.kill_cow(st(tool, 1)).get("leather").copied().unwrap_or(0)
    };
    assert_eq!(hide("iron_knife"), hide("stick") + 1, "拿刀的应只多一块皮");
}

// ---------------- 食物和配方（原来在引擎的配方测试里） ----------------

/// 汉堡的数值；生牛肉饼熔炉里烤成牛肉饼。
#[test]
fn 汉堡和牛肉饼() {
    install();
    let f = sim::vitals::food("farmersdelight:hamburger").expect("汉堡能吃");
    assert_eq!(f.nutrition, 11);
    // 饱和度 = 饥饿 × 系数 × 2
    assert!((f.modifier * 22.0 - 17.6).abs() < 0.01, "{}", f.modifier);
    let out = sim::rules::rules().cook_in("furnace", st("minced_beef", 1).unwrap().id).map(|o| short(&Some(o.0)).unwrap().0);
    assert_eq!(out, Some("beef_patty"));
}

// ---------------- 这次补的接口：站位、告示牌、贴墙、攻击、只能看的格子 ----------------

/// mod-block-physics / 模组方块的站位和踩踏 / 站不住放不下：卷心菜只种在耕地上。
#[test]
fn 站不住放不下() {
    let mut r = Rig::new();
    let p = r.place(st("cabbage_seeds", 1), [3, 64, 3]);
    assert_eq!((r.at(p), short(&r.held())), (AIR, Some(("cabbage_seeds", 1))), "石头上不该放得下");
    r.put(block("farmland"), [3, 63, 3]);
    r.place(st("cabbage_seeds", 1), [3, 64, 3]);
    assert_eq!((reg().block(r.at(p)).name, r.held()), ("farmersdelight:cabbages", None), "耕地上应种下了");
}

/// mod-client-frame / 模组告示牌的样子 / 深色的牌子
#[test]
fn 深色的牌子() {
    let mut r = Rig::new();
    let mut color = |name: &str, x: i32| {
        let p = r.put(block(name), [x, 65, 3]);
        r.edit(|e| {
            e.write_sign(p, false, ["字", "", "", ""].map(String::from));
            e.entity(p).sign.as_ref().expect("写过字").color
        })
    };
    assert_eq!(color("black_hanging_canvas_sign", 2), [0, 0], "深色的应是白字");
    assert_eq!(color("oak_sign", 5), [15, 15], "原版的还是黑字");
}

/// mod-item-actions / 立着和贴墙的方块物品 / 贴墙
#[test]
fn 贴墙() {
    let mut r = Rig::new();
    let p = r.place(st("canvas_sign", 1), [6, 64, 3]);
    assert_eq!(reg().block(r.at(p)).name, "farmersdelight:canvas_sign");
    // 点石头朝北的那一面
    let stone = r.put(block("stone"), [3, 65, 3]);
    r.g.player.pos = stone.as_dvec3() + DVec3::new(0.5, -1.0, -2.5);
    r.hold(st("canvas_sign", 1), false);
    let hit = BlockHit { pos: stone, normal: IVec3::NEG_Z, point: stone.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), inside: false };
    r.g.act(Action::UseItemOn { hit }, &mut r.w);
    let wall = stone + IVec3::NEG_Z;
    assert_eq!((reg().block(r.at(wall)).name, r.prop(wall, "facing")), ("farmersdelight:canvas_wall_sign", Some("north")));
}

/// mod-item-actions / 物品的攻击伤害和攻击速度 / 拿刀打：铁刀加 2.5。
#[test]
fn 拿刀打() {
    let mut r = Rig::new();
    r.g.player.pos = DVec3::new(0.5, 64.0, -2.5);
    r.hold(st("iron_knife", 1), false);
    r.run(30);
    let cow = r.g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.0), false, false);
    r.run(1);
    let health = |r: &Rig| r.g.mobs.list.iter().find(|m| m.id == cow).expect("牛还在").health;
    let before = health(&r);
    r.g.act(Action::Attack { entity: Pointed::Mob(cow) }, &mut r.w);
    assert!((before - health(&r) - 3.5).abs() < 1e-3, "掉了 {}", before - health(&r));
    assert_eq!(r.held().map(|s| s.damage), Some(1), "应磨损 1");
}

/// mod-menus / 只能看的格子 / 点只能看的格子：厨锅里煮好、还没盛的那一格。
#[test]
fn 点只能看的格子() {
    let mut r = Rig::new();
    let p = r.put(block("cooking_pot"), [3, 64, 3]);
    r.edit(|e| e.entity(p).items[6] = st("tomato_sauce", 2));
    r.click(p, None, false);
    // 界面由服务端照右键的事件打开，这里替它做
    let menu = r.g.hands_on.events.iter().find_map(|e| if let game::interact::Event::Open(m) = e { Some(*m) } else { None }).expect("右键应打开厨锅");
    let state = r.at(p);
    r.g.open_menu(menu, state, &mut r.w);
    let container_id = r.g.menu.id;
    let slot_num = r.g.menu.slots.iter().position(|&s| s == SlotRef::Box(6)).expect("界面里应有这一格") as i16;
    for input in [ContainerInput::Pickup, ContainerInput::QuickMove] {
        r.g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input }, &mut r.w);
        assert_eq!(r.slot(p, 6), Some(("tomato_sauce", 2)));
        assert!(r.g.inv.carried.is_none() && r.g.inv.items.iter().all(Option::is_none), "不该拿到手");
    }
}

/// mod-events / 模组自己做一批改动：里面调 `open_menu` 的，做完就打开。截图自测的 `farmersdelight:pot` 摆好厨锅、打开它。
#[test]
fn 一批改动里打开界面() {
    let mut r = Rig::alone();
    let menu = sim::menu::MenuTypes::of(&r.g.lv.hooks).by_name("farmersdelight:cooking_pot").expect("登记过厨锅的菜单");
    let view = &mut UiTestView { mod_id: "farmersdelight", what: "pot", player: &modtest::client::FakePlayer::default() };
    ClientBus::of(&r.g.lv.hooks).fire::<UiTest>(view);
    assert_eq!(r.g.menu.menu, None);
    let p = r.g.player.pos.floor().as_ivec3() + IVec3::new(0, 1, 2);
    // 别的测试同时在跑：它们那一局先走一刻，也不能取走这一局要的视图
    Rig::new().run(1);
    r.run(1);
    assert_eq!(r.slot(p, 6), Some(("beef_stew", 3)), "前提：厨锅摆好了");
    let want = sim::uses::Menu::Mod(p, menu);
    assert_eq!(r.g.menu.menu, Some(want));
    assert!(r.g.out.iter().any(|o| matches!(o, game::Out::Open { menu, .. } if *menu == want)), "应通知界面打开");
    r.run(5);
    assert_eq!(r.g.menu.menu, Some(want), "开着不动就一直开着");
}
