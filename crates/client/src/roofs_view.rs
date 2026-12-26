//! 远处屋顶的截图视图（`--ui-test roofs`，openspec 变更 far-roofs，design.md D4）：不读写存档，超平坦世界。
//!
//! 视距 8、远景 5 级。周围加载好以后在平地上空摆六片屋顶，再退到视距外的高处；远景重做完后截图，
//! 每一片中心的颜色要和旁边的草地分得开，不然写到标准错误，退出码 1。

use crate::{App, WorldView};
use glam::{DVec3, IVec3};
use sim::hooks::command::PermissionLevel;

/// 六片屋顶，从东到西；木板是整格的，作对照。
const ROOFS: [&str; 6] = ["oak_planks", "stone_brick_slab[type=bottom]", "sandstone_slab[type=top]", "brick_stairs[facing=south]", "glass", "red_stained_glass"];
/// 一片东西宽、南北长多少格，隔多远一片，离地多高。
const SIZE: IVec3 = IVec3::new(16, 0, 48);
const APART: i32 = 26;
const HIGH: i32 = 8;
/// 截图时站在离屋顶中间多远的北边、多高：视距 8 是 128 格。
const BACK: f64 = 230.0;
const UP: f64 = 90.0;
/// 退开以后至少等多少刻：地表的变化隔一会儿才算一批。
const WAIT: u64 = 200;

pub(crate) struct Shown {
    /// 屋顶中间那条线的中点。
    mid: IVec3,
    /// 退开是第几刻；没退开是 None。
    left: Option<u64>,
    errors: u32,
}

fn on(a: &crate::Args) -> bool {
    a.ui_test.as_deref() == Some("roofs")
}

/// 第 i 片的中心。
fn center(mid: IVec3, i: usize) -> IVec3 {
    mid + IVec3::X * (APART / 2 * (5 - 2 * i as i32))
}

pub(crate) fn prepare(a: &mut crate::Args) {
    if on(a) {
        a.view.get_or_insert(8);
        a.lod.get_or_insert(5);
        a.time.get_or_insert(6000.0);
    }
}

impl App {
    /// 进了世界、还没加载时调：站到要摆屋顶的地方上空。
    pub(crate) fn roofs_start(&mut self) -> Result<(), String> {
        if !on(&self.args) {
            return Ok(());
        }
        let at = self.camera.game.player.pos.floor().as_ivec3();
        let g = self.streamer.terrain().grounds(at.x, at.z, 4, 1).ok_or("地面还没算好")?[0];
        let mid = IVec3::new(at.x, g.top.max(g.water) + HIGH, at.z);
        // 旁观模式：停在半空不往下掉
        self.camera.game.player.set_mode(sim::player::GameMode::Spectator);
        self.camera.game.place(mid.as_dvec3() + DVec3::Y * 20.0, 0.0, 60.0);
        self.roofs = Some(Shown { mid, left: None, errors: 0 });
        Ok(())
    }

    /// 每帧：加载好了就摆，摆完退开，只做一次。
    pub(crate) fn roofs_play(&mut self) {
        let Some(Shown { mid, left: None, .. }) = self.roofs else { return };
        if self.load_done.is_none() {
            return;
        }
        self.camera.game.drops.list.clear();
        self.hide_gui = true;
        let mut errors = 0;
        for (i, name) in ROOFS.iter().enumerate() {
            let (a, b) = (center(mid, i) - SIZE / 2, center(mid, i) + SIZE / 2 - IVec3::new(1, 0, 1));
            let line = format!("fill {} {} {} {} {} {} minecraft:{name}", a.x, a.y, a.z, b.x, b.y, b.z);
            let o = self.camera.game.execute(&line, PermissionLevel::Gamemasters, &mut crate::WorldEdit(&mut self.streamer, &self.lod));
            if o.error.is_some() || !o.results.iter().any(|r| r.0) {
                eprintln!("屋顶视图：/{line} 没有成功：{:?} {:?}", o.results, o.error.as_ref().map(|e| e.key()));
                errors += 1;
            }
        }
        let pitch = (UP / BACK).atan().to_degrees() as f32;
        self.camera.game.place(mid.as_dvec3() + DVec3::new(0.0, UP, -BACK), 0.0, pitch);
        self.roofs = Some(Shown { mid, left: Some(self.camera.game.ticks), errors });
    }

    /// 第几刻截图；不是这个视图时是 None，远景没重做完时等着。
    pub(crate) fn roofs_shot(&self) -> Option<u64> {
        let done = self.streamer.settled() && self.lod.settled() && self.pending_meshes.is_empty();
        self.roofs.as_ref().map(|s| s.left.filter(|_| done).map_or(u64::MAX, |t| t + WAIT))
    }

    /// 每一片都和旁边的草地分得开；不对的写到标准错误，返回 false。
    pub(crate) fn roofs_ok(&self, shot: &gfx::Shot) -> bool {
        let Some(shown) = &self.roofs else { return true };
        let mut ok = shown.errors == 0;
        let (w, h) = (shot.width as f32, shot.height as f32);
        let (pos, cam) = self.camera.camera(&WorldView(&self.streamer));
        let clip = cam.view_proj(w / h);
        // 一点周围 5×5 个像素的平均颜色
        let color = |p: DVec3| -> Option<[i32; 3]> {
            let c = clip * (p - pos).as_vec3().extend(1.0);
            let (x, y) = ((c.x / c.w * 0.5 + 0.5) * w, (0.5 - c.y / c.w * 0.5) * h);
            if c.w <= 0.0 || !(2.0..w - 3.0).contains(&x) || !(2.0..h - 3.0).contains(&y) {
                return None;
            }
            let mut sum = [0i32; 3];
            for dy in 0..5 {
                for dx in 0..5 {
                    let i = ((y as usize + dy - 2) * shot.width as usize + x as usize + dx - 2) * 3;
                    (0..3).for_each(|k| sum[k] += shot.rgb[i + k] as i32);
                }
            }
            Some(sum.map(|s| s / 25))
        };
        for (i, name) in ROOFS.iter().enumerate() {
            let top = center(shown.mid, i).as_dvec3() + DVec3::Y;
            // 草地取这一片东边的空当，和屋顶在画面里一样高低
            let (roof, grass) = (color(top), color(top + DVec3::X * (APART / 2) as f64));
            let (Some(roof), Some(grass)) = (roof, grass) else {
                eprintln!("屋顶视图：{name} 不在画面里");
                ok = false;
                continue;
            };
            let apart: i32 = (0..3).map(|k| (roof[k] - grass[k]).abs()).sum();
            println!("屋顶视图：{name} {roof:?}，草地 {grass:?}，差 {apart}");
            if apart < 40 {
                eprintln!("屋顶视图：{name} 和草地分不开");
                ok = false;
            }
        }
        ok
    }
}
