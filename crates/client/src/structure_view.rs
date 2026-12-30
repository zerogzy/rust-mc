//! 拼图式结构的截图视图（`--ui-test structure:<test|katters>`，openspec 变更 terrain-structures design.md D9）：不读写存档，
//! 预设 `minecraft:normal`、`--seed` 的种子（默认 12345），找离原点最近的一个露出地面的结构，站在旁边看过去。
//!
//! - `structure:test`：仓库里的测试数据包（`crates/world/tests/data/structures-pack`），找 `ws:thin` 的小屋。
//! - `structure:katters`：`--datapack <Katter's Structures 的 jar>` 给的包，随便哪个启用的结构。
//!
//! 截图时查：结构所在的列加载着的那些，结构写的方块九成以上还在世界里（水会流、沙子会掉）；`test` 另查有木板和圆石、引擎没有的方块只有测试包里那三种。
//! 不对时写到标准错误，退出码 1。

use crate::App;
use glam::DVec3;
use std::path::PathBuf;
use world::blocks::reg;
use world::terrain_gen::Terrain;

/// 找结构的范围：原点周围这么多个区块。
const REACH: i32 = 48;
/// 测试包里引擎没有的方块。
const ABSENT: [&str; 3] = ["minecraft:netherrack", "minecraft:glowstone", "minecraft:quartz_block"];

/// 视图看的那个结构。
pub(crate) struct Target {
    id: String,
    /// 包围盒盖到的区块，两头都含。
    min: (i32, i32),
    max: (i32, i32),
    /// 第一片的中间（x, z）。
    center: (i32, i32),
}

/// 测试数据包在哪（[`crate::paths::Dirs::test_data`]）。
pub(crate) fn test_pack() -> PathBuf {
    crate::paths::test_data("crates/world/tests/data/structures-pack")
}

fn kind(a: &crate::Args) -> Option<&str> {
    a.ui_test.as_deref().and_then(|t| t.strip_prefix("structure:"))
}

/// 解析完参数以后：定预设，`test` 没给包时用仓库里的测试包。
pub(crate) fn prepare(a: &mut crate::Args) {
    let Some(k) = kind(a).map(str::to_owned) else { return };
    if a.world_preset.is_none() {
        a.world_preset = Some(crate::terrain_view::PRESET.into());
    }
    if k == "test" && a.datapacks.is_empty() {
        a.datapacks.push(test_pack());
    }
}

impl App {
    pub(crate) fn structure_view_start(&mut self) -> Result<(), String> {
        let Some(k) = kind(&self.args).map(str::to_owned) else { return Ok(()) };
        if !matches!(k.as_str(), "test" | "katters") {
            return Err(format!("不认得 {k}（只有 test、katters）"));
        }
        if self.args.datapacks.is_empty() {
            return Err("要用 --datapack 给出数据包（Katter's Structures 的 jar）".into());
        }
        let only = (k == "test").then_some("ws:thin");
        let (target, at, yaw, pitch) = find(self.streamer.terrain(), only)?;
        println!("结构视图 {k}：种子 {}，看 {}，站在 {:.0} {:.0} {:.0}", self.seed, target.id, at.x, at.y, at.z);
        if self.args.start.is_none() {
            self.camera.game.place(at, yaw, pitch);
        }
        self.structure_view = Some(target);
        Ok(())
    }

