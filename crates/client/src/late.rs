//! 录制前补一次视角（openspec 变更 render-thread，design.md D5）。
//!
//! 主线程把鼠标位移累计在 [`Mouse`] 里，只增不减；帧包记下它用到了哪里（[`Aim::used`]）。渲染线程录制前读最新的
//! 累计，差出来的那一截照同样的灵敏度换成转角，改这一帧的相机。逻辑那边照旧自己转，两边不互相改。

use glam::{EulerRot, Mat4, Quat};
use std::sync::atomic::{AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::time::{Duration, Instant};

/// 鼠标一共动了多少，和最后一次动的时刻。只有收事件的那条线程写。
pub struct Mouse {
    start: Instant,
    /// f64 的位
    x: AtomicU64,
    y: AtomicU64,
    /// 从 `start` 起的纳秒 + 1；0 = 还没动过。
    at: AtomicU64,
}

impl Default for Mouse {
    fn default() -> Self {
        Self { start: Instant::now(), x: Default::default(), y: Default::default(), at: Default::default() }
    }
}

impl Mouse {
    pub fn add(&self, dx: f64, dy: f64, at: Instant) {
        for (v, d) in [(&self.x, dx), (&self.y, dy)] {
            v.store((f64::from_bits(v.load(Relaxed)) + d).to_bits(), Relaxed);
        }
        self.at.store(at.saturating_duration_since(self.start).as_nanos() as u64 + 1, Release);
    }

    pub fn total(&self) -> [f64; 2] {
        [&self.x, &self.y].map(|v| f64::from_bits(v.load(Relaxed)))
    }

    /// 累计，和最后一次动的时刻。
    pub fn read(&self) -> ([f64; 2], Option<Instant>) {
        let at = self.at.load(Acquire).checked_sub(1).map(|n| self.start + Duration::from_nanos(n));
        (self.total(), at)
    }
}

/// 帧包里的视角是怎么来的。只在能补的时候给：在世界里、鼠标抓着、没开界面、第一人称、没有别的东西在管镜头。
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    /// 逻辑用到的鼠标累计。
    pub used: [f64; 2],
    /// 一格位移转多少度（左右、上下）；反转的已经是负的。
    pub degrees: [f64; 2],
    /// 玩家朝向：(偏航, 俯仰)，度。
    pub look: [f32; 2],
    /// 镜头在朝向之外另加的 (偏航, 俯仰, 侧倾)：瞄准、醉酒。
    pub extra: [f32; 3],
}

/// 视角现在归不归鼠标管：在世界里、鼠标抓着、没开界面。
pub fn steering(world: bool, grabbed: bool, screen: bool) -> bool {
    world && grabbed && !screen
}

/// `Camera.setRotation`：看向 (0, 0, -1)。
pub fn rotation(yaw: f32, pitch: f32, roll: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - yaw.to_radians(), -pitch.to_radians(), -roll.to_radians())
}

impl Aim {
    /// 鼠标累计到了 `total`：相机矩阵右边要乘的旋转；没再动过就是 `None`。
    pub fn turn(&self, total: [f64; 2]) -> Option<Mat4> {
        let [dx, dy] = [0, 1].map(|i| ((total[i] - self.used[i]) * self.degrees[i]) as f32);
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        let ([yaw, pitch], [ey, ep, roll]) = (self.look, self.extra);
        // 和 `Player::turn` 一样夹在正上、正下之间
        let to = rotation(yaw + dx + ey, (pitch + dy).clamp(-90.0, 90.0) + ep, roll);
        Some(Mat4::from_quat(rotation(yaw + ey, pitch + ep, roll) * to.conjugate()))
    }

    /// 赶上现在的鼠标：要补的旋转，和用上的最后一次鼠标事件。来回动、合起来没动的，画面也已经是最新的，照样算用上了。
    pub fn catch_up(&self, mouse: &Mouse) -> (Option<Mat4>, Option<Instant>) {
        let (total, at) = mouse.read();
        (self.turn(total), at)
    }
}

