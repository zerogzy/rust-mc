//! 场景测试：原版世界远景里的树和雪（openspec 变更 terrain-features，specs/vanilla-features/spec.md「远景里的树和雪」，
//! 一个场景一个测试，另加一个「砍掉的树」）。
//!
//! - 「整个是这种群系的地方」由测试用 `levelgen` 的群系自己找（[`pieces`]），找不到就失败。
//! - 对照是真正生成的列（`Terrain::column`）。
//! - 要本机的官方 26.3 jar，没有就失败。

use levelgen::{MultiNoiseBiomeSource, WorldgenData};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::blocks::flag;
use world::generator::{GeneratorContext, Registry};
use world::lod::{TopOverrides, canopy};
use world::terrain_gen::{Ground, Terrain};
use world::{AIR, BlockId, Column, id_of, name_of, reg};

const SEED: i64 = 12345;
/// 一片地方的边长（格）。粗格的比例用 [`PIECES`] 片合起来算，和 256×256 格一样大。
const SIDE: i32 = 128;
const PIECES: usize = 4;

static JAR: LazyLock<PathBuf> = LazyLock::new(|| assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这组测试必须有它"));

/// 只用来查群系，不经过 `world::vanilla`。
static DIRECT: LazyLock<levelgen::ChunkGenerator> = LazyLock::new(|| {
    let data = WorldgenData::open(&JAR).unwrap();
    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
    levelgen::ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), SEED).unwrap()
});

/// 被测的：游戏按预设 `minecraft:normal` 建的地形。
static TERRAIN: LazyLock<Terrain> = LazyLock::new(|| {
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&JAR),
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
});

// ---------------- 找地方 ----------------

/// 这一片连同外面 8 格（免得别的群系的树冠伸进来），从 y = 64 到 128 是不是都是这个群系。
/// 群系每四分之一格一个，全部查；高度查四层，地表的群系在这几层里都一样。
fn whole(biome: &str, x0: i32, z0: i32) -> bool {
    let at = |x: i32, z: i32| [16, 20, 24, 32].iter().all(|&qy| DIRECT.noise_biome(x >> 2, qy, z >> 2).name() == biome);
    let edge = || (-8..SIDE + 8).step_by(4);
    // 先看中间，多数地方一下就排除了
    at(x0 + SIDE / 2, z0 + SIDE / 2) && edge().all(|z| edge().all(|x| at(x0 + x, z0 + z)))
}

/// 离原点最近的 `count` 片整个是这个群系的地方（西北角），每片 [`SIDE`]×[`SIDE`] 格，互不重叠。
fn pieces(biome: &str, count: usize) -> Vec<(i32, i32)> {
    let mut all: Vec<(i32, i32)> = (-64..64).flat_map(|j| (-64..64).map(move |i| (i * SIDE, j * SIDE))).collect();
    all.sort_by_key(|&(x, z)| {
        let (x, z) = (x + SIDE / 2, z + SIDE / 2);
        (x * x + z * z, x, z)
    });
    let found: Vec<(i32, i32)> = all.into_iter().filter(|&(x, z)| whole(biome, x, z)).take(count).collect();
    assert_eq!(found.len(), count, "种子 {SEED} 在原点附近找不到 {count} 片整个是 {biome} 的地方");
    println!("{biome}：{found:?}");
    found
}

// ---------------- 远景和真正的列 ----------------

/// 一片远景：经过 `canopy` 以后的地面，和每格的树冠。
struct Far {
    ground: Vec<Ground>,
    crowns: Vec<(i32, BlockId)>,
}

/// 从 (x0, z0) 起 `side`×`side` 格，一格宽 `1 << cell`。
fn far(x0: i32, z0: i32, side: i32, cell: u32, overrides: &TopOverrides) -> Far {
    let n = (side >> cell) as usize;
    let mut ground = TERRAIN.grounds(x0, z0, 1 << cell, n).expect("原版地形不用等数据");
    assert_eq!(ground.len(), n * n, "地面的格数");
    let crowns = canopy(&TERRAIN, n, &mut ground, cell, x0, z0, overrides);
    assert_eq!(crowns.len(), n * n, "树冠的格数");
    Far { ground, crowns }
}

/// 几片地方各算一次，一片一个线程。
fn each<T: Send>(list: &[(i32, i32)], f: impl Fn(i32, i32) -> T + Sync) -> Vec<T> {
    let f = &f;
    std::thread::scope(|s| {
        let threads: Vec<_> = list.iter().map(|&(x, z)| s.spawn(move || f(x, z))).collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    })
}

