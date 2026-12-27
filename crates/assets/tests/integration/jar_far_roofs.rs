//! 场景测试：远景里的屋顶怎么画（openspec 变更 far-roofs，specs/far-roofs/spec.md）。要读本机的官方 26.3 jar，找不到就失败。
//! 外观表整个进程共用、先装的算数：这个程序里只有这一处装，别的测试要用别的外观得另成一个程序。

use world::blocks::reg;
use world::mesh::{MODEL_BIT, P, mesh_section, pidx};
use world::visual::{self, Material, mflag, visuals};
use world::{AIR, BlockId, id_of, name_of};

const HOLES: u32 = mflag::CUTOUT | mflag::TRANSLUCENT;

fn looks() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let path = assets::find_jar(None).expect("找不到本机的官方 26.3 客户端 jar，这个测试要用它");
        let jar = assets::Jar::open(&path).expect("打开官方 jar");
        visual::set(assets::bake::bake(&jar, &[]).expect("烘焙").visuals);
    });
}

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 一格整块的方块顶面用的贴图层。
fn top_layer(name: &str) -> u32 {
    let v = visuals();
    match v.look(id(name)) {
        visual::Look::Cube(c) => v.materials[c.list[0].1[2] as usize].base,
        _ => panic!("前提：{name} 是整格的模型"),
    }
}

/// 屋顶类方块在远景里画成不透明的整格 / 远景网格
#[test]
fn jar_far_mesh_draws_roofs_as_opaque_cubes() {
    looks();
    let v = visuals();
    for (name, same) in [
        ("minecraft:oak_slab[type=bottom,waterlogged=false]", "minecraft:oak_planks"),
        ("minecraft:oak_slab[type=top,waterlogged=false]", "minecraft:oak_planks"),
        ("minecraft:stone_brick_stairs[facing=east,half=bottom,shape=straight,waterlogged=false]", "minecraft:stone_bricks"),
        ("minecraft:glass", "minecraft:glass"),
        ("minecraft:red_stained_glass", "minecraft:red_stained_glass"),
    ] {
        let mut padded = vec![AIR; P * P * P];
        for z in 5..9 {
            for x in 5..9 {
                padded[pidx(x, 8, z)] = id(name);
            }
        }
        let m = mesh_section(&padded, [0, 4, 0], true, false).unwrap_or_else(|| panic!("{name}：没有网格"));
        assert!(m.translucent.is_empty(), "{name}：远景的半透明层没有人画");
        let mut area = [0u32; 6];
        for f in &m.faces {
            let w0 = *f as u32;
            assert_eq!(w0 & MODEL_BIT, 0, "{name}：远景里只有整格的面");
            let d = (w0 >> 20 & 7) as usize;
            area[d] += ((w0 >> 12 & 15) + 1) * ((w0 >> 16 & 15) + 1);
            let mat: Material = v.materials[(f >> 32) as usize];
            assert_eq!(mat.flags & HOLES, 0, "{name}：材质要不透明");
            if d == 2 {
                assert_eq!(mat.base, top_layer(same), "{name}：顶面用自己的贴图");
            }
        }
        // 顶底各 16 格，四边各 4 格：方块之间没有面
        assert_eq!(area, [4, 4, 16, 16, 4, 4], "{name}：各个朝向的面积");
    }
}

/// 屋顶类方块在远景里画成不透明的整格 / 每种都有材质
#[test]
fn jar_every_roof_has_a_far_material() {
    looks();
    let v = visuals();
    let r = reg();
    let mut count = 0;
    for s in 0..r.states.len() as BlockId {
        let b = r.block(s);
        let roof = ["SlabBlock", "StairBlock", "TransparentBlock"].iter().any(|c| b.is(c)) && r.state(s).fluid == 0;
        let mats = v.roofs.get(&s);
        assert_eq!(mats.is_some(), roof, "{}", name_of(s));
        for &m in mats.into_iter().flatten() {
            assert_eq!(v.materials[m as usize].flags & HOLES, 0, "{}：材质要不透明", name_of(s));
        }
        count += roof as usize;
    }
    assert!(count > 1000, "只找到 {count} 个状态，前提不对");
}
