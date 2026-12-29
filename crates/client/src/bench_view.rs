//! 跑分时镜头固定在哪、怎么动（`--bench 秒 --bench-view <名字>`）：平常的跑分只在陆地上原地转视角，看水面、在水下慢了看不出来。
//!
//! 用 `minecraft:normal` 和 `--seed` 的种子（默认 12345），自己在原点周围找一处：`land` 平原；`sea` 深海的水面上；`shallow` 浅水的水面上；
//! `under` 深海的水面下 6 格。名字后面加 `-down` 是垂直往下看，不加是平视。会动的两种：`sea-turn` 在水面上从平视到垂直往下来回转，
//! `dive` 平视着从水面上 3 格到水下 6 格来回。`--start` 能换位置和朝向。找不到时报错，退出码 1。

use crate::App;
use glam::DVec3;
use server::world::save::GeneratorData;
use world::terrain_gen::Terrain;

pub const NAMES: [&str; 10] = ["land", "land-down", "sea", "sea-down", "shallow", "shallow-down", "under", "under-down", "sea-turn", "dive"];

/// 找的时候每隔多少格看一点、一边看多少点（原点周围 ±4096 格）。
const STEP: i32 = 64;
const N: usize = 128;
/// 会动的两种来回一趟几秒。
const PERIOD: f32 = 4.0;

/// 来回一趟里走到哪了：0 → 1 → 0，两头慢中间快。
fn swing(t: f32) -> f32 {
    0.5 - 0.5 * (t / PERIOD * std::f32::consts::TAU).cos()
}

/// 水面离海底几格才算（垂直往下看时画面里只有水）。
fn deep_enough(name: &str, depth: i32) -> bool {
    match name {
        "land" => depth <= 0,
        "shallow" => (3..=8).contains(&depth),
        _ => depth >= 25,
    }
}

/// 脚站在哪、朝哪看。
fn find(t: &Terrain, view: &str) -> Result<(DVec3, f32, f32), String> {
    let name = view.split('-').next().unwrap_or(view);
    let pitch = if view.ends_with("-down") { 90.0 } else { 0.0 };
    let half = STEP * N as i32 / 2;
    let (Some(keys), Some(data)) = (t.surface_biomes(-half, -half, STEP, N, N), t.biome_data()) else { return Err("这个世界没有群系".into()) };
    let biomes = match name {
        "land" => "plains",
        "shallow" => "#is_ocean",
        _ => "#is_deep_ocean",
    };
    let is = |i: i32, j: i32| (0..N as i32).contains(&i) && (0..N as i32).contains(&j) && data.is(keys[(j * N as i32 + i) as usize], biomes);
    let far = |i: i32, j: i32| (i - N as i32 / 2).abs().max((j - N as i32 / 2).abs());
    // 四周也都是，离原点近的先
    let mut all: Vec<(i32, i32)> = (0..N as i32).flat_map(|j| (0..N as i32).map(move |i| (i, j))).filter(|&(i, j)| (-1..=1).all(|b| (-1..=1).all(|a| is(i + a, j + b)))).collect();
    all.sort_by_key(|&(i, j)| (far(i, j), j, i));
    for (i, j) in all {
        let (x, z) = (i * STEP - half, j * STEP - half);
        let Some(g) = t.grounds(x, z, 4, 1).map(|g| g[0]) else { continue };
        if !deep_enough(name, g.water - g.top) {
            continue;
        }
        let surface = g.top.max(g.water) as f64 + 1.0;
        let y = if matches!(name, "under") { surface - 6.0 - EYE } else { surface };
        return Ok((DVec3::new(x as f64 + 0.5, y, z as f64 + 0.5), 0.0, pitch));
    }
    Err(format!("原点周围 {half} 格里没有合适的 {name}"))
}

const EYE: f64 = 1.62;

/// 照要开的世界的设置把地形建出来，找好位置：x、y、z、偏航、俯仰。
pub(crate) fn place(o: &server::integrated::Opening, view: &str) -> Result<[f64; 5], String> {
    let t = GeneratorData::of_preset(&o.new.preset, o.new.settings.as_ref())?.terrain(o.new.seed, &[], &Default::default(), &o.extra_packs, o.setup.jar.as_deref())?;
    let (at, yaw, pitch) = find(&t, view)?;
    Ok([at.x, at.y, at.z, yaw as f64, pitch as f64])
}

impl App {
    pub(crate) fn bench_view_start(&mut self) -> Result<(), String> {
        let Some(view) = self.args.bench_view.clone() else { return Ok(()) };
        if self.args.start.is_none() {
            let (at, yaw, pitch) = find(self.streamer.terrain(), &view)?;
            // 服务端在自己的线程上时，位置归它定，开世界时已经定好了（`beside::Plan::open`）
            if !self.camera.remote() {
                self.camera.game.place(at, yaw, pitch);
            }
            if self.camera.game.player.pos.distance(at) > 0.5 {
                return Err(format!("该站在 {at}，却在 {}", self.camera.game.player.pos));
            }
        }
        let p = &self.camera.game.player;
        println!("跑分视角 {view}：种子 {}，脚在 {:.1} {:.1} {:.1}，朝向 {} {}", self.seed, p.pos.x, p.pos.y, p.pos.z, p.y_rot, p.x_rot);
        self.bench_from = Some((p.pos, p.x_rot));
        Ok(())
    }

    /// 测了 `t` 秒时镜头在哪、朝哪。
    pub(crate) fn bench_view_frame(&mut self, view: &str, t: f32) {
        let Some((from, _)) = self.bench_from else { return };
        let p = &mut self.camera.game.player;
        match view {
            "sea-turn" => p.x_rot = 90.0 * swing(t),
            "dive" => {
                p.pos = from + DVec3::Y * (3.0 - (9.0 + EYE) * swing(t) as f64);
                p.old_pos = p.pos;
            }
            _ => {}
        }
    }

    /// 不动的那几种，测完镜头还在不在原处：被挪走了，量的就是别的地方。
    pub(crate) fn bench_view_held(&self) -> bool {
        let (Some(view), Some((from, pitch))) = (&self.args.bench_view, self.bench_from) else { return true };
        let p = &self.camera.game.player;
        matches!(view.as_str(), "sea-turn" | "dive") || p.pos.distance(from) < 0.5 && (p.x_rot - pitch).abs() < 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 来回的两种从平视和水面上开始走满一趟() {
        assert_eq!(swing(0.0), 0.0);
        assert!((swing(PERIOD / 2.0) - 1.0).abs() < 1e-6);
        assert!(swing(PERIOD).abs() < 1e-6);
    }

    #[test]
    fn 水的深浅分得开() {
        assert!(deep_enough("land", 0) && !deep_enough("land", 3));
        assert!(deep_enough("shallow", 5) && !deep_enough("shallow", 30));
        assert!(deep_enough("under", 30) && !deep_enough("sea", 8));
    }
}
