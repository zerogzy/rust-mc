//! kaleidoscope-tavern：森罗酒馆（`specs/kaleidoscope-tavern`）。

use crate::rig::*;
use glam::{DVec3, IVec3};
use kaleidoscope_tavern::barrel::{self, Barrel};
use kaleidoscope_tavern::bottles::{brew_level, filled};
use kaleidoscope_tavern::decor::{Board, write_text};
use kaleidoscope_tavern::hand::{data, num, on, set_num};
use kaleidoscope_tavern::shaker::Mix;
use kaleidoscope_tavern::table::{TABLE, recipes};
use kaleidoscope_tavern::tub::Tub;
use modapi::{Effect, Slot};
use world::{AIR, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"kaleidoscope_tavern"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"kaleidoscope_tavern"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.name.starts_with(NS)), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.name.starts_with(NS)), "引擎自己的注册表里不应有它的物品");
    assert_eq!(Effect::parse("slightly_tipsy"), None);
}

/// 场景「装上」：表里的方块、物品都注册了，配方里的材料和成品都认得。
#[test]
fn 装上() {
    install();
    assert_eq!((TABLE.blocks.len(), TABLE.items.len()), (159, 157));
    for b in &TABLE.blocks {
        assert!(reg().default_of(&format!("{NS}{}", b.name)).is_some(), "没有方块 {}", b.name);
    }
    for i in &TABLE.items {
        st(&i.name, 1);
    }
    let r = recipes();
    assert_eq!((r.barrel.len(), r.tub.len(), r.shaker.len()), (24, 6, 12));
    for b in &r.barrel {
        assert!(b.fluid > 0 && b.ins.iter().all(|i| !i.is_empty()), "酒桶有一条配方的料认不得");
    }
    assert!(r.tub.iter().all(|t| t.fluid > 0 && !t.ins.is_empty()));
    assert!(r.shaker.iter().all(|s| s.ins.len() == 3 && s.ins.iter().all(|i| !i.is_empty())));
    for e in ["slightly_tipsy", "high_heels", "grass_stealth", "vision", "bloody_mary", "ardent_heat", "long_reach", "tomb_raider", "xp_drain", "upside_down", "zenith", "shriek_attack"] {
        effect(e);
    }
}

/// 摆一个朝北的酒桶，返回底层正中那格。
fn cask(r: &mut Rig) -> IVec3 {
    let p = IVec3::new(4, 64, 4);
    let id = set_num(reg().with(reg().with(block("barrel"), "facing", "north"), "layer", "floor"), "index", 4);
    r.put(id, p.to_array());
    r.edit(|e| barrel::placed(e, p, id));
    p
}

fn cask_data(r: &mut Rig, p: IVec3) -> Barrel {
    r.edit(|e| data::<Barrel>(e, p).clone())
}

/// 盖子中间那格、边上那格。
fn lid(p: IVec3) -> (IVec3, IVec3) {
    (p + IVec3::Y * 2, p + IVec3::new(1, 2, 0))
}

/// 场景「酿一桶冰酒」
#[test]
fn 酿一桶冰酒() {
    let mut r = Rig::new();
    let p = cask(&mut r);
    let (mid, edge) = lid(p);
    assert!(cask_data(&mut r, p).open, "新放的桶是开着的");
    for i in 1..=4 {
        assert_eq!(short(&r.click(mid, st("ice_grape_bucket", 1), false)), Some(("bucket", 1)), "第 {i} 桶倒进去应还空桶");
    }
    assert_eq!(cask_data(&mut r, p).fluid, 4000);
    assert_eq!(short(&r.click(mid, st("ice_grape_bucket", 1), false)), Some(("ice_grape_bucket", 1)), "满了倒不进");
    r.click(edge, None, false);
    assert!(!cask_data(&mut r, p).open);
    r.run(100);
    assert_eq!(cask_data(&mut r, p).level, 1, "盖上以后开始酿");
    assert_eq!(r.slot(p, barrel::OUT), Some(("ice_wine", 16)));
    r.click(edge, None, false);
    assert!(!cask_data(&mut r, p).open, "酿着打不开");
    // 第 1 级要 2400 刻，每 97 刻看一次
    r.run(2300);
    assert_eq!(cask_data(&mut r, p).level, 1, "还没到时候");
    r.run(300);
    assert_eq!(cask_data(&mut r, p).level, 2);
    let mut last = 2;
    for _ in 0..40 {
        r.run(1000);
        let now = cask_data(&mut r, p).level;
        assert!(now == last || now == last + 1, "一级一级升：{last} → {now}");
        last = now;
    }
    assert_eq!(last, 6);
}

