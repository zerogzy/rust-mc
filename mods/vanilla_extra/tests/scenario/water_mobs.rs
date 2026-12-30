//! 场景测试：vanilla-extra-water-mobs（specs/vanilla-extra-water-mobs/spec.md），不读官方 jar 的。

use crate::slime_bat::{LAND, born};
use crate::vanilla_extra::{kind, put, scene};
use modapi::{Cmd, DVec3, Effect, EntitySpawnReason as Why, IVec3};
use modtest::sim;
use modtest::{Game, RulesDir, block};
use sim::level::{Event, View};
use sim::mob::{Kind, Mob};
use std::collections::BTreeSet;
use vanilla_extra::fish::{COMMON_VARIANTS, FishData, PATTERNS, SALMON, pack_variant, unpack_variant};
use vanilla_extra::squid::SquidData;
use std::sync::Arc;
use world::biome::Biomes;
use world::climate::Climate;
use world::{AIR, BiomeKey, BlockId, LevelHeight, STONE};

const NOON: i64 = 6_000;

/// 地面往下挖的水池：x、z 从 -12 到 12（中心在玩家东边 20 格），y 从 56 到 63。
fn pond() -> (Game, RulesDir) {
    let (mut g, rules) = scene(NOON);
    g.prey = false;
    let (water, c) = (block("water"), centre(&g).floor().as_ivec3());
    for x in -12..=12 {
        for z in -12..=12 {
            for y in 56..64 {
                g.world.set(IVec3::new(c.x + x, y, c.z + z), water);
            }
        }
    }
    (g, rules)
}

/// 水池正中，水面下 4 格。
fn centre(g: &Game) -> DVec3 {
    DVec3::new(g.player.pos.x + 20.0, 60.0, g.player.pos.z)
}

fn swimming(g: &mut Game, name: &str) -> u32 {
    let at = centre(g);
    g.mobs.spawn(kind(name), at, false, false)
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).expect("还在")
}

fn fish(g: &Game, id: u32) -> FishData {
    mob(g, id).data::<FishData>().expect("鱼自己的字段").clone()
}

fn squid(g: &Game, id: u32) -> SquidData {
    mob(g, id).data::<SquidData>().expect("鱿鱼自己的字段").clone()
}

/// 这一局到现在响过几次这个声音。
fn heard(g: &Game, name: &str) -> usize {
    g.sounds().iter().filter(|s| s.0.contains(name)).count() + g.mobs.out.events.iter().filter(|e| format!("{e:?}").contains(name)).count()
}

fn in_water(g: &Game, p: DVec3) -> bool {
    g.world.block(p.floor().as_ivec3()) == block("water")
}

// vanilla-extra-water-mobs / 水里的生物 / 大小和血
#[test]
fn sizes_and_health() {
    let (mut g, _rules) = pond();
    let table = [("cod", 3.0, 0.5, 0.3), ("salmon", 3.0, 0.7, 0.4), ("tropical_fish", 3.0, 0.5, 0.4), ("pufferfish", 3.0, 0.35, 0.35), ("squid", 10.0, 0.8, 0.8), ("glow_squid", 10.0, 0.8, 0.8)];
    for (name, hp, w, h) in table {
        let id = swimming(&mut g, name);
        let m = mob(&g, id);
        assert_eq!((m.health, m.max_hp()), (hp, hp), "{name}");
        assert!((m.width() - w).abs() < 1e-6 && (m.height() - h).abs() < 1e-6, "{name}：{} × {}", m.width(), m.height());
        assert_eq!(m.cube_size(), None, "{name} 不是方块怪");
    }
}

/// 鱼往水面的路点游，到了才停，剩下的冲劲会把它带出水面。能冲多高、多久，是另外拿 26.3 的公式算出来的，没有放宽：
/// `FishMoveControl.tick`（眼睛在水里每刻加 0.005；速度每刻往 0.7 靠 1/8；竖直再加速度的 0.1）、
/// `AbstractFish.travelInWater`（乘 0.9、减 0.005）、`LivingEntity.travelInAir`（减 0.08、乘 0.98）、
/// `PathNavigation.followThePath`（竖直差不到 0.5 格算到了，一刻过一个路点）。
/// 直着往上游最快，所以只算竖直的：水是 y 56 到 63，水面 63 又 8/9；起点每隔 0.005 格试一个，
/// 半路带着速度重新找路的也算上。最坏的是脚高过 64 有 1.1491 格、连着 11 刻。
const OUT_HEIGHT: f64 = 1.15;
const OUT_TICKS: i32 = 11;

