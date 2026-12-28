//! 原版的云这一帧在哪、照哪几项设置画（openspec 变更 vanilla-clouds）。
//! 照原版 26.3 `CloudRenderer.prepare`：相机坐标用双精度算到格内，着色器只拿结果。

/// 一格云的宽度（`CELL_SIZE_IN_BLOCKS`）。
const CELL: f64 = 12.0;
/// 走一格要几刻（`TICKS_PER_CELL`）。
const TICKS_PER_CELL: f64 = 400.0;

/// 这一帧画云要的。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clouds {
    /// 视频设置的「云」：0 关、1 流畅、2 高品质。
    pub mode: u32,
    /// 视频设置的「云渲染距离」（区块）。
    pub range: u32,
    /// 世界的刻数，和不足一刻的部分。
    pub ticks: i64,
    pub partial: f32,
}

impl Default for Clouds {
    fn default() -> Self {
        Self { mode: 2, range: MAX_RANGE, ticks: 0, partial: 0.0 }
    }
}

/// 「云渲染距离」最大多少，也是默认值。
pub const MAX_RANGE: u32 = 128;

impl Clouds {
    /// 相机所在的云格（x、z）和格内的位置（0..12）。`speed` = 面板上的速度倍数，`size` = 贴图的宽、高。
    pub fn place(&self, cam: [f64; 3], speed: f32, size: [u32; 2]) -> [f32; 4] {
        let [w, h] = size.map(|n| n.max(1) as f64);
        // 1 倍速时和原版一样先取整刻的余数，再加不足一刻的部分
        let offset = (self.ticks as f64 * speed as f64).rem_euclid(w * TICKS_PER_CELL) as f32 + self.partial * speed;
        let wrap = |v: f64, cells: f64| {
            let v = v.rem_euclid(cells * CELL);
            let cell = (v / CELL).floor();
            (cell as f32, (v - cell * CELL) as f32)
        };
        let (cx, x) = wrap(cam[0] + (offset * 0.030_000_001f32) as f64, w);
        let (cz, z) = wrap(cam[2] + 3.96f32 as f64, h);
        [cx, cz, x, z]
    }

    /// 和面板的参数合起来：样式取低的一档；距离按视频设置占最大值的几成缩。视频设置是默认值时就是面板的值。
    pub fn merge(&self, mode: u32, range: f32) -> (u32, f32) {
        (self.mode.min(mode), range * self.range as f32 / MAX_RANGE as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [u32; 2] = [256, 256];

    fn at(cam: [f64; 3], ticks: i64) -> [f32; 4] {
        Clouds { ticks, ..Default::default() }.place(cam, 1.0, SIZE)
    }

    /// vanilla-clouds / 云跟着世界的刻数走 / 每刻挪多少
    #[test]
    fn one_cell_in_400_ticks() {
        let cam = [5.0, 100.0, 30.0];
        let (a, b) = (at(cam, 1000), at(cam, 1400));
        // 1000 刻是 30 格：5 + 30 = 35，第 2 格里 11 的位置；z 是 30 + 3.96
        assert_eq!((a[0], a[1]), (2.0, 2.0));
        assert!((a[2] - 11.0).abs() < 1e-3 && (a[3] - 9.96).abs() < 1e-3, "{a:?}");
        assert_eq!(b[0], a[0] + 1.0);
        assert!((b[2] - a[2]).abs() < 1e-3, "{a:?} {b:?}");
        assert_eq!((b[1], b[3]), (a[1], a[3]));
        // 不足一刻的部分也往前走
        let half = Clouds { ticks: 1000, partial: 0.5, ..Default::default() }.place(cam, 1.0, SIZE);
        assert!((half[2] - a[2] - 0.015).abs() < 1e-3, "{half:?}");
    }

    /// vanilla-clouds / 云跟着世界的刻数走 / 走完一圈
    #[test]
    fn wraps_after_the_whole_texture() {
        let cam = [-777.7, 64.0, -123.4];
        assert_eq!(at(cam, 31), at(cam, 31 + 102_400));
        assert_eq!(at(cam, 31), at([cam[0] + 3072.0, cam[1], cam[2] - 3072.0], 31));
    }

    /// vanilla-clouds / 云跟着世界的刻数走 / 离原点很远
    #[test]
    fn exact_far_away() {
        let (a, b) = (at([20_000_000.25, 64.0, 0.0], 7), at([20_000_000.5, 64.0, 0.0], 7));
        assert_eq!(a[0], b[0]);
        assert!((b[2] - a[2] - 0.25).abs() < 1e-3, "{a:?} {b:?}");
    }

    /// vanilla-clouds / 云的设置 / 和面板参数一起
    #[test]
    fn settings_and_panel_together() {
        let c = Clouds { mode: 1, range: 64, ..Default::default() };
        assert_eq!(c.merge(2, 128.0), (1, 64.0));
        assert_eq!(Clouds::default().merge(2, 128.0), (2, 128.0));
        assert_eq!(Clouds::default().merge(1, 500.0), (1, 500.0));
        assert_eq!(Clouds { mode: 0, ..Default::default() }.merge(2, 128.0).0, 0);
    }
}
