//! 场景测试：vanilla-extra（openspec 变更 vanilla-extra-mobs，specs/vanilla-extra/spec.md）里要读官方 26.3 jar 的。
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。

use crate::vanilla_extra::{game, kind};
use modapi::DVec3;
use std::collections::BTreeMap;

/// 每种杀 300 只，返回 物品名 → 每只掉的个数的 (最多, 总数)。
fn drops(name: &str, by_player: bool) -> BTreeMap<&'static str, (u32, u32)> {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    let k = kind(name);
    let mut out: BTreeMap<&'static str, (u32, u32)> = BTreeMap::new();
    for _ in 0..300 {
        let id = g.mobs.spawn(k, DVec3::new(3.5, 64.0, 3.5), false, false);
        let mut one: BTreeMap<&'static str, u32> = BTreeMap::new();
        for s in g.kill(id, by_player) {
            *one.entry(s.name()).or_default() += s.count as u32;
        }
        for (n, c) in one {
            let e = out.entry(n).or_default();
            *e = (e.0.max(c), e.1 + c);
        }
    }
    out
}

// vanilla-extra / 僵尸 / 掉落
#[test]
fn zombie_drops() {
    let d = drops("zombie", true);
    assert_eq!(d["rotten_flesh"].0, 2, "{d:?}");
    // 平均 1 个
    assert!((240..=360).contains(&d["rotten_flesh"].1), "{d:?}");
    let rare: u32 = ["iron_ingot", "carrot", "potato"].iter().filter_map(|n| d.get(n)).map(|c| c.1).sum();
    assert!((1..=24).contains(&rare), "2.5%：{d:?}");
    let d = drops("zombie", false);
    assert_eq!(d.keys().copied().collect::<Vec<_>>(), ["rotten_flesh"], "不是玩家打死的只有腐肉");
}

// vanilla-extra / 骷髅 / 掉落
#[test]
fn skeleton_drops() {
    let d = drops("skeleton", false);
    assert_eq!((d["arrow"].0, d["bone"].0), (2, 2), "{d:?}");
    assert_eq!(d.len(), 2, "{d:?}");
}

// vanilla-extra / 蜘蛛 / 掉落
#[test]
fn spider_drops() {
    let d = drops("spider", true);
    assert_eq!((d["string"].0, d["spider_eye"].0), (2, 1), "{d:?}");
    // 个数是 -1..1 取整，三分之一
    assert!((70..=130).contains(&d["spider_eye"].1), "{d:?}");
    assert!(!drops("spider", false).contains_key("spider_eye"), "蜘蛛眼要玩家打死");
}

#[test]
fn creeper_drops() {
    let d = drops("creeper", true);
    assert_eq!((d.len(), d["gunpowder"].0), (1, 2), "{d:?}");
}

// 条件 `killed_by_player` 看的是 `lastHurtByPlayerMemoryTime`：玩家打过、100 刻以内别的原因死的也算
#[test]
fn recent_player_hit_counts() {
    let (mut g, _rules) = game();
    let k = kind("spider");
    let mut eyes = 0;
    for _ in 0..60 {
        let id = g.mobs.spawn(k, DVec3::new(3.5, 64.0, 3.5), false, false);
        let i = g.mobs.find(id).unwrap();
        g.mobs.shoot(&g.world, i, 1.0, DVec3::ZERO);
        g.mobs.get_mut(id).unwrap().invul = 0;
        eyes += g.kill(id, false).iter().filter(|s| s.name() == "spider_eye").count();
    }
    assert!(eyes > 0, "60 只里应有掉蜘蛛眼的");
}

// vanilla-extra / 开关 / 名单认得它们
#[test]
fn biome_lists_know_them() {
    use modtest::sim::mob::{biome_spawns::BiomeSpawns, types};
    use world::generator::{GeneratorContext, Registry};
    use world::generated::Generated;
    let _ = game();
    let jar = assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar");
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("预设 minecraft:normal");
    let generated = Generated::default();
    let ctx = GeneratorContext {
        seed: 1,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar.as_path()),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    let t = r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    let biomes = t.biome_data().expect("原版世界要有群系数据");
    let s = BiomeSpawns::build(biomes, &Default::default(), types::all());
    let mut unknown = std::collections::BTreeSet::new();
    for key in biomes.keys() {
        let lists = s.get(key).expect("每个群系都有名单");
        for c in types::MobCategory::ALL {
            unknown.extend(lists.of(c).iter().filter(|e| e.kind.is_none()).map(|e| e.id.clone()));
        }
    }
    assert_eq!(unknown.len(), 25, "引擎不认识的：{unknown:?}");
    let plains = s.get(world::BiomeKey::of("minecraft:plains")).unwrap().of(types::MobCategory::Monster);
    for name in ["zombie", "skeleton", "creeper", "spider"] {
        let id = format!("minecraft:{name}");
        assert_eq!(plains.iter().find(|e| e.id == id).unwrap_or_else(|| panic!("平原没有 {name}")).kind, Some(kind(name)));
    }
    // vanilla-extra-variants / 自然生成 / 名单认得它们
    let desert = s.get(world::BiomeKey::of("minecraft:desert")).unwrap().of(types::MobCategory::Monster);
    assert_eq!(desert.iter().find(|e| e.id == "minecraft:husk").expect("沙漠有尸壳").kind, Some(kind("husk")));
}