// vanilla-extra-water-mobs / 水里的生物 / 鱼在水里游
#[test]
fn fish_swim_and_stay_in() {
    for name in ["cod", "salmon", "tropical_fish", "pufferfish"] {
        let (mut g, _rules) = pond();
        let id = swimming(&mut g, name);
        let from = mob(&g, id).pos;
        let (mut far, mut moved, mut sideways, mut out) = (0.0f64, 0, 0, 0);
        for t in 0..600 {
            let a = mob(&g, id).pos;
            g.mob_ticks(1);
            let m = mob(&g, id);
            out = if in_water(&g, m.pos) { 0 } else { out + 1 };
            assert!(out <= OUT_TICKS && m.pos.y <= 64.0 + OUT_HEIGHT, "{name} 第 {t} 刻出了水 {out} 刻：{}", m.pos);
            far = far.max(m.pos.distance(from));
            let d = (m.pos - a).with_y(0.0);
            assert!(d.length() < 0.5, "{name} 第 {t} 刻跳了一截：{}", d.length());
            if d.length() > 0.02 {
                moved += 1;
                let yaw = (m.yaw as f64).to_radians();
                sideways += (d.normalize().dot(DVec3::new(-yaw.sin(), 0.0, yaw.cos())) < 0.5) as u32;
            }
        }
        assert!(far > 2.0 && moved > 60, "{name} 游了 {far:.2} 格，动了 {moved} 刻");
        assert!(sideways * 4 < moved, "{name} 动的 {moved} 刻里 {sideways} 刻是横着、倒着的");
        assert_eq!(mob(&g, id).health, 3.0);
    }
}

// vanilla-extra-water-mobs / 水里的生物 / 离了水
#[test]
fn stranded_fish_flop_and_die() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = put(&mut g, "cod", 15.0);
    let mut up = false;
    for _ in 0..200 {
        g.mob_ticks(1);
        up |= mob(&g, id).pos.y > 64.2;
    }
    assert!(up && heard(&g, "entity.cod.flop") > 5, "在地上扑腾，有声音");
    assert_eq!((mob(&g, id).health, fish(&g, id).air), (3.0, 100));
    // 第 320 刻憋第一口，再过 20 刻第二口，一口 2 点
    g.mob_ticks(115);
    assert_eq!(mob(&g, id).health, 3.0);
    g.mob_ticks(10);
    assert_eq!(mob(&g, id).health, 1.0);
    g.mob_ticks(20);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "憋死了");
}

/// 一群 `n` 条，走自然生成。
fn school(g: &mut Game, name: &str, n: usize) -> Vec<u32> {
    let mut group = None;
    (0..n)
        .map(|_| {
            let id = swimming(g, name);
            g.mobs.finalize_spawn(id, Why::Natural, &mut group);
            id
        })
        .collect()
}

// vanilla-extra-water-mobs / 成群 / 跟着带头的
#[test]
fn schools_follow_their_leader() {
    let (mut g, _rules) = pond();
    let ids = school(&mut g, "cod", 6);
    assert_eq!((fish(&g, ids[0]).leader, fish(&g, ids[0]).school), (None, 6));
    assert!(ids[1..].iter().all(|&i| fish(&g, i).leader == Some(ids[0])));
    let mut worst = 0.0f64;
    for t in 0..600 {
        g.mob_ticks(1);
        if t > 100 {
            let at = mob(&g, ids[0]).pos;
            worst = ids[1..].iter().map(|&i| mob(&g, i).pos.distance(at)).fold(worst, f64::max);
        }
    }
    assert!(worst < 11.0, "离带头的最远 {worst:.2} 格");
}