/// 场景「对不上配方出醋」
#[test]
fn 对不上配方出醋() {
    let mut r = Rig::new();
    let p = cask(&mut r);
    let (mid, edge) = lid(p);
    for _ in 0..4 {
        r.click(mid, st("water_bucket", 1), false);
    }
    assert!(r.click(mid, st("dirt", 3), false).is_none(), "料应放进去了");
    assert_eq!(r.slot(p, 0), Some(("dirt", 3)));
    r.click(edge, None, false);
    r.run(100);
    assert_eq!(r.slot(p, barrel::OUT), Some(("vinegar", 16)));
    assert_eq!(r.slot(p, 0), None);
}

/// 场景「拆掉」
#[test]
fn 拆掉() {
    for hit in [IVec3::ZERO, IVec3::new(1, 2, -1), IVec3::new(-1, 1, 0)] {
        let mut r = Rig::new();
        let p = cask(&mut r);
        r.smash(p + hit);
        for y in 0..3 {
            for z in -1..=1 {
                for x in -1..=1 {
                    assert_eq!(r.at(p + IVec3::new(x, y, z)), AIR, "拆 {hit} 以后 ({x}, {y}, {z}) 应空了");
                }
            }
        }
        assert_eq!(r.loose().get("barrel"), Some(&1), "拆 {hit}：{:?}", r.loose());
    }
}

/// 场景「踩葡萄」
#[test]
fn 踩葡萄() {
    let mut r = Rig::new();
    let p = r.put(block("pressing_tub"), [3, 64, 0]);
    assert!(r.click(p, st("grape", 8), false).is_none());
    assert_eq!(r.slot(p, 0), Some(("grape", 8)));
    for i in 1..=8u16 {
        r.g.player.pos = p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5);
        (r.g.player.delta, r.g.player.on_ground, r.g.player.fall_distance) = (DVec3::ZERO, false, 0.0);
        r.run(15);
        assert_eq!(r.edit(|e| data::<Tub>(e, p).amount), i * 125, "跳了 {i} 下");
    }
    assert_eq!(r.slot(p, 0), None, "葡萄应用完了");
    assert_eq!(short(&r.click(p, st("bucket", 1), false)), Some(("grape_bucket", 1)));
    assert_eq!(r.edit(|e| data::<Tub>(e, p).amount), 0);
}

/// 一桶酿到 `level` 级的葡萄酒，北面中间装着龙头；返回 (桶, 龙头)。
fn tapped(r: &mut Rig, level: u8) -> (IVec3, IVec3) {
    let p = cask(r);
    let wine = recipes().barrel.iter().position(|b| b.out == st("wine", 1).unwrap().id).expect("应有葡萄酒的配方");
    r.edit(|e| {
        *data::<Barrel>(e, p) = Barrel { level, recipe: wine as u16 + 1, ..Barrel::default() };
        e.entity(p).items[barrel::OUT] = st("wine", 16);
    });
    let tap = r.put(reg().with(block("tap"), "facing", "north"), [4, 65, 2]);
    (p, tap)
}