// vanilla-extra / 盔甲 / 合成得出来
#[test]
fn gear_is_craftable() {
    use modtest::sim::item::Stack;
    let _ = game();
    let rules = modtest::sim::rules::rules();
    let make = |pattern: [&str; 9]| {
        let grid = pattern.map(|n| if n.is_empty() { None } else { Some(Stack::named(n, 1).unwrap_or_else(|| panic!("没有 {n}"))) });
        rules.craft(&grid, 3).map(|s| (s.name(), s.count))
    };
    for (m, item) in [("leather", "leather"), ("copper", "copper_ingot"), ("iron", "iron_ingot"), ("golden", "gold_ingot"), ("diamond", "diamond")] {
        let x = item;
        for (piece, pattern) in [
            ("helmet", [x, x, x, x, "", x, "", "", ""]),
            ("chestplate", [x, "", x, x, x, x, x, x, x]),
            ("leggings", [x, x, x, x, "", x, x, "", x]),
            ("boots", [x, "", x, x, "", x, "", "", ""]),
        ] {
            let want = format!("{m}_{piece}");
            assert_eq!(make(pattern), Some((want.as_str(), 1)));
        }
    }
    assert_eq!(make(["", "stick", "string", "stick", "", "string", "", "stick", "string"]), Some(("bow", 1)));
    assert_eq!(make(["flint", "", "", "stick", "", "", "feather", "", ""]), Some(("arrow", 4)));
    // vanilla-extra-potions / 酿造材料 / 合成闪烁的西瓜片
    let (g, m) = ("gold_nugget", "melon_slice");
    assert_eq!(make([g, g, g, g, m, g, g, g, g]), Some(("glistering_melon_slice", 1)));
}

// vanilla-extra-variants / 外观和掉落 / 掉落
#[test]
fn variant_drops() {
    let bones = &["arrow", "bone", "tipped_arrow"][..];
    for (name, want) in [("stray", bones), ("bogged", bones), ("parched", bones), ("cave_spider", &["spider_eye", "string"])] {
        let d = drops(name, true);
        assert_eq!(d.keys().copied().collect::<Vec<_>>(), want, "{name}");
    }
    let d = drops("husk", true);
    assert_eq!(d["rotten_flesh"].0, 2, "{d:?}");
    assert!(!d.contains_key("rabbit_foot"), "骑着骆驼尸壳的才掉：{d:?}");
}

// vanilla-extra-potions / 骷髅变种掉药箭 / 各掉各的
#[test]
fn skeleton_variants_drop_their_own_tipped_arrows() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    for (name, want) in [("stray", "minecraft:slowness"), ("bogged", "minecraft:poison"), ("parched", "minecraft:weakness")] {
        let mut tipped = |by_player| -> Vec<_> {
            let mut one = || {
                let id = g.mobs.spawn(kind(name), DVec3::new(3.5, 64.0, 3.5), false, false);
                g.kill(id, by_player)
            };
            (0..100).flat_map(|_| one()).filter(|s| s.name() == "tipped_arrow").collect()
        };
        assert_eq!(tipped(false).len(), 0, "{name}：不是玩家打死的不掉");
        let list = tipped(true);
        // 0 或 1 支，各一半
        assert!((25..=75).contains(&list.len()), "{name}：{}", list.len());
        for s in &list {
            let potion = modapi::PotionContents::of(s).and_then(|c| c.potion).map(|p| p.get().id.as_str());
            assert_eq!((s.count, potion), (1, Some(want)), "{name}");
        }
    }
}

// vanilla-extra-variants / 剪沼骸 / 剪一次
#[test]
fn shearing_drops_two_mushrooms() {
    use modtest::sim::level::{Event, View};
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(kind("bogged"), DVec3::new(3.5, 64.0, 3.5), false, false);
    let (i, env) = (g.mobs.find(id).unwrap(), g.env());
    let mut n = [0, 0];
    for k in 0..2 {
        g.mobs.out.events.clear();
        g.mobs.interact(i, Some("shears"), &env, &|p| View::block(&g.world, p));
        for e in &g.mobs.out.events {
            if let Event::Throw { stack, .. } = e {
                assert!(["red_mushroom", "brown_mushroom"].contains(&stack.name()), "{}", stack.name());
                n[k] += stack.count;
            }
        }
    }
    assert_eq!(n, [2, 0]);
}