// vanilla-extra-water-mobs / 成群 / 散着的自己凑一群
#[test]
fn loose_fish_join_up() {
    let (mut g, _rules) = pond();
    let ids: Vec<u32> = (0..4).map(|_| swimming(&mut g, "salmon")).collect();
    for _ in 0..600 {
        g.mob_ticks(1);
        let all: Vec<FishData> = ids.iter().map(|&i| fish(&g, i)).collect();
        let led = all.iter().filter(|d| d.leader.is_some()).count();
        if led == 3 {
            assert_eq!(all.iter().map(|d| d.school).max(), Some(4));
            return;
        }
    }
    panic!("600 刻还没凑成一群");
}

// vanilla-extra-water-mobs / 花色和个头 / 鲑鱼三种个头
#[test]
fn salmon_come_in_three_sizes() {
    let (mut g, _rules) = pond();
    let mut n = [0u32; 3];
    for _ in 0..300 {
        let id = school(&mut g, "salmon", 1)[0];
        let v = fish(&g, id).variant as usize;
        assert!((mob(&g, id).width() - 0.7 * SALMON[v].1).abs() < 1e-6);
        n[v] += 1;
        g.mobs.list.clear();
    }
    // 30、50、15 份
    assert!(n[2] > 0 && n[2] < n[0] && n[0] < n[1], "{n:?}");
}

// vanilla-extra-water-mobs / 花色和个头 / 热带鱼
#[test]
fn tropical_fish_share_a_common_look() {
    // 小丑鱼在原版里的 Variant
    assert_eq!(pack_variant(COMMON_VARIANTS[0]), 117_506_305);
    for v in COMMON_VARIANTS {
        assert_eq!(unpack_variant(pack_variant(v)), v);
    }
    let common: BTreeSet<i32> = COMMON_VARIANTS.into_iter().map(pack_variant).collect();
    let (mut g, _rules) = pond();
    let mut odd = 0;
    for _ in 0..200 {
        let ids = school(&mut g, "tropical_fish", 3);
        let looks: Vec<i32> = ids.iter().map(|&i| fish(&g, i).variant).collect();
        if common.contains(&looks[0]) {
            assert!(looks.iter().all(|&l| l == looks[0]), "一群一个样：{looks:?}");
        } else {
            odd += 1;
        }
        assert!(looks.iter().all(|&l| PATTERNS.iter().any(|p| p.1 == unpack_variant(l).0)));
        g.mobs.list.clear();
    }
    assert!((5..45).contains(&odd), "十群里约一群是怪花色：{odd}");
}

// vanilla-extra-water-mobs / 存盘 / 存了再读
#[test]
fn looks_survive_a_save() {
    let (mut g, _rules) = pond();
    for name in ["salmon", "tropical_fish", "pufferfish", "glow_squid"] {
        let id = swimming(&mut g, name);
        let m = g.mobs.get_mut(id).unwrap();
        if let Some(d) = m.data_mut::<FishData>() {
            (d.variant, d.puff, d.air, d.from_bucket) = (2, 1, 77, true);
        }
        if let Some(d) = m.data_mut::<SquidData>() {
            d.dark_ticks = 55;
        }
        let saved = m.save_ext();
        let copy = swimming(&mut g, name);
        let hooks = g.hooks.clone();
        g.mobs.get_mut(copy).unwrap().load_ext(&saved, &hooks);
        match name {
            "glow_squid" => assert_eq!(squid(&g, copy).dark_ticks, 55),
            _ => {
                let d = fish(&g, copy);
                assert_eq!((d.air, d.from_bucket), (77, true), "{name}");
                assert_eq!(if name == "pufferfish" { d.puff } else { d.variant - 1 }, 1, "{name}");
            }
        }
    }
}

