//! 场景测试：vanilla-extra-zombie-villager（specs/vanilla-extra-zombie-villager/spec.md），不读官方 jar 的。

use crate::vanilla_extra::{kind, put, scene};
use modapi::{Attribute, DVec3, EntitySpawnReason as Why, IVec3};
use modtest::{Game, sim};
use sim::level::View;
use sim::mob::{Env, Mobs};
use std::collections::BTreeSet;
use std::sync::Arc;
use vanilla_extra::zombie::ZombieData;
use vanilla_extra::zombie_villager::{PROFESSIONS, TYPES, VillagerData};
use world::biome::{Biomes, Tags};
use world::{AIR, BiomeKey, BlockId, STONE};

const MIDNIGHT: i64 = 18_000;

fn own(m: &Mobs, id: u32) -> VillagerData {
    m.get(id).expect("还在").data::<ZombieData>().expect("僵尸的字段").villager
}

/// 平地，到处是同一个群系。
struct Land(Arc<Biomes>, &'static str);

impl View for Land {
    fn block(&self, p: IVec3) -> BlockId {
        if p.y < 64 { STONE } else { AIR }
    }
    fn light(&self, _: IVec3) -> [u8; 2] {
        [15, 0]
    }
    fn growing(&self, _: i32, _: i32) -> u128 {
        0
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
    fn climate(&self, _: i32, _: i32) -> world::climate::Climate {
        world::climate::Climate::PLAINS
    }
    fn biome_at(&self, _: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of(self.1))
    }
    fn is_biome(&self, _: IVec3, name: &str) -> Option<bool> {
        Some(self.0.is(BiomeKey::of(self.1), name))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.0)
    }
}

/// 在这个群系里放一只走一刻，穿的是哪儿的衣服。
fn dressed(g: &Game, biome: &'static str, natural: bool) -> &'static str {
    let json = r##"{"temperature": 0.8, "downfall": 0.9, "has_precipitation": true, "effects": {"water_color": "#3f76e4"}}"##;
    let land = Land(Arc::new(Biomes::from_json(&[(biome, json)], Tags::new()).expect("假群系")), biome);
    let pos = DVec3::new(0.5, 64.0, 0.5);
    let env = Env { pos, eye: pos + DVec3::Y * 1.62, ..g.env() };
    let mut m = Mobs::new(7);
    let id = m.spawn(kind("zombie_villager"), pos + DVec3::X * 6.0, false, false);
    if natural {
        m.finalize_spawn(id, Why::Natural, &mut None);
        assert!(own(&m, id).profession.is_some(), "生成出来就有职业，不等第一刻");
    }
    m.tick(&land, &env);
    let d = own(&m, id);
    assert_eq!((d.finalized, d.level), (natural, 1));
    TYPES[d.ty as usize].0
}

// vanilla-extra-zombie-villager / 衣服和职业 / 照群系穿
#[test]
fn clothes_follow_the_biome() {
    let (g, _rules) = scene(MIDNIGHT);
    for (ty, biomes) in TYPES {
        for b in biomes {
            let full: &'static str = format!("minecraft:{b}").leak();
            assert_eq!(dressed(&g, full, true), ty, "{b}");
        }
    }
    assert_eq!(dressed(&g, "minecraft:forest", true), "plains");
    assert_eq!(dressed(&g, "minecraft:desert", false), "plains", "不是生成出来的不换");
}

// vanilla-extra-zombie-villager / 衣服和职业 / 职业随便抽、存了再读
#[test]
fn professions_are_random_and_saved() {
    let (mut g, _rules) = scene(MIDNIGHT);
    g.prey = false;
    let ids: Vec<u32> = (0..300).map(|_| put(&mut g, "zombie_villager", 8.0)).collect();
    g.mob_ticks(1);
    let seen: BTreeSet<&str> = ids.iter().map(|&id| PROFESSIONS[own(&g.mobs, id).profession.expect("第一刻就抽好") as usize]).collect();
    assert_eq!(seen.len(), 15, "{seen:?}");
    let id = *ids.iter().find(|&&id| own(&g.mobs, id).profession == Some(5)).expect("有农民");
    let was = own(&g.mobs, id);
    let saved = g.mobs.get(id).unwrap().save_ext();
    let copy = put(&mut g, "zombie_villager", 8.0);
    let hooks = g.hooks.clone();
    g.mobs.get_mut(copy).unwrap().load_ext(&saved, &hooks);
    g.mob_ticks(1);
    let now = own(&g.mobs, copy);
    assert_eq!((now.ty, now.profession, now.level), (was.ty, was.profession, was.level));
}

// vanilla-extra-zombie-villager / 衣服和职业 / 用命令摆出来
#[test]
fn commands_dress_it() {
    let _setup = scene(MIDNIGHT);
    let mut g = modtest::commandhost::CommandGame::new();
    g.ok(r#"summon minecraft:zombie_villager 5 64 5 {VillagerData:{type:"minecraft:desert",profession:"minecraft:farmer",level:3}}"#);
    let id = g.host.game.mobs.list.iter().find(|m| m.kind == kind("zombie_villager")).expect("召唤出来了").id;
    let look = |g: &modtest::commandhost::CommandGame| {
        let v = own(&g.host.game.mobs, id);
        (TYPES[v.ty as usize].0, PROFESSIONS[v.profession.expect("写了职业") as usize], v.level)
    };
    assert_eq!(look(&g), ("desert", "farmer", 3));
    // 只改一项，别的留着；没写的项是默认值
    g.ok(r#"data merge entity @e[type=minecraft:zombie_villager,limit=1] {VillagerData:{profession:"minecraft:cleric"}}"#);
    assert_eq!(look(&g), ("desert", "cleric", 3));
    g.ok(r#"summon minecraft:zombie_villager 9 64 9 {VillagerData:{type:"minecraft:snow"}}"#);
    let other = g.host.game.mobs.list.iter().find(|m| m.kind == kind("zombie_villager") && m.id != id).expect("第二只").id;
    let v = own(&g.host.game.mobs, other);
    assert_eq!((TYPES[v.ty as usize].0, v.profession, v.level), ("snow", Some(0), 1));
}

// vanilla-extra-zombie-villager / 僵尸村民 / 和僵尸一样打人
#[test]
fn it_fights_like_a_zombie() {
    let (mut g, _rules) = scene(MIDNIGHT);
    let id = put(&mut g, "zombie_villager", 6.0);
    let m = g.mobs.get(id).unwrap();
    assert_eq!((m.health, m.attribute_value(Attribute::AttackDamage), m.attribute_value(Attribute::Armor)), (20.0, 3.0, 2.0));
    for _ in 0..300 {
        g.mob_ticks(1);
        if let Some(hit) = g.struck.first() {
            assert_eq!((hit.0, hit.1), (kind("zombie_villager"), 3.0));
            return;
        }
    }
    panic!("300 刻没打到玩家");
}