/// 看得见的方块：远景只画成块的东西。
///
/// 依据是 `COLLISION_FULL`（碰撞箱正好是一整格，原版 `isCollisionShapeFullBlock`）：树叶、树干、蘑菇块、石头、冰、雪块都是；
/// 花草、藤蔓、火把没有碰撞箱，雪层、仙人掌、竹子的不满一格，水没有碰撞箱，都不算。
/// 不用 `SOLID_RENDER`（遮挡形状是整格）：树叶和冰透光，会漏掉。
fn visible(id: BlockId) -> bool {
    reg().states[id as usize].flag(flag::COLLISION_FULL)
}

/// 判断依据本身对不对：说得出名字的各看几个。
fn check_visible() {
    let is = |name: &str| visible(id_of(name).unwrap_or_else(|| panic!("没有方块 {name}")));
    for name in ["oak_leaves", "jungle_leaves", "oak_log", "jungle_log", "red_mushroom_block", "mushroom_stem", "mossy_cobblestone", "ice", "packed_ice", "snow_block"] {
        assert!(is(&format!("minecraft:{name}")), "{name} 要算看得见的方块");
    }
    for name in ["air", "water", "short_grass", "poppy", "vine", "snow", "torch", "cactus", "bamboo"] {
        assert!(!is(&format!("minecraft:{name}")), "{name} 不该算看得见的方块");
    }
}

// ---------------- 场景 ----------------

/// vanilla-features / 远景里的树和雪 / 细的几级一样
#[test]
fn fine_levels_match_columns() {
    check_visible();
    for biome in ["minecraft:forest", "minecraft:jungle"] {
        let (x0, z0) = pieces(biome, 1)[0];
        let cols: HashMap<(i32, i32), Arc<Column>> = (0..16)
            .map(|i| ((x0 >> 4) + i % 4, (z0 >> 4) + i / 4))
            .map(|(cx, cz)| ((cx, cz), TERRAIN.column(cx, cz, 0).expect("原版地形不用等数据")))
            .collect();
        // 场景说的是每格一点；规格正文说不到 4 格宽的都一样，所以同一片再按 2 格宽比一遍
        for cell in [0, 1] {
            let (step, n) = (1 << cell, 64 >> cell);
            let f = far(x0, z0, 64, cell, &TopOverrides::new());
            let (mut covered, mut bare, mut wrong, mut first) = (0, 0, 0, Vec::new());
            for (k, (g, &(top, leaf))) in f.ground.iter().zip(&f.crowns).enumerate() {
                let (x, z) = (x0 + k as i32 % n * step + step / 2, z0 + k as i32 / n * step + step / 2);
                let c = &cols[&(x >> 4, z >> 4)];
                let at = |y: i32| c.get((x & 15) as usize, y, (z & 15) as usize);
                let real = (g.top + 1..=c.height.max_y()).rev().find(|&y| visible(at(y)));
                match real {
                    Some(_) => covered += 1,
                    None => bare += 1,
                }
                let crown = (leaf != AIR).then_some(top);
                if crown != real {
                    wrong += 1;
                    if first.len() < 8 {
                        let real = real.map(|y| format!("y = {y} 的 {}", name_of(at(y))));
                        let crown = crown.map(|y| format!("y = {y} 的 {}", name_of(leaf)));
                        first.push(format!("({x}, {z}) 地面 {}：列里最高的是 {real:?}，远景树冠是 {crown:?}", g.top));
                    }
                }
            }
            // 前提：这一片里有树冠和没树冠的都有，两半都真的比到了
            let least = (n * n / 100) as usize;
            assert!(covered >= least && bare >= least, "{biome} ({x0}, {z0})：列里有树冠的 {covered} 格、没有的 {bare} 格，两种都要有");
            assert!(wrong == 0, "{biome} ({x0}, {z0}) 每格 {step} 格：{} 格里有 {wrong} 格不一样：\n{}", n * n, first.join("\n"));
        }
    }
}

