//! butchercraft：屠宰工艺（`specs/butchercraft`）。

use crate::rig::*;
use butchercraft::table::{TABLE, cut, recipes};
use glam::{DVec3, IVec3};
use modapi::{Effect, Kind, Slot};
use world::{AIR, reg};

/// 场景「默认不装」
#[test]
fn 默认不装() {
    let ids: Vec<&str> = modlist::selected(None).unwrap().iter().map(|m| m.id).collect();
    assert!(!ids.contains(&"butchercraft"), "默认的模组里不应有它：{ids:?}");
    assert!(modlist::OPTIONAL.contains(&"butchercraft"));
    let b = world::blocks::Builder::vanilla();
    let r = b.registry();
    assert!(!r.blocks.iter().any(|b| b.name.starts_with(NS)), "引擎自己的注册表里不应有它的方块");
    assert!(!r.items.iter().any(|i| i.name.starts_with(NS)), "引擎自己的注册表里不应有它的物品");
    assert_eq!(Effect::parse("blood_splatter"), None);
}

/// 场景「装上」：和搬之前一样多，配方里的材料、成品、效果、掉落表都认得。
#[test]
fn 装上() {
    install();
    assert_eq!(reg().blocks.iter().filter(|b| b.name.starts_with(NS)).count(), 76);
    assert_eq!(reg().items.iter().filter(|i| i.name.starts_with(NS)).count(), 223);
    let r = recipes();
    assert_eq!((r.hook.len(), r.block.len(), r.grinder.len()), (8, 54, 8));
    for c in r.hook.iter().chain(&r.block) {
        assert!(!c.carcass.is_empty(), "有一条配方的东西认不得");
        for s in &c.steps {
            assert!(!s.tool.is_empty(), "掉 {} 的那一步工具认不得", s.loot);
            for m in s.shown.iter().filter(|m| !m.0) {
                assert!(m.item().is_some(), "画的物品 {} 认不得", m.1);
            }
        }
    }
    assert!(r.grinder.iter().all(|g| !g.input.is_empty() && !g.tip.is_empty()));
    for b in ["meat_hook", "cow_head", "taxidermy_cow_block", "cow_hide_carpet"] {
        assert!(TABLE.blocks.iter().any(|r| r.name == b));
    }
    for e in ["blood_splatter", "pungent_reek", "blood_trail", "dirty_hands", "blood_lust"] {
        effect(e);
    }
}

/// 刀和锯打一下、挖一块各掉 1 点（`KnifeItem` 自己给的 `Tool`），别的不掉。
#[test]
fn 掉几点耐久() {
    install();
    assert_eq!(modtest::wearing("butchercraft"), [("bone_saw", 1, 1), ("butcher_knife", 1, 1), ("gut_knife", 1, 1), ("skinning_knife", 1, 1)]);
}

fn hook(r: &mut Rig) -> IVec3 {
    r.put(block("stone"), [0, 68, 0]);
    r.put(block("meat_hook"), [0, 67, 0])
}

/// 场景「从头做到尾」：肉钩上每一种尸体、屠宰台上每一种肉都做一遍。
#[test]
fn 从头做到尾() {
    let mut r = Rig::new();
    let h = hook(&mut r);
    let t = r.put(block("butcher_block"), [6, 64, 0]);
    let data = recipes();
    for (hook, p, list) in [(true, h, &data.hook), (false, t, &data.block)] {
        for c in list {
            // 同一样东西有两条配方时用前一条
            let id = c.carcass[0];
            let c = cut(hook, id).unwrap();
            r.click(p, Some(modapi::Stack::new(id, 1)), false);
            let name = modapi::Stack::new(id, 1).name();
            assert!(r.slot(p, 0).is_some(), "{name} 应放上了");
            assert_eq!(r.at(if hook { p - IVec3::Y } else { p + IVec3::Y }) == AIR, false, "{name} 应占着旁边那格");
            for (k, s) in c.steps.iter().enumerate() {
                r.sweep();
                for i in 0..s.uses {
                    assert!(r.slot(p, 0).is_some(), "{name} 第 {k} 步砍了 {i} 下还应在");
                    let tool = modapi::Stack::new(s.tool[0], 1);
                    r.click(p, tool.with(s.count.max(s.uses as u8).min(tool.max())), false);
                    r.hold(None, false);
                }
                r.run(1);
                // 有几步在原模组里写的就是空表（没有这个文件），什么都不掉
                assert_eq!(r.loose().is_empty(), s.loot == "butchercraft:empty", "{name} 第 {k} 步（{}）掉的：{:?}", s.loot, r.loose());
            }
            assert_eq!(r.slot(p, 0), None, "{name} 做完应空了");
            for q in if hook { vec![p - IVec3::Y, p - IVec3::Y * 2] } else { vec![p + IVec3::Y] } {
                assert_eq!(r.at(q), AIR, "{name} 做完，占着的 {q} 应空了");
            }
        }
    }
}