// vanilla-extra-water-mobs / 河豚 / 有人靠近就鼓起来
#[test]
fn pufferfish_puff_up_and_sting() {
    let (mut g, _rules) = pond();
    let id = swimming(&mut g, "pufferfish");
    g.mob_ticks(20);
    assert_eq!(fish(&g, id).puff, 0, "没人的时候瘪着");
    // 创造模式的吓不着它
    g.player.pos = mob(&g, id).pos + DVec3::X;
    g.mob_ticks(20);
    assert_eq!(fish(&g, id).puff, 0, "打不着的人不算");
    g.prey = true;
    let puffer = |g: &mut Game| g.player.pos = mob(g, id).pos + DVec3::X;
    let mut seen = Vec::new();
    for _ in 0..60 {
        puffer(&mut g);
        g.mob_ticks(1);
        let p = fish(&g, id).puff;
        if seen.last() != Some(&p) {
            seen.push(p);
        }
    }
    assert_eq!(seen.last(), Some(&2), "{seen:?}");
    assert!(seen.contains(&1), "先鼓一半：{seen:?}");
    assert!((mob(&g, id).width() - 0.7).abs() < 1e-6);
    assert!(heard(&g, "entity.puffer_fish.blow_up") >= 2);
    // 碰着它
    g.struck.clear();
    for _ in 0..40 {
        g.player.pos = mob(&g, id).pos;
        g.mob_ticks(1);
        if let Some(hit) = g.struck.first() {
            assert_eq!((hit.0, hit.1), (kind("pufferfish"), 3.0));
            break;
        }
    }
    assert!(!g.struck.is_empty(), "碰着该被扎");
    // 走开以后一档一档瘪下去
    g.prey = false;
    g.player.pos -= DVec3::X * 40.0;
    g.mob_ticks(140);
    assert_eq!(fish(&g, id).puff, 0);
    assert!(heard(&g, "entity.puffer_fish.blow_out") >= 2);
}

// vanilla-extra-water-mobs / 河豚 / 扎别的生物
#[test]
fn pufferfish_poison_mobs_but_not_fish() {
    let (mut g, _rules) = pond();
    let id = swimming(&mut g, "pufferfish");
    let cod = swimming(&mut g, "cod");
    g.mob_ticks(60);
    assert_eq!((fish(&g, id).puff, mob(&g, cod).health), (0, 3.0), "鱼吓不着它");
    // 牛会中毒（僵尸是亡灵，不会），10 点血，扎一下 2～3 点
    let at = centre(&g);
    let cow = g.mobs.spawn(Kind::Cow, at, false, false);
    let full = mob(&g, cow).health;
    for _ in 0..60 {
        let at = mob(&g, id).pos;
        g.mobs.get_mut(cow).unwrap().pos = at;
        g.mob_ticks(1);
        if mob(&g, cow).effects.iter().any(|e| e.effect == Effect::Poison) {
            assert!(mob(&g, cow).health < full);
            return;
        }
    }
    panic!("碰了 60 刻没中毒");
}

// vanilla-extra-water-mobs / 鱿鱼 / 一张一合地游
#[test]
fn squid_pulse_through_the_water() {
    let (mut g, _rules) = pond();
    let id = swimming(&mut g, "squid");
    let (mut open, mut shut, mut far, mut jump) = (0, 0, 0.0f64, 0.0f64);
    let from = mob(&g, id).pos;
    for _ in 0..400 {
        let a = mob(&g, id).pos;
        g.mob_ticks(1);
        let d = squid(&g, id);
        assert!((0.0..=0.7855).contains(&d.tentacle_angle[1]), "{d:?}");
        open += (d.tentacle_angle[1] > 0.6) as u32;
        shut += (d.tentacle_angle[1] < 0.05) as u32;
        far = far.max(mob(&g, id).pos.distance(from));
        jump = jump.max(mob(&g, id).pos.distance(a));
    }
    assert!(open > 20 && shut > 20, "张开 {open} 刻，合上 {shut} 刻");
    assert!(far > 1.5 && jump < 0.5, "游了 {far:.2} 格，一刻最多 {jump:.2}");
}