/// 一种群系的树冠：盖住的比例，和高出地面的平均格数（没有树冠是 None）。
fn cover(list: &[(i32, i32)], cell: u32) -> (f64, Option<f64>) {
    let parts = each(list, |x0, z0| {
        let f = far(x0, z0, SIDE, cell, &TopOverrides::new());
        let tall = f.ground.iter().zip(&f.crowns).filter(|(_, c)| c.1 != AIR).map(|(g, c)| (c.0 - g.top) as i64);
        (f.crowns.len(), tall.clone().count(), tall.sum::<i64>())
    });
    let (all, covered, sum) = parts.into_iter().fold((0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
    (covered as f64 / all as f64, (covered > 0).then(|| sum as f64 / covered as f64))
}

/// vanilla-features / 远景里的树和雪 / 粗的几级疏密接得上
#[test]
fn coarse_levels_match_density() {
    let mut wrong = Vec::new();
    for (biome, woods) in [("forest", true), ("jungle", true), ("taiga", true), ("plains", false), ("desert", false)] {
        let list = pieces(&format!("minecraft:{biome}"), PIECES);
        let ((fine, fine_tall), (coarse, coarse_tall)) = (cover(&list, 0), cover(&list, 3));
        println!("{biome}：每格 1 格 {fine:.3}、高 {fine_tall:.2?}；每格 8 格 {coarse:.3}、高 {coarse_tall:.2?}");
        if biome == "desert" {
            if (fine, coarse) != (0.0, 0.0) {
                wrong.push(format!("沙漠两边都要是 0：每格 1 格 {fine:.4}，每格 8 格 {coarse:.4}"));
            }
            continue;
        }
        if (fine - coarse).abs() > 0.15 {
            wrong.push(format!("{biome}：有树冠的比例每格 1 格 {fine:.3}，每格 8 格 {coarse:.3}，相差超过 0.15"));
        }
        // 平原也有零星的树；一点都没有就是远景根本没画，不能算"接得上"
        if fine == 0.0 {
            wrong.push(format!("{biome}：每格 1 格没有树冠"));
        }
        if woods {
            match (fine_tall, coarse_tall) {
                (Some(a), Some(b)) if (a - b).abs() <= 4.0 => {}
                (Some(a), Some(b)) => wrong.push(format!("{biome}：树冠平均高度每格 1 格 {a:.2}，每格 8 格 {b:.2}，相差超过 4 格")),
                _ => wrong.push(format!("{biome}：没有树冠，每格 1 格 {fine:.3}，每格 8 格 {coarse:.3}")),
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// vanilla-features / 远景里的树和雪 / 远处的雪
#[test]
fn far_snow() {
    let snow = id_of("minecraft:snow_block").expect("没有方块 snow_block");
    let list = pieces("minecraft:snowy_plains", PIECES);
    for cell in [0, 4] {
        let parts = each(&list, |x0, z0| {
            let f = far(x0, z0, SIDE, cell, &TopOverrides::new());
            (f.ground.len(), f.ground.iter().filter(|g| g.id == snow).count())
        });
        let (all, white) = parts.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        println!("雪原每格 {} 格：{white} / {all} 是雪块", 1 << cell);
        assert!(white * 10 >= all * 9, "雪原每格 {} 格：{all} 格里只有 {white} 格是雪块，要九成以上", 1 << cell);
    }
}

/// 远景里的树和雪：玩家把一格的树砍到只剩地面，这一格没有树冠，别的格子不变。
#[test]
fn felled_tree_has_no_crown() {
    let (x0, z0) = pieces("minecraft:forest", 1)[0];
    for cell in [0, 3] {
        let s = 1i32 << cell;
        let n = SIDE >> cell;
        let before = far(x0, z0, SIDE, cell, &TopOverrides::new());
        let k = before.crowns.iter().position(|c| c.1 != AIR).unwrap_or_else(|| panic!("森林 ({x0}, {z0}) 每格 {s} 格：没有树冠"));
        // 远景的一格取的是格子中间那一点，改过的地表也按这一点查
        let at = (x0 + k as i32 % n * s + s / 2, z0 + k as i32 / n * s + s / 2);
        let g = before.ground[k];
        let after = far(x0, z0, SIDE, cell, &TopOverrides::from([(at, (g.top, g.id))]));
        assert_eq!(after.crowns[k], (0, AIR), "每格 {s} 格：{at:?} 的树砍到只剩地面（{}），不该还有树冠", name_of(g.id));
        let changed: Vec<usize> = (0..before.crowns.len()).filter(|&i| i != k && before.crowns[i] != after.crowns[i]).collect();
        assert!(changed.is_empty(), "每格 {s} 格：只砍了第 {k} 格，这些格子的树冠也变了：{changed:?}");
    }
}