/// 场景「动过刀取不下来」
#[test]
fn 动过刀取不下来() {
    let mut r = Rig::new();
    let p = hook(&mut r);
    r.click(p, st("cow_carcass", 1), false);
    // 没动刀：取得下来
    assert_eq!(short(&r.click(p, None, true)), Some(("cow_carcass", 1)));
    assert_eq!((r.slot(p, 0), r.at(p - IVec3::Y)), (None, AIR));
    r.click(p, st("cow_carcass", 1), false);
    let first = cut(true, st("cow_carcass", 1).unwrap().id).unwrap();
    for _ in 0..first.steps[0].uses {
        r.click(p, Some(modapi::Stack::new(first.steps[0].tool[0], 1)), false);
    }
    r.sweep();
    assert_eq!(r.click(p, None, true), None);
    assert_eq!(r.slot(p, 0), Some(("cow_carcass", 1)));
}

/// 旁边不空放不上去。
#[test]
fn 旁边不空放不上去() {
    let mut r = Rig::new();
    let p = hook(&mut r);
    r.put(block("stone"), [0, 65, 0]);
    assert_eq!(short(&r.click(p, st("cow_carcass", 1), false)), Some(("cow_carcass", 1)));
    assert_eq!(r.slot(p, 0), None);
}

/// 从引擎搬过来的：肉钩挂牛（占位两格）、拿桶放血掉血桶进下一步、拆了占位跟着没。
#[test]
fn 肉钩占位和拆掉() {
    let mut r = Rig::new();
    let p = hook(&mut r);
    assert!(r.click(p, st("cow_carcass", 1), false).is_none());
    assert_eq!(r.prop(p - IVec3::Y, "dummy"), Some("1"));
    assert_eq!(r.prop(p - IVec3::Y * 2, "dummy"), Some("2"));
    // 点下面的占位格也算：拿桶放血
    let left = r.click(p - IVec3::Y * 2, st("bucket", 1), false);
    assert!(left.is_none(), "{left:?}");
    r.run(1);
    assert!(r.loose().contains_key("blood_fluid_bucket"), "{:?}", r.loose());
    assert_eq!(r.edit(|e| butchercraft::station::data(e, p).stage), 1);
    // 拆掉钩子：占位跟着没，挂着的牛也没了（不撒）
    r.sweep();
    r.put(AIR, [0, 67, 0]);
    r.run(1);
    assert_eq!(r.at(p - IVec3::Y), AIR);
    assert_eq!(r.at(p - IVec3::Y * 2), AIR);
    assert!(!r.loose().contains_key("cow_carcass"));
}

/// 场景「绞一份肉」（后一半是从引擎搬过来的）
#[test]
fn 绞一份肉() {
    let mut r = Rig::new();
    let p = r.put(block("grinder"), [3, 64, 0]);
    assert!(r.click(p, st("grinder_tip", 1), false).is_none());
    assert!(r.click(p, st("beef_scraps", 4), false).is_none());
    let turns = recipes().grinder[0].grinds;
    for _ in 0..turns {
        r.click(p, None, false);
    }
    r.run(1);
    assert!(r.loose().is_empty(), "没摇够不该掉东西：{:?}", r.loose());
    r.click(p, None, false);
    r.run(1);
    assert_eq!(r.loose().get("ground_beef"), Some(&2), "{:?}", r.loose());
    assert_eq!(r.slot(p, 0), Some(("beef_scraps", 3)));
}

