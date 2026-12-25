//! 原版地形的截图视图（`--ui-test terrain:<plains|desert|mountain|coast>`，openspec 变更 vanilla-terrain，design.md D8）：
//! 不读写存档，用预设 `minecraft:normal` 和 `--seed` 的种子（默认 12345），自己找一处这种地形，站在上面看出去。
//! `--world-preset` 能换预设，`--start` 能换位置。找不到时报错，退出码 1。

use crate::App;
use glam::DVec3;
use world::terrain_gen::Terrain;

pub const PRESET: &str = "minecraft:normal";

/// 找的时候每隔多少格看一点、一边看多少点（原点周围 ±8192 格）。
const STEP: i32 = 64;
const N: usize = 256;
/// 离地面多高看。
const UP: f64 = 14.0;

impl App {
    pub(crate) fn terrain_view_start(&mut self) -> Result<(), String> {
        let Some(test) = self.args.ui_test.clone() else { return Ok(()) };
        let play = test == "terrain-play:vanilla";
        let Some(kind) = test.strip_prefix("terrain:").or(play.then_some("plains")) else { return Ok(()) };
        if self.args.start.is_some() {
            return Ok(());
        }
        let (mut at, yaw, pitch) = find(self.streamer.terrain(), kind)?;
        if play {
            at.y -= UP; // 试玩要站在地上
        }
        println!("原版地形 {kind}：种子 {}，站在 {:.0} {:.0} {:.0}，朝向 {yaw} {pitch}", self.seed, at.x, at.y, at.z);
        self.camera.game.place(at, yaw, pitch);
        Ok(())
    }
}

/// 站在哪、朝哪看。
pub(crate) fn find(t: &Terrain, kind: &str) -> Result<(DVec3, f32, f32), String> {
    let half = STEP * N as i32 / 2;
    let (Some(keys), Some(data)) = (t.surface_biomes(-half, -half, STEP, N, N), t.biome_data()) else { return Err("这个世界没有群系".into()) };
    let is = |i: i32, j: i32, name: &str| (0..N as i32).contains(&i) && (0..N as i32).contains(&j) && data.is(keys[(j * N as i32 + i) as usize], name);
    let ground = |i: i32, j: i32| t.grounds(i * STEP - half, j * STEP - half, 4, 1).map(|g| g[0]);
    // 每种地形：看哪些点、多合适（越大越好，None = 不行）
    let around = |i: i32, j: i32, name: &str| (-3..=3).flat_map(|b| (-3..=3).map(move |a| (a, b))).filter(|&(a, b)| is(i + a, j + b, name)).count() as i32;
    // 离原点越近越好，差不多合适的取近的
    let near = |i: i32, j: i32| -((i - N as i32 / 2).abs().max((j - N as i32 / 2).abs()));
    let score = |i: i32, j: i32| -> Option<i32> {
        match kind {
            "plains" | "desert" => is(i, j, kind).then(|| around(i, j, kind) * 1000 + near(i, j)),
            "mountain" => ["jagged_peaks", "frozen_peaks", "stony_peaks"].iter().any(|n| is(i, j, n)).then(|| around(i, j, "#is_mountain") * 1000 + near(i, j)),
            "coast" => is(i, j, "beach").then(|| around(i, j, "#is_ocean").min(20) * 1000 + near(i, j)),
            _ => None,
        }
    };
    if !["plains", "desert", "mountain", "coast"].contains(&kind) {
        return Err(format!("不认得 {kind}（只有 plains、desert、mountain、coast）"));
    }
    let all = (0..N as i32).flat_map(|j| (0..N as i32).map(move |i| (i, j)));
    let (_, i, j) = all.filter_map(|(i, j)| Some((score(i, j)?, i, j))).max().ok_or_else(|| format!("原点周围 {half} 格里没有 {kind}"))?;
    let g = ground(i, j).ok_or("地面还没算好")?;
    let (up, pitch) = if kind == "mountain" { (24.0, 18.0) } else { (UP, 12.0) };
    let (mut x, mut z) = ((i * STEP - half) as f64, (j * STEP - half) as f64);
    // 海边往海里退 40 格、朝岸上看，海和岸都看得见；别的朝南
    let yaw = match kind {
        "coast" => {
            let sea = (-3..=3).flat_map(|b| (-3..=3).map(move |a| (a, b))).filter(|&(a, b)| is(i + a, j + b, "#is_ocean"));
            let d = sea.fold(DVec3::ZERO, |s, (a, b)| s + DVec3::new(a as f64, 0.0, b as f64)).normalize_or_zero();
            (x, z) = ((x + d.x * 40.0).floor(), (z + d.z * 40.0).floor());
            (d.x as f32).atan2(-d.z as f32).to_degrees()
        }
        _ => 0.0,
    };
    Ok((DVec3::new(x + 0.5, g.top.max(g.water) as f64 + 1.0 + up, z + 0.5), yaw, pitch))
}