/// 场景「龙头接酒」
#[test]
fn 龙头接酒() {
    let mut r = Rig::new();
    let (p, tap) = tapped(&mut r, 5);
    let below = r.put(block("empty_bottle"), [4, 64, 2]);
    r.click(tap, None, false);
    assert!(on(r.at(tap), "open"), "点一下应打开");
    r.run(25);
    assert_eq!(r.slot(p, barrel::OUT), Some(("wine", 16)), "还没接好");
    r.run(10);
    assert_eq!(reg().block(r.at(below)).name, "kaleidoscope_tavern:wine");
    let got = r.edit(|e| e.entity(below).items[0].clone()).expect("瓶子里应有酒");
    assert_eq!((short(&Some(got.clone())), brew_level(&got)), (Some(("wine", 1)), 5));
    assert_eq!(r.slot(p, barrel::OUT), Some(("wine", 15)));
    assert!(!on(r.at(tap), "open"), "接好自己关上");
}

/// 场景「没有瓶子」
#[test]
fn 没有瓶子() {
    let mut r = Rig::new();
    let (p, tap) = tapped(&mut r, 5);
    r.click(tap, None, false);
    assert!(on(r.at(tap), "open"));
    r.run(40);
    assert!(!on(r.at(tap), "open"), "空开一下自己关上");
    assert_eq!(r.slot(p, barrel::OUT), Some(("wine", 16)));
}

/// 场景「种下和收」
#[test]
fn 种下和收() {
    let mut r = Rig::new();
    r.put(block("dirt"), [3, 63, 0]);
    let low = r.put(block("trellis"), [3, 64, 0]);
    let mid = r.put(block("trellis"), [3, 65, 0]);
    let side = r.put(block("trellis"), [4, 65, 0]);
    assert!(r.click(low, st("grapevine", 1), false).is_none(), "应种上了");
    assert_eq!(reg().block(r.at(low)).name, "kaleidoscope_tavern:grapevine_trellis");
    let crop = side - IVec3::Y;
    let mut meals = 0;
    while !reg().is(r.at(crop), "age", "5") {
        // 哪一格还能长就催哪一格：根、上面、旁边、挂着的葡萄
        for p in [low, mid, side, crop] {
            if reg().block(r.at(p)).name.contains("grap") && !reg().is(r.at(crop), "age", "5") {
                r.click(p, st("bone_meal", 1), false);
                meals += 1;
            }
        }
        assert!(meals < 200, "催了 200 次还没熟");
    }
    r.sweep();
    let left = r.click(crop, st("shears", 1), false).expect("剪刀还在");
    assert_eq!(left.damage, 1, "剪刀应少了耐久");
    r.run(1);
    assert_eq!(r.at(crop), AIR);
    assert_eq!(r.loose().get("grape"), Some(&3), "{:?}", r.loose());
}

/// 场景「打蜡」
#[test]
fn 打蜡() {
    let mut r = Rig::new();
    r.put(block("dirt"), [3, 63, 0]);
    let low = r.put(set_num(block("grapevine_trellis"), "age", 3), [3, 64, 0]);
    let up = r.put(block("trellis"), [3, 65, 0]);
    r.click(up, st("honeycomb", 1), false);
    assert!(on(r.at(up), "waxed"), "蜜脾应打上蜡");
    for _ in 0..50 {
        r.click(low, st("bone_meal", 1), false);
    }
    assert_eq!(reg().block(r.at(up)).name, "kaleidoscope_tavern:trellis");
}

fn wine(name: &str, level: u8) -> Slot {
    Some(filled(st(name, 1).unwrap().id, level))
}

/// 场景「按等级给效果」
#[test]
fn 按等级给效果() {
    let mut r = Rig::new();
    r.use_item(wine("wine", 6));
    r.run(40);
    assert!(r.has("slightly_tipsy"));
    let regen = *r.g.player.vitals.effects.iter().find(|e| e.0 == Effect::Regeneration).expect("6 级葡萄酒给生命恢复");
    assert!((530 * 20..=540 * 20).contains(&regen.1) && regen.2 == 1, "{regen:?}");
    assert_eq!(r.loose().get("empty_bottle"), Some(&1), "{:?}", r.loose());
    let mut r = Rig::new();
    r.use_item(wine("wine", 0));
    r.run(40);
    assert!(!r.has("slightly_tipsy") && !r.g.player.vitals.has(Effect::Regeneration) && !r.g.player.vitals.has(Effect::Nausea));
    assert_eq!(r.loose().get("empty_bottle"), Some(&1), "{:?}", r.loose());
}

