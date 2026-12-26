//! 模组管第一人称的镜头（openspec 变更 realcamera-mod，design.md D1）。
//!
//! NeoForge 只有 `ViewportEvent.ComputeCameraAngles`（只能改朝向），原件是 Mixin 改 `Camera.setup`；这里合成一个控制器，最多一个。

use crate::{DVec3, Stack};

pub use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};

/// 画一帧时镜头要知道的。没写坐标系的位置都相对玩家脚底。
pub struct CameraScene<'a> {
    pub partial_tick: f32,
    /// 玩家活了多少刻（`Entity.tickCount`）。
    pub tick_count: u32,
    /// 脚底在世界里的位置（按部分刻插过值）。
    pub feet: DVec3,
    /// 眼睛离脚底多高（插过值）。
    pub eye_height: f32,
    /// 碰撞箱多高。
    pub bb_height: f32,
    /// 玩家的视线（度）。
    pub x_rot: f32,
    pub y_rot: f32,
    /// 头的模型坐标 → 脚底坐标（转成世界的轴）：枢轴在原点，脸朝 −Z，Y 朝下，单位是格。
    pub head: Mat4,
    pub spectator: bool,
    pub crouching: bool,
    pub crawling: bool,
    pub gliding: bool,
    /// 主手、副手。
    pub held: [Option<Stack>; 2],
    /// 视角（度）。
    pub fov: f32,
    /// 世界坐标里从哪到哪的射线碰到方块的位置，没碰到是 `None`。
    pub clip: &'a dyn Fn(DVec3, DVec3) -> Option<DVec3>,
}

/// 第一人称时自己的身体怎么画。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraBody {
    /// 不画身体，照旧画手。
    Hands,
    /// 绑在镜头上：`place` 是脚底坐标 → 相机坐标；`back` 是相机的后方；离镜头平面比 `depth` 近的面不画；不画头和手。
    Bound { place: Mat4, back: Vec3, depth: f32 },
    /// 整个人照常画。
    Whole,
}

/// 这一帧的镜头。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    /// 比原版的眼睛挪了多少（世界的轴）。
    pub shift: Vec3,
    /// 朝向：相机的右、上、后是 X、Y、Z。
    pub rotation: Quat,
    /// 准星照旧从眼睛沿玩家的视线出去；假 = 从镜头出去。
    pub aim_from_eye: bool,
    /// 准星从镜头出去时沿镜头的朝向；假 = 沿玩家的视线。
    pub aim_along_camera: bool,
    pub body: CameraBody,
}

/// 第一人称镜头的控制器。
pub trait CameraController: Send + Sync {
    /// 第一人称、没在睡觉时每帧问一次；`None` 是原版的镜头。
    fn update(&self, scene: &CameraScene) -> Option<CameraView>;
    /// 不归它管的那些帧（第三人称、睡觉）调，丢掉平滑用的状态。
    fn reset(&self) {}
}

/// 登记的控制器，记着是谁的。
#[derive(Default)]
pub struct CameraSlot(Option<(&'static str, Box<dyn CameraController>)>);

impl CameraSlot {
    /// 已经有一个时报错，报错里有两个模组的 id。
    pub fn register(&mut self, mod_id: &'static str, c: Box<dyn CameraController>) -> Result<(), String> {
        if let Some((old, _)) = &self.0 {
            return Err(format!("模组 {old} 和 {mod_id} 都登记了第一人称的镜头，只能有一个"));
        }
        self.0 = Some((mod_id, c));
        Ok(())
    }

    pub fn get(&self) -> Option<&dyn CameraController> {
        self.0.as_ref().map(|c| &*c.1)
    }
}
