//! 场景测试：vanilla-extra-magma-cube（specs/vanilla-extra-magma-cube/spec.md），不读官方 jar 的。

use crate::slime_bat::{Flat, born, born_on};
use crate::vanilla_extra::{kind, put, scene};
use modapi::{Attribute, Difficulty};
use modtest::Game;
use modtest::sim::mob::Mob;
use vanilla_extra::slime;
use world::STONE;

const NOON: i64 = 6_000;
const MIDNIGHT: i64 = 18_000;

fn sized(g: &mut Game, size: i32, d: f64) -> u32 {
    let id = put(g, "magma_cube", d);
    slime::set_size(g.mobs.get_mut(id).unwrap(), size);
    id
}

fn armor(m: &Mob) -> f64 {
    m.attribute_value(Attribute::Armor)
}

// vanilla-extra-magma-cube / 岩浆怪 / 大小
#[test]
fn size_sets_health_and_armour() {
    let (mut g, _rules) = scene(NOON);
    for (size, hp, plate, wide) in [(4, 16.0, 12.0, 2.08), (2, 4.0, 6.0, 1.04), (1, 1.0, 3.0, 0.52)] {
        let id = sized(&mut g, size, 5.0);
        let m = g.mobs.get(id).unwrap();
        assert_eq!((m.health, m.max_hp(), armor(m)), (hp, hp, plate), "大小 {size}");
        assert!((m.width() - wide).abs() < 1e-6, "大小 {size}：宽 {}", m.width());
    }
}

// vanilla-extra-magma-cube / 岩浆怪 / 跳得高
#[test]
fn it_jumps_high_and_slowly() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = sized(&mut g, 4, 8.0);
    let ground = g.mobs.get(id).unwrap().pos.y;
    let (mut top, mut rest, mut hops) = (0.0f64, 0, 0);
    // 等得最久的一跳：29 × 4 次，隔一刻数一次，加上在空中的二十来刻，不到 260 刻
    for t in 0..1200 {
        let a = g.mobs.get(id).unwrap().clone();
        g.mob_ticks(1);
        let b = g.mobs.get(id).unwrap();
        top = top.max(b.pos.y - ground);
        if a.on_ground && !b.on_ground {
            let up = b.pos.y - a.pos.y;
            assert!((up - 0.82).abs() < 1e-4, "第 {t} 刻起跳往上 {up}");
            // 间隔只在地上数，隔一刻数一次：岩浆怪至少 10 × 4 次，史莱姆最多 29 次（58 刻）
            assert!(hops == 0 || rest >= 79, "第 {t} 刻：落地才 {rest} 刻又跳");
            hops += 1;
        }
        rest = if b.on_ground { rest + 1 } else { 0 };
    }
    // 0.42 + 4 × 0.1 起跳，每刻先挪，再减 0.08、乘 0.98
    let (mut v, mut high) = (0.82f64, 0.0);
    while v > 0.0 {
        high += v;
        v = (v - 0.08) * 0.98;
    }
    assert!(hops >= 3 && (top - high).abs() < 1e-3, "跳了 {hops} 下，最高 {top:.4}，应是 {high:.4}");
}

// vanilla-extra-magma-cube / 岩浆怪碰着就打 / 小的也打人
#[test]
fn small_ones_hurt_too() {
    for (size, want) in [(1, 3.0), (4, 6.0)] {
        let (mut g, _rules) = scene(MIDNIGHT);
        sized(&mut g, size, 0.5);
        g.mob_ticks(40);
        assert_eq!(g.struck.first().map(|h| h.1), Some(want), "大小 {size}");
    }
}

// vanilla-extra-magma-cube / 岩浆怪 / 裂开
#[test]
fn it_splits_into_magma_cubes() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = sized(&mut g, 4, 8.0);
    g.kill(id, true);
    g.mob_ticks(25);
    let small = std::mem::take(&mut g.mobs.list);
    assert!((2..=4).contains(&small.len()), "{} 只", small.len());
    for m in &small {
        assert_eq!((m.kind, slime::size(m), m.health, armor(m)), (kind("magma_cube"), 2, 4.0, 6.0));
    }
}

// vanilla-extra-magma-cube / 岩浆怪 / 摔不伤烧不着
#[test]
fn falls_and_lava_do_nothing() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = sized(&mut g, 2, 8.0);
    let at = g.mobs.get(id).unwrap().pos.floor().as_ivec3();
    for x in -2..=2 {
        for z in -2..=2 {
            g.world.set(at + modapi::IVec3::new(x, 0, z), modtest::block("lava"));
        }
    }
    let m = g.mobs.get_mut(id).unwrap();
    (m.pos.y, m.old.y) = (m.pos.y + 20.0, m.pos.y + 20.0);
    let mut dipped = false;
    for _ in 0..100 {
        g.mob_ticks(1);
        let m = g.mobs.get(id).unwrap();
        dipped |= m.fire > 0 || m.wet;
        assert!(m.health == 4.0 && !m.on_fire(), "血 {}，着火 {}", m.health, m.on_fire());
    }
    assert!(dipped, "前提：掉进了岩浆");
}

// vanilla-extra-magma-cube / 岩浆怪 / 在哪生成
#[test]
fn it_spawns_in_any_light() {
    let flat = |light: [u8; 2]| move |biomes| Flat { biomes, floor: STONE, y: 64, roof: -100, light };
    assert!(!born("magma_cube", "monster", NOON, None, 1500, 64, flat([15, 15])).is_empty(), "亮的地方");
    assert!(!born("magma_cube", "monster", MIDNIGHT, None, 1500, 64, flat([0, 0])).is_empty(), "暗的地方");
    assert!(born_on(Difficulty::Peaceful, "magma_cube", "monster", MIDNIGHT, None, 1500, 64, flat([0, 0])).is_empty(), "和平难度");
}