/// 放三瓶绿色的酒，拿起雪克杯摇 `ticks` 刻松手。
fn shake(r: &mut Rig, ticks: usize) {
    let p = r.put(block("shaker"), [3, 64, 0]);
    // 不到 4 级的放不进去
    assert_eq!(short(&r.click(p, wine("riesling_dry_white", 3), false)), Some(("riesling_dry_white", 1)));
    for _ in 0..3 {
        assert_eq!(short(&r.click(p, wine("riesling_dry_white", 4), false)), Some(("empty_bottle", 1)));
    }
    r.sweep();
    let s = r.click(p, None, false);
    assert_eq!((short(&s), r.at(p)), (Some(("shaker", 1)), AIR));
    r.use_item(s);
    r.run(ticks);
    r.release();
    // 松手在下一刻结算
    r.run(1);
}

/// 倒进空杯子，返回倒成了什么。
fn pour(r: &mut Rig) -> &'static str {
    let cup = r.put(block("empty_glassware"), [3, 64, 0]);
    let s = r.held();
    let s = r.click(cup, s, false).expect("雪克杯还在");
    assert!(Mix::of(&s).is_empty(), "雪克杯应空了");
    reg().block(r.at(cup)).name.strip_prefix(NS).unwrap()
}

/// 场景「摇出鸡尾酒」
#[test]
fn 摇出鸡尾酒() {
    let mut r = Rig::new();
    shake(&mut r, 92);
    assert_eq!(pour(&mut r), "emerald");
}

/// 场景「摇的时间不对」
#[test]
fn 摇的时间不对() {
    let mut r = Rig::new();
    shake(&mut r, 30);
    assert_eq!(pour(&mut r), "mystery_cocktail");
}

/// 场景「长臂」
#[test]
fn 长臂() {
    let mut r = Rig::new();
    let was = (r.g.player.block_range(), r.g.player.entity_range());
    r.g.player.affect(effect("long_reach"), 20, 0);
    r.run(2);
    assert_eq!((r.g.player.block_range(), r.g.player.entity_range()), (was.0 + 3.0, was.1 + 3.0));
    r.run(25);
    assert!(!r.has("long_reach"));
    assert_eq!((r.g.player.block_range(), r.g.player.entity_range()), was);
}

/// 场景「炽热」
#[test]
fn 炽热() {
    let mut r = Rig::new();
    for y in 64..67 {
        for x in -1..=1 {
            r.put(block("stone"), [x, y, 0]);
        }
    }
    let far = r.put(block("stone"), [3, 64, 0]);
    r.g.player.pos = DVec3::new(0.5, 64.0, -0.6);
    r.g.player.y_rot = 0.0;
    r.g.player.affect(effect("ardent_heat"), 200, 0);
    let was = r.g.player.vitals.exhaustion;
    for _ in 0..3 {
        r.g.player.sprinting = true;
        r.run(1);
    }
    for y in 64..67 {
        for x in -1..=1 {
            assert_eq!(r.at(IVec3::new(x, y, 0)), AIR, "({x}, {y}) 应碎了");
        }
    }
    assert_ne!(r.at(far), AIR, "旁边的不该碎");
    assert_eq!(r.loose().get("cobblestone"), Some(&9), "{:?}", r.loose());
    assert!(r.g.player.vitals.exhaustion > was + 1.0, "应变饿");
}

/// 场景「扔燃烧瓶」
#[test]
fn 扔燃烧瓶() {
    let mut r = Rig::new();
    (r.g.player.y_rot, r.g.player.x_rot) = (0.0, 30.0);
    r.use_item(st("molotov", 2));
    r.run(12);
    r.release();
    r.run(60);
    assert_eq!(short(&r.held()), Some(("molotov", 1)));
    let fire = r.w.0.values().filter(|id| reg().block(**id).name == "fire").count();
    assert!(fire > 0, "落地的地方应着火");
}

