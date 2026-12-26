//! 远景网格里的模组流体（openspec 变更 mod-fluids，design.md D6）：每种流体用自己的远景材质，水和岩浆仍是远处的水那一种。
//! 单独一个测试程序，因为装了测试流体的注册表整个进程共用。

use world::AIR;
use world::blocks::{FIRST_MOD, reg};
use world::mesh::{P, mesh_section, pidx};
use world::visual::{mflag, visuals};

#[test]
fn far_fluids_have_their_own_material() {
    modtest::install_test_mods_with(&[&modtest::testfluid::MOD]);
    let vis = visuals();
    let mut seen = Vec::new();
    for name in ["minecraft:water", "minecraft:lava", "rmc_test_fluid:syrup", "rmc_test_fluid:spring", "rmc_test_fluid:glue"] {
        let mut padded = vec![AIR; P * P * P];
        padded[pidx(8, 8, 8)] = modtest::block(name);
        let m = mesh_section(&padded, [0, 4, 0], true, false).expect("有流体的区段应有网格");
        assert!(m.translucent.is_empty(), "{name}：远景里流体是不透明的整块");
        assert_eq!(m.faces.len(), 6, "{name} 应有六个面");
        let (kind, _) = reg().fluid(name).expect(name);
        let mut of: Vec<u16> = m.faces.iter().map(|f| (f >> 32) as u16).collect();
        of.dedup();
        assert_eq!(of, [vis.far_fluid(kind)], "{name} 六个面用同一种材质");
        if kind < FIRST_MOD {
            assert_eq!(of[0], vis.far_water, "{name} 照旧是远处的水");
            continue;
        }
        let (mat, look) = (&vis.materials[of[0] as usize], vis.fluids[(kind - FIRST_MOD) as usize]);
        assert_eq!((mat.base, mat.tint), (look.still, look.tint), "{name} 用自己的静止贴图和颜色");
        assert!(mat.flags & mflag::FAR_WATER != 0);
        assert!(!seen.contains(&of[0]), "{name} 的材质不和别的流体共用");
        seen.push(of[0]);
    }
}