/// 灌肠头要有肠衣才出。
#[test]
fn 灌肠要肠衣() {
    let mut r = Rig::new();
    let p = r.put(block("grinder"), [3, 64, 0]);
    let tip = st("extruder_tip", 1).unwrap().id;
    let g = recipes().grinder.iter().find(|g| g.tip.contains(&tip)).expect("应有用灌肠头的配方");
    r.click(p, st("extruder_tip", 1), false);
    r.click(p, Some(modapi::Stack::new(g.input[0], g.count)), false);
    let out = short(&Some(g.out.clone())).unwrap().0;
    for _ in 0..=g.grinds {
        r.click(p, None, false);
    }
    r.run(1);
    assert!(!r.loose().contains_key(out), "没有肠衣不该出：{:?}", r.loose());
    let casing = sim::rules::rules().tag("butchercraft:sausage_casing")[0];
    assert!(r.click(p, Some(modapi::Stack::new(casing, 1)), false).is_none(), "肠衣应装进去");
    for _ in 0..=g.grinds {
        r.click(p, None, false);
    }
    r.run(1);
    assert!(r.loose().contains_key(out), "{:?}", r.loose());
}

/// 场景「宰一头牛」
#[test]
fn 宰一头牛() {
    let mut r = Rig::new();
    let id = r.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.5));
    r.click_mob(id, st("butcher_knife", 1));
    r.hold(None, false);
    r.run(2);
    assert!(!r.g.mobs.get(id).is_some_and(|m| m.alive()), "牛应死了");
    let got = r.loose();
    assert!(got.contains_key("cow_carcass"), "{got:?}");
    assert!(!got.contains_key("beef") && !got.contains_key("leather"), "不该掉平常的：{got:?}");
}

/// 没剪过毛的大羊先掉羊毛；小的什么都不掉；别的刀宰的照平常掉。
#[test]
fn 屠宰刀和羊() {
    let mut r = Rig::new();
    let id = r.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 0.5));
    r.click_mob(id, st("butcher_knife", 1));
    r.hold(None, false);
    r.run(2);
    let got = r.loose();
    assert!(got.keys().any(|k| k.ends_with("_wool")), "{got:?}");
    assert!(got.contains_key("sheep_carcass") && !got.contains_key("mutton"), "{got:?}");
    r.sweep();
    let lamb = r.g.mobs.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 0.5), true, false);
    r.click_mob(lamb, st("butcher_knife", 1));
    r.hold(None, false);
    r.run(2);
    assert!(r.loose().is_empty(), "小羊不该掉东西：{:?}", r.loose());
    let i = r.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 0.5));
    let k = r.g.mobs.find(i).unwrap();
    let who = r.g.id;
    r.g.mobs.hurt(&|_: IVec3| AIR, k, 999.0, who, None, 0.0);
    r.run(2);
    assert!(!r.loose().contains_key("cow_carcass"), "不是屠宰刀宰的照平常掉：{:?}", r.loose());
}

/// 背着一包尸体过 `n` 刻。
fn carry(r: &mut Rig, armor: [Slot; 4], n: usize) {
    r.g.inv.items.iter_mut().for_each(|s| *s = st("cow_carcass", 1));
    r.g.inv.armor = armor;
    r.run(n);
}

/// 场景「围裙挡血」
#[test]
fn 围裙挡血() {
    // 不穿：一百多刻里就沾上了（36 件，每件每刻千分之一）
    let mut r = Rig::new();
    carry(&mut r, [const { None }; 4], 600);
    assert!(r.has("blood_trail") && r.has("blood_splatter"));
    let mut r = Rig::new();
    let (boots, apron) = (st("boots", 1), st("apron", 1));
    carry(&mut r, [boots.clone(), apron.clone(), None, None], 600);
    assert!(!r.has("blood_trail") && !r.has("blood_splatter"));
    for (k, was) in [(0, boots), (1, apron)] {
        let now = r.g.inv.armor[k].clone().expect("还没磨坏");
        assert_ne!(now.damage, was.unwrap().damage, "{} 应磨了", now.name());
    }
}

/// 从引擎搬过来的：围裙穿在盔甲架的腿上，点腿取下来。
#[test]
fn 盔甲架穿围裙() {
    let mut r = Rig::new();
    r.edit(|e| {
        assert!(e.put_stand(IVec3::new(3, 64, 3), 10.0));
        assert_eq!(e.use_stand(0, st("apron", 1), DVec3::new(3.5, 65.7, 3.5)), Some(None));
        assert!(e.lv.stands[0].gear[sim::things::LEGS].is_some());
        assert_eq!(short(&e.use_stand(0, None, DVec3::new(3.5, 64.6, 3.5)).flatten()), Some(("apron", 1)));
    });
}