/// 这一帧的相机转过去；手上的枪跟着相机走，看上去不动。实体那套手的顶点本来就在相机空间，不用转。
pub fn apply(turn: &Mat4, input: &mut gfx::FrameInput, scene: &mut gfx::pack::Scene) {
    input.camera.view *= *turn;
    scene.view = input.camera.view;
    let back = turn.transpose();
    let m = &mut input.models;
    let mut done: Vec<u32> = m.hands.iter().map(|d| d.instance).collect();
    done.sort_unstable();
    done.dedup();
    for i in done {
        if let Some(i) = m.instances.get_mut(i as usize) {
            i.root = rows(back * unrows(&i.root));
        }
    }
}

type Rows = [[f32; 4]; 3];

fn rows(m: Mat4) -> Rows {
    let [a, b, c, _] = m.transpose().to_cols_array_2d();
    [a, b, c]
}

fn unrows([a, b, c]: &Rows) -> Mat4 {
    Mat4::from_cols_array_2d(&[*a, *b, *c, [0.0, 0.0, 0.0, 1.0]]).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    const AIM: Aim = Aim { used: [100.0, 40.0], degrees: [0.15, -0.15], look: [30.0, 20.0], extra: [2.0, -1.0, 5.0] };

    fn close(a: Mat4, b: Mat4) {
        assert!(a.abs_diff_eq(b, 1e-5), "{a:?}\n{b:?}");
    }

    // render-thread / 视角用最新的鼠标输入 / 录制前又动了鼠标：和逻辑自己转过去算出来的相机一样，镜头晃动留着
    #[test]
    fn 录制前又动了鼠标() {
        let shake = Mat4::from_rotation_z(0.1) * Mat4::from_translation(Vec3::new(0.02, -0.01, 0.0));
        let view = shake * Mat4::from_quat(rotation(32.0, 19.0, 5.0).conjugate());
        // 多动了 (20, 40)：偏航 +3 度，俯仰反着来 -6 度
        let turn = AIM.turn([120.0, 80.0]).expect("动过了");
        close(view * turn, shake * Mat4::from_quat(rotation(35.0, 13.0, 5.0).conjugate()));
        // 转过头的夹在正下方：俯仰 90，另加的 -1 照加
        let turn = AIM.turn([100.0, -10_000.0]).unwrap();
        close(view * turn, shake * Mat4::from_quat(rotation(32.0, 89.0, 5.0).conjugate()));
        assert!(AIM.turn(AIM.used).is_none(), "没再动过就不改");
    }

    // render-thread / 视角用最新的鼠标输入 / 手跟着相机：枪的根矩阵反着转，画出来的位置不变
    #[test]
    fn 手跟着相机() {
        let view = Mat4::from_quat(rotation(32.0, 19.0, 5.0).conjugate());
        let root = Mat4::from_translation(Vec3::new(0.3, -0.2, 0.7)) * Mat4::from_rotation_x(0.4);
        let turn = AIM.turn([150.0, 90.0]).unwrap();
        let moved = unrows(&rows(turn.transpose() * root));
        close(view * turn * moved, view * root);
    }

    // render-thread / 视角用最新的鼠标输入 / 开着界面
    #[test]
    fn 开着界面不补() {
        assert!(steering(true, true, false));
        assert!(!steering(true, true, true), "开着物品栏");
        assert!(!steering(true, false, false), "鼠标没抓着");
        assert!(!steering(false, true, false), "不在世界里");
    }

    // 跑分的假鼠标就是一左一右来回动：累计回到原处的那一帧不用转，但延迟要按最后那次算
    #[test]
    fn 来回动了也算用上() {
        let (m, t) = (Mouse::default(), Instant::now());
        let aim = Aim { used: m.total(), ..AIM };
        assert_eq!(aim.catch_up(&m), (None, None));
        m.add(1.0, 0.0, t + Duration::from_millis(1));
        let (turn, at) = aim.catch_up(&m);
        assert!(turn.is_some() && at == Some(t + Duration::from_millis(1)));
        m.add(-1.0, 0.0, t + Duration::from_millis(2));
        assert_eq!(aim.catch_up(&m), (None, Some(t + Duration::from_millis(2))));
    }

    #[test]
    fn 累计和时刻() {
        let m = Mouse::default();
        assert_eq!(m.read(), ([0.0; 2], None));
        let at = Instant::now();
        m.add(1.5, 2.0, at);
        m.add(-4.0, 1.0, at + Duration::from_millis(3));
        assert_eq!(m.read(), ([-2.5, 3.0], Some(at + Duration::from_millis(3))));
    }
}