// vanilla-extra-water-mobs / 鱿鱼 / 挨打就喷墨逃走
#[test]
fn squid_ink_when_hurt() {
    for (name, ink) in [("squid", "minecraft:squid_ink"), ("glow_squid", "minecraft:glow_squid_ink")] {
        let (mut g, _rules) = pond();
        let id = swimming(&mut g, name);
        g.mob_ticks(5);
        let i = g.mobs.list.iter().position(|m| m.id == id).unwrap();
        // 玩家在它西边 3 格打它一下
        g.player.pos = mob(&g, id).pos - DVec3::X * 3.0;
        g.mobs.out.events.clear();
        g.lv.events.clear();
        let from = g.player.pos;
        assert!(g.mobs.hurt(&g.world, i, 2.0, sim::mob::PLAYER, Some(from), 0.0));
        let gap = mob(&g, id).pos.distance(g.player.pos);
        g.mob_ticks(1);
        let all: Vec<&Event> = g.mobs.out.events.iter().chain(&g.lv.events).collect();
        let puffs = all.iter().filter(|e| matches!(e, Event::Cmd(Cmd::Particles(p)) if p.particle.to_string() == ink)).count();
        assert_eq!(puffs, 30, "{name}");
        assert_eq!(heard(&g, ".squirt"), 1, "{name}");
        if name == "glow_squid" {
            assert!((98..=100).contains(&squid(&g, id).dark_ticks), "{}", squid(&g, id).dark_ticks);
        }
        g.mob_ticks(60);
        let now = mob(&g, id).pos.distance(g.player.pos);
        assert!(now > gap + 2.0, "{name} 该逃开：{gap:.2} → {now:.2}");
    }
}

// vanilla-extra-water-mobs / 鱿鱼 / 离了水
#[test]
fn stranded_squid_do_not_walk() {
    let (mut g, _rules) = scene(NOON);
    g.prey = false;
    let id = put(&mut g, "squid", 15.0);
    let from = mob(&g, id).pos;
    g.mob_ticks(200);
    assert!((mob(&g, id).pos - from).with_y(0.0).length() < 0.1, "不会走");
    g.mob_ticks(300);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "320 刻起每秒憋 2 点，10 点血");
}

/// 海：`top` 以下全是水，海底在 0。海平面是引擎默认的 63。
struct Sea {
    biomes: Arc<Biomes>,
    top: i32,
    light: [u8; 2],
}

impl View for Sea {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            ..0 => STONE,
            y if y <= self.top => block("water"),
            _ => AIR,
        }
    }
    fn light(&self, _: IVec3) -> [u8; 2] {
        self.light
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).unwrap()
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        self.top + 1
    }
    fn climate(&self, _: i32, _: i32) -> Climate {
        Climate::PLAINS
    }
    fn biome_at(&self, _: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of(LAND))
    }
    fn is_biome(&self, _: IVec3, name: &str) -> Option<bool> {
        Some(self.biomes.is(BiomeKey::of(LAND), name))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

/// 生成在多高：(个数, 最低, 最高)。
fn heights(name: &str, category: &str, top: i32, light: [u8; 2]) -> (usize, f64, f64) {
    let all = born(name, category, NOON, None, 1500, top, |biomes| Sea { biomes, top, light });
    all.iter().fold((all.len(), f64::MAX, f64::MIN), |(n, a, b), m| (n, a.min(m.pos.y), b.max(m.pos.y)))
}

// vanilla-extra-water-mobs / 在哪生成 / 鱼和鱿鱼在海面附近
#[test]
fn fish_spawn_near_the_surface() {
    for (name, category) in [("cod", "water_ambient"), ("salmon", "water_ambient"), ("tropical_fish", "water_ambient"), ("pufferfish", "water_ambient"), ("squid", "water_creature")] {
        let (n, low, _) = heights(name, category, 62, [15, 0]);
        // 生成以后还会往下游几格
        assert!(n > 0 && low > 40.0, "{name}：{n} 只，最低 {low}");
        assert_eq!(heights(name, category, 40, [15, 0]).0, 0, "{name}：海平面下 13 格以外的水不生成");
    }
}

// vanilla-extra-water-mobs / 在哪生成 / 发光鱿鱼在又深又黑的水里
#[test]
fn glow_squid_spawn_deep_in_the_dark() {
    let (n, _, high) = heights("glow_squid", "underground_water_creature", 62, [0, 0]);
    assert!(n > 0 && high < 40.0, "{n} 只，最高 {high}");
    assert_eq!(heights("glow_squid", "underground_water_creature", 62, [1, 0]).0, 0, "有一点光就不生成");
}