/// 戴上口罩、手套就去掉恶臭、手污。
#[test]
fn 口罩手套() {
    let mut r = Rig::new();
    for e in ["pungent_reek", "dirty_hands"] {
        r.g.player.affect(effect(e), 3600, 0);
    }
    r.run(3);
    assert!(r.has("pungent_reek") && r.has("dirty_hands"));
    (r.g.inv.items[5], r.g.inv.armor[2]) = (st("mask", 1), st("gloves", 1));
    r.run(3);
    assert!(!r.has("pungent_reek") && !r.has("dirty_hands"));
}

/// 场景「肥皂」
#[test]
fn 肥皂() {
    let mut r = Rig::new();
    for e in ["pungent_reek", "dirty_hands", "blood_trail", "blood_splatter"] {
        r.g.player.affect(effect(e), 3600, 0);
    }
    r.g.player.affect(Effect::Speed, 3600, 0);
    r.use_item(st("soap", 1));
    // mod-item-actions「搓肥皂」：每刻冒泡，没有吃的声音和碎屑
    r.g.lv.events.clear();
    for i in 0..30 {
        r.g.hands_on.events.clear();
        r.tick();
        assert!(r.g.hands_on.eating.is_some(), "第 {i} 刻还在搓");
        assert!(!r.g.hands_on.events.iter().any(|e| matches!(e, game::interact::Event::Crumbs { .. })), "不该掉碎屑");
        assert!(!r.g.player.sounds.iter().any(|s| s.0 == "entity.generic.eat"), "不该有吃的声音");
    }
    assert!(r.has("pungent_reek"), "还没搓完");
    r.run(6);
    for e in ["pungent_reek", "dirty_hands", "blood_trail", "blood_splatter"] {
        assert!(!r.has(e), "{e} 应洗掉了");
    }
    assert!(r.g.player.vitals.has(Effect::Speed), "别的效果应还在");
    assert_eq!(r.held().map(|s| (s.name(), s.damage)), Some(("butchercraft:soap", 1)));
}

/// 一身臭味吃不下东西；脏手吃完会饿。
#[test]
fn 臭味和脏手() {
    let mut r = Rig::new();
    r.g.player.vitals.food = 10;
    r.g.player.affect(effect("pungent_reek"), 3600, 0);
    r.use_item(st("bread", 2));
    r.run(40);
    assert_eq!(short(&r.held()), Some(("bread", 2)));
    assert!(r.g.player.vitals.has(Effect::Nausea));
    let mut r = Rig::new();
    r.g.player.vitals.food = 10;
    r.g.player.affect(effect("dirty_hands"), 3600, 0);
    r.use_item(st("bread", 2));
    r.run(40);
    assert_eq!(short(&r.held()), Some(("bread", 1)));
    assert!(r.g.player.vitals.has(Effect::Hunger), "三种里总有饥饿");
}

/// 戴着牛头套，牛跟着走；戴着猪头套，牛不理。
#[test]
fn 头套引动物() {
    for (hood, follows) in [("cow_hood", true), ("pig_hood", false)] {
        let mut r = Rig::new();
        r.g.inv.armor[3] = st(hood, 1);
        let id = r.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 5.5));
        r.run(200);
        let away = r.g.mobs.get(id).expect("牛应还在").pos.distance(r.g.player.pos);
        if follows {
            assert!(away < 3.5, "戴着 {hood} 应走到跟前，还差 {away}");
        } else {
            assert!(away > 3.5, "戴着 {hood} 不该来，现在 {away}");
        }
    }
}

/// 兽皮要有地方铺，底下空了就没了；屠宰台朝着人看的方向。
#[test]
fn 摆放() {
    let mut r = Rig::new();
    let p = IVec3::new(2, 64, 0);
    r.click(p - IVec3::Y, st("cow_hide", 1), false);
    assert_eq!(r.at(p), reg().with(block("cow_hide_carpet"), "facing", reg().get(r.at(p), "facing").expect("应铺上了")));
    r.put(AIR, [2, 63, 0]);
    r.run(1);
    assert_eq!(r.at(p), AIR);
    r.g.player.y_rot = 0.0;
    r.click(IVec3::new(4, 63, 0), st("butcher_block_block_item", 1), false);
    assert_eq!(r.prop(IVec3::new(4, 64, 0), "facing"), Some("south"));
    r.click(IVec3::new(6, 63, 0), st("meat_hook_item", 1), false);
    assert_eq!(r.prop(IVec3::new(6, 64, 0), "facing"), Some("north"));
}