/// 场景「按得太短」
#[test]
fn 按得太短() {
    let mut r = Rig::new();
    r.use_item(st("molotov", 2));
    r.run(5);
    r.release();
    r.run(60);
    assert_eq!(short(&r.held()), Some(("molotov", 2)));
    assert!(!r.w.0.values().any(|id| reg().block(*id).name == "fire"));
}

/// 场景「酒架通电」
#[test]
fn 酒架通电() {
    let mut r = Rig::new();
    let p = r.put(reg().with(block("holder"), "facing", "north"), [3, 64, 0]);
    assert!(r.click(p, wine("wine", 6), false).is_none());
    assert_eq!(r.slot(p, 0), Some(("wine", 1)));
    r.put(block("redstone_block"), [3, 64, 1]);
    r.run(1);
    assert_eq!(r.slot(p, 0), None, "酒应弹出去了");
    r.run(60);
    assert!(r.g.player.vitals.has(Effect::Regeneration), "站在跟前的应被溅到");
    assert!(!r.loose().contains_key("wine"), "瓶子碎了：{:?}", r.loose());
}

/// 场景「拼成大黑板」
#[test]
fn 拼成大黑板() {
    let mut r = Rig::new();
    r.g.player.y_rot = 0.0;
    let at: Vec<IVec3> = [3, 4, 5].map(|x| r.place(st("chalkboard", 1), [x, 64, 4])).into();
    let mut got: Vec<_> = at.iter().map(|p| r.prop(*p, "position").expect("应放上了黑板")).collect();
    assert_eq!(got[1], "middle");
    got.sort_unstable();
    assert_eq!(got, ["left", "middle", "right"]);
    r.sweep();
    r.smash(at[0]);
    for p in at.iter().flat_map(|p| [*p, *p + IVec3::Y]) {
        assert_eq!(r.at(p), AIR, "{p} 应没了");
    }
    assert_eq!(r.loose().get("chalkboard"), Some(&3), "{:?}", r.loose());
}

/// 场景「写字」
#[test]
fn 写字() {
    let mut r = Rig::new();
    let p = r.place(st("chalkboard", 1), [3, 64, 4]);
    let near = p.as_dvec3();
    let text = |r: &mut Rig| r.edit(|e| data::<Board>(e, p).text.clone());
    r.edit(|e| write_text(e, p, "太远", 1, near + DVec3::X * 9.0));
    assert_eq!(text(&mut r), "");
    r.edit(|e| write_text(e, p, "今日特饮\n葡萄酒", 1, near));
    assert_eq!(text(&mut r), "今日特饮\n葡萄酒");
    r.click(p, st("honeycomb", 1), false);
    assert!(r.edit(|e| data::<Board>(e, p).waxed), "应打上蜡了");
    r.edit(|e| write_text(e, p, "改了", 1, near));
    assert_eq!(text(&mut r), "今日特饮\n葡萄酒");
}

/// 从引擎搬过来的：酒一瓶瓶往上摆，空手一瓶瓶拿回来。
#[test]
fn 摆酒和拿酒() {
    let mut r = Rig::new();
    r.g.player.pos = DVec3::new(3.5, 64.0, -2.5);
    r.hold(wine("wine", 5), true);
    let hit = sim::collide::BlockHit { pos: IVec3::new(3, 63, 0), normal: IVec3::Y, point: DVec3::new(3.5, 64.0, 0.5), inside: false };
    r.g.act(game::Action::UseItemOn { hit }, &mut r.w);
    let p = IVec3::new(3, 64, 0);
    assert_eq!(reg().block(r.at(p)).name, "kaleidoscope_tavern:wine", "潜行应放得下");
    assert_eq!(num(r.at(p), "count"), 1);
    let got = r.click(p, None, false).expect("空手拿得回来");
    assert_eq!((short(&Some(got.clone())), brew_level(&got)), (Some(("wine", 1)), 5));
    assert_eq!(r.at(p), AIR);
}

/// 主手选了左手：扔燃烧瓶、摇雪克杯的手都在左边。
#[test]
fn 左撇子换边() {
    for name in ["molotov", "shaker"] {
        modtest::client::assert_hands_follow_main_arm(install(), st(name, 1).unwrap());
    }
}