// vanilla-extra-slime-bat / 裂开 / 掉落
#[test]
fn slime_drops() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    assert_eq!((cube_drops(&mut g, "slime", 1, "slime_ball"), cube_drops(&mut g, "slime", 2, "slime_ball")), (vec![0, 1, 2], vec![0]), "只有最小的掉");
    assert!(drops("bat", true).is_empty(), "蝙蝠什么都不掉");
}

/// 玩家打死 300 只这么大的，只许掉 `item`，掉过几个。
fn cube_drops(g: &mut modtest::Game, name: &str, size: i32, item: &str) -> Vec<u32> {
    let mut counts = std::collections::BTreeSet::new();
    for _ in 0..300 {
        let id = g.mobs.spawn(kind(name), DVec3::new(3.5, 64.0, 3.5), false, false);
        vanilla_extra::slime::set_size(g.mobs.get_mut(id).unwrap(), size);
        let drops = g.kill(id, true);
        assert!(drops.iter().all(|s| s.name() == item), "{drops:?}");
        counts.insert(drops.iter().map(|s| s.count as u32).sum::<u32>());
    }
    counts.into_iter().collect()
}

// vanilla-extra-magma-cube / 岩浆怪 / 掉落
#[test]
fn magma_cube_drops() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    assert_eq!((cube_drops(&mut g, "magma_cube", 1, "magma_cream"), cube_drops(&mut g, "magma_cube", 2, "magma_cream")), (vec![0], vec![0, 1]), "大的才掉");
}

// vanilla-extra-polar-bear / 北极熊 / 掉落
#[test]
fn polar_bear_drops() {
    let d = drops("polar_bear", true);
    assert_eq!(d.keys().copied().collect::<Vec<_>>(), ["cod", "salmon"]);
    let [(cod_max, cod), (salmon_max, salmon)] = [d["cod"], d["salmon"]];
    assert_eq!((cod_max, salmon_max), (2, 2));
    // 权重 3 比 1，每次 0 到 2 条：300 只里鳕鱼 225 ± 24、鲑鱼 75 ± 14
    assert!((150..=300).contains(&cod) && (33..=117).contains(&salmon), "鳕鱼 {cod}，鲑鱼 {salmon}");
}

// vanilla-extra-enderman / 末影人 / 掉落
#[test]
fn enderman_drops() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let (mut g, _rules) = game();
    let mut counts = std::collections::BTreeSet::new();
    for _ in 0..300 {
        let id = g.mobs.spawn(kind("enderman"), DVec3::new(3.5, 64.0, 3.5), false, false);
        let drops = g.kill(id, true);
        assert!(drops.iter().all(|s| s.name() == "ender_pearl"), "{drops:?}");
        counts.insert(drops.iter().map(|s| s.count as u32).sum::<u32>());
    }
    assert_eq!(counts.into_iter().collect::<Vec<_>>(), [0, 1]);
}

// vanilla-extra-water-mobs / 水里的生物 / 掉落
#[test]
fn water_mob_drops() {
    for name in ["cod", "salmon", "tropical_fish", "pufferfish"] {
        let d = drops(name, true);
        assert_eq!(d.get(name), Some(&(1, 300)), "{name} 每条掉一条：{d:?}");
        let bones = d.get("bone_meal").copied().unwrap_or_default();
        // 5%
        assert!(bones.0 == 1 && (3..40).contains(&bones.1), "{name}：{d:?}");
        assert_eq!(d.len(), 2, "{name}：{d:?}");
    }
    for (name, sac) in [("squid", "ink_sac"), ("glow_squid", "glow_ink_sac")] {
        let d = drops(name, true);
        assert_eq!(d.len(), 1, "{d:?}");
        let (most, all) = d[sac];
        assert!(most == 3 && (500..700).contains(&all), "{name} 掉 1～3 个：{d:?}");
    }
}

// vanilla-extra-zombie-villager / 僵尸村民 / 掉落
#[test]
fn zombie_villager_drops() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..20 {
        seen.extend(drops("zombie_villager", true).into_keys());
    }
    assert!(seen.contains("rotten_flesh"), "{seen:?}");
    assert!(seen.iter().all(|n| ["rotten_flesh", "iron_ingot", "carrot", "potato"].contains(n)), "{seen:?}");
}