    /// 截图时结构在不在；不在的写到标准错误，返回 false。
    pub(crate) fn structure_view_ok(&self) -> bool {
        let (Some(k), Some(target)) = (kind(&self.args), &self.structure_view) else { return true };
        let t = self.streamer.terrain();
        let (mut wrote, mut there, mut planks, mut cobble) = (0usize, 0usize, 0usize, 0usize);
        for cz in target.min.1..=target.max.1 {
            for cx in target.min.0..=target.max.0 {
                let (Some(col), Some(baked)) = (self.streamer.column(cx, cz), t.structures(cx, cz)) else { continue };
                for (cell, id) in baked.blocks {
                    let (x, y, z) = world::height::uncell(cell);
                    let got = col.get(x as usize, y, z as usize);
                    wrote += 1;
                    there += (got == id) as usize;
                    let name = &reg().block(got).name;
                    planks += name.ends_with("oak_planks") as usize;
                    cobble += name.ends_with("cobblestone") as usize;
                }
            }
        }
        println!("结构视图 {k}：{} 写了 {wrote} 格，世界里有 {there} 格（木板 {planks}、圆石 {cobble}）", target.id);
        let skipped = t.structure_skipped();
        for (name, n) in &skipped {
            println!("结构视图 {k}：没放 {name} × {n}");
        }
        for (name, n) in &self.camera.game.absent_mobs {
            println!("结构视图 {k}：引擎没有的生物 {name} × {n}");
        }
        let mut ok = true;
        // 水会流、沙子会掉，放下以后变了的不算错：九成在就行
        if wrote == 0 || there * 10 < wrote * 9 {
            eprintln!("结构视图 {k}：{} 写的 {wrote} 格里只有 {there} 格在世界里", target.id);
            ok = false;
        }
        if k == "test" {
            if planks == 0 || cobble == 0 {
                eprintln!("结构视图 test：小屋要有木板和圆石，实际木板 {planks}、圆石 {cobble}");
                ok = false;
            }
            // 小屋没有门，模板里的猫和村民出不去；没装 vanilla_extra 时村民引擎没有，只计数
            let (x, z) = (target.center.0 as f64, target.center.1 as f64);
            let cats = self.camera.game.mobs.list.iter().filter(|m| m.alive() && m.kind == sim::mob::Kind::Cat && (m.pos.x - x).abs() < 8.0 && (m.pos.z - z).abs() < 8.0).count();
            let known = world::Identifier::try_parse("minecraft:villager").and_then(sim::mob::kind_of);
            let villagers = match known {
                Some(k) => self.camera.game.mobs.list.iter().filter(|m| m.alive() && m.kind == k && (m.pos.x - x).abs() < 8.0 && (m.pos.z - z).abs() < 8.0).count() as u64,
                None => self.camera.game.absent_mobs.get("minecraft:villager").copied().unwrap_or(0) as u64,
            };
            if cats == 0 || villagers == 0 {
                eprintln!("结构视图 test：小屋里要有模板带的猫，村民也在（引擎没有时要计数）；实际猫 {cats} 只、村民 {villagers}");
                ok = false;
            }
            if let Some((name, _)) = skipped.iter().find(|(name, _)| !ABSENT.contains(&name.as_str())) {
                eprintln!("结构视图 test：{name} 没放，测试包里引擎没有的方块只有 {}", ABSENT.join("、"));
                ok = false;
            }
        }
        ok
    }
}

/// 离原点最近、露出地面的结构（`only` = 只要这一种），和站在哪、朝哪看。都在地下时取最近的。
fn find(t: &Terrain, only: Option<&str>) -> Result<(Target, DVec3, f32, f32), String> {
    if t.structure_sets().is_empty() {
        return Err("没有启用的结构集（数据包里没有 worldgen/structure_set，或者预设不是原版地形）".into());
    }
    let mut all = Vec::new();
    for cz in -REACH..REACH {
        for cx in -REACH..REACH {
            all.extend(t.structure_starts(cx, cz).into_iter().filter(|s| only.is_none_or(|o| &*s.structure == o)));
        }
    }
    all.sort_by_key(|s| (s.chunk.x.abs().max(s.chunk.z.abs()), s.chunk.x, s.chunk.z));
    let ground = |x: i32, z: i32| t.grounds(x, z, 1, 1).map(|g| g[0].top.max(g[0].water));
    // 第一片比地面高出一截的算露出地面
    let above = all.iter().find(|s| {
        let b = s.pieces.first().map_or(s.bounding_box, |p| p.bounding_box);
        ground((b.min.x + b.max.x) / 2, (b.min.z + b.max.z) / 2).is_some_and(|g| b.max.y >= g + 2)
    });
    let s = above.or(all.first()).ok_or_else(|| format!("原点周围 {REACH} 个区块里没有结构"))?;
    let b = s.pieces.first().map_or(s.bounding_box, |p| p.bounding_box);
    let cx = (b.min.x + b.max.x) / 2;
    // 站在北边往南看（偏航 0 朝南），离得比结构的宽度远一点
    let back = ((b.max.x - b.min.x).max(b.max.z - b.min.z) as f64 * 0.8 + 10.0).min(40.0);
    let z = b.min.z as f64 - back;
    let top = (b.max.y as f64).max(ground(cx, z as i32).unwrap_or(b.max.y) as f64);
    let all_box = s.bounding_box;
    let target = Target { id: s.structure.to_string(), min: (all_box.min.x >> 4, all_box.min.z >> 4), max: (all_box.max.x >> 4, all_box.max.z >> 4), center: (cx, (b.min.z + b.max.z) / 2) };
    Ok((target, DVec3::new(cx as f64 + 0.5, top + back * 0.45, z + 0.5), 0.0, 28.0))
}
