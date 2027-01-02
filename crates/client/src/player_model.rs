//! 原版玩家模型（宽、细两种手臂），照 PlayerModel.createMesh / HumanoidModel.createMesh / setupAnim、
//! ModelPart.Cube 的 UV 展开和 LivingEntityRenderer 的变换写。

use gfx::EntityVertex;
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::animation::AnimationCtx;
use sim::player::Player;

const TEX: f32 = 64.0;

/// 皮肤外层显示哪些（位 = options::MODEL_PARTS 的下标）。
pub static OUTER_LAYERS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0x3F);

pub(crate) fn outer(part: usize) -> bool {
    OUTER_LAYERS.load(std::sync::atomic::Ordering::Relaxed) >> part & 1 != 0
}

pub(crate) struct Cube {
    pub u: f32,
    pub v: f32,
    pub min: [f32; 3],
    pub size: [f32; 3],
    pub grow: f32,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct PartPose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub x_rot: f32,
    pub y_rot: f32,
    pub z_rot: f32,
}

impl PartPose {
    pub fn offset(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z, ..Default::default() }
    }

    /// ModelPart.translateAndRotate。
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_translation(Vec3::new(self.x, self.y, self.z) / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, self.z_rot, self.y_rot, self.x_rot))
    }
}

/// 一个立方体的 6 个面（顶点顺序和 UV 照 ModelPart.Cube 构造函数）。
pub(crate) fn emit_cube(out: &mut Vec<EntityVertex>, m: &Mat4, c: &Cube) {
    let (w, h, d) = (c.size[0], c.size[1], c.size[2]);
    let (x0, y0, z0) = (c.min[0] - c.grow, c.min[1] - c.grow, c.min[2] - c.grow);
    let (x1, y1, z1) = (c.min[0] + w + c.grow, c.min[1] + h + c.grow, c.min[2] + d + c.grow);
    let t0 = Vec3::new(x0, y0, z0);
    let t1 = Vec3::new(x1, y0, z0);
    let t2 = Vec3::new(x1, y1, z0);
    let t3 = Vec3::new(x0, y1, z0);
    let l0 = Vec3::new(x0, y0, z1);
    let l1 = Vec3::new(x1, y0, z1);
    let l2 = Vec3::new(x1, y1, z1);
    let l3 = Vec3::new(x0, y1, z1);
    let (u, v) = (c.u, c.v);
    let u0 = u;
    let u1 = u + d;
    let u2 = u + d + w;
    let u22 = u + d + w + w;
    let u3 = u + d + w + d;
    let u4 = u + d + w + d + w;
    let v0 = v;
    let v1 = v + d;
    let v2 = v + d + h;
    let faces: [([Vec3; 4], f32, f32, f32, f32, Vec3); 6] = [
        ([l1, l0, t0, t1], u1, v0, u2, v1, Vec3::NEG_Y),
        ([t2, t3, l3, l2], u2, v1, u22, v0, Vec3::Y),
        ([t0, l0, l3, t3], u0, v1, u1, v2, Vec3::NEG_X),
        ([t1, t0, t3, t2], u1, v1, u2, v2, Vec3::NEG_Z),
        ([l1, t1, t2, l2], u2, v1, u3, v2, Vec3::X),
        ([l0, l1, l2, l3], u3, v1, u4, v2, Vec3::Z),
    ];
    let normal_m = Mat4::from_mat3(glam::Mat3::from_mat4(*m).inverse().transpose());
    for (verts, fu0, fv0, fu1, fv1, n) in faces {
        // Polygon：顶点 0..3 依次是 (u1,v0) (u0,v0) (u0,v1) (u1,v1)。
        let uvs = [[fu1, fv0], [fu0, fv0], [fu0, fv1], [fu1, fv1]];
        let nn = normal_m.transform_vector3(n).normalize_or_zero().to_array();
        let corner = |i: usize| EntityVertex::skin(m.transform_point3(verts[i] / 16.0).to_array(), [uvs[i][0] / TEX, uvs[i][1] / TEX], nn);
        for i in [0, 1, 2, 2, 3, 0] {
            out.push(corner(i));
        }
    }
}

fn rot_lerp(pt: f32, a: f32, b: f32) -> f32 {
    let mut d = (b - a) % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    }
    if d < -180.0 {
        d += 360.0;
    }
    a + pt * d
}

fn wrap(a: f32) -> f32 {
    rot_lerp(1.0, 0.0, a)
}

/// 身上的火（FlameFeatureRenderer）：一层层往上变窄的火焰，总是朝着相机。
fn flames(out: &mut Vec<EntityVertex>, at: Vec3, p: &Player, cam_yaw: f32) {
    let Some(id) = world::blocks::reg().default_of("fire") else { return };
    let layer = world::visual::visuals().particle[id as usize].0;
    let s = sim::player::WIDTH as f32 * 1.4;
    let mut h = p.height(p.pose) as f32 / s;
    let m = Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_rotation_y((180.0 - cam_yaw).to_radians()) * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.3 - h.floor() * 0.02));
    let (mut r, mut y, mut z) = (0.5, 0.0, 0.0);
    let mut flip = false;
    while h > 0.0 {
        let (a, b) = if flip { (0.0, 1.0) } else { (1.0, 0.0) };
        let q = [([-r, y], [a, 1.0]), ([r, y], [b, 1.0]), ([r, y + 1.4], [b, 0.0]), ([-r, y + 1.4], [a, 0.0])];
        for i in [0, 1, 2, 2, 3, 0] {
            let ([x, yy], uv) = q[i];
            let mut v = EntityVertex::skin(m.transform_point3(Vec3::new(x, yy, z)).to_array(), uv, [0.0, 1.0, 0.0]);
            (v.light, v.info) = ([1.0, 1.0], [1, layer, 2, 0]);
            out.push(v);
        }
        h -= 0.45;
        y += 0.45;
        r *= 0.9;
        z -= 0.03;
        flip = !flip;
    }
}

/// 这一刻身体的姿势：root 是模型 → 玩家脚底坐标，其余是各部位在模型里的位置。
pub struct Pose {
    root: Mat4,
    /// 潜行时整个人往下挪的。
    sink: Vec3,
    head: PartPose,
    body: PartPose,
    right_arm: PartPose,
    left_arm: PartPose,
    right_leg: PartPose,
    left_leg: PartPose,
}

impl Pose {
    /// 头 → 玩家脚底坐标。
    pub fn head(&self) -> Mat4 {
        self.root * self.head.matrix()
    }

    /// 6 个部位的姿势，和模组看到的一样（mod-client-render D5；只有测试用）。
    #[cfg(test)]
    pub fn humanoid(&self) -> modapi::client::render::HumanoidPose {
        Self::parts_to_humanoid([self.head, self.body, self.right_arm, self.left_arm, self.right_leg, self.left_leg])
    }

    /// 头、身体、右臂、左臂、右腿、左腿 → 给模组的姿势。
    pub(crate) fn parts_to_humanoid(q: [PartPose; 6]) -> modapi::client::render::HumanoidPose {
        use modapi::client::render::{HumanoidPose, PartPose as P};
        let c = |q: PartPose| P { x: q.x, y: q.y, z: q.z, x_rot: q.x_rot, y_rot: q.y_rot, z_rot: q.z_rot };
        HumanoidPose { head: c(q[0]), body: c(q[1]), right_arm: c(q[2]), left_arm: c(q[3]), right_leg: c(q[4]), left_leg: c(q[5]), root: Mat4::IDENTITY }
    }

    /// [`Pose::parts_to_humanoid`] 反过来。
    fn humanoid_to_parts(m: &modapi::client::render::HumanoidPose) -> [PartPose; 6] {
        let c = |q: &modapi::client::render::PartPose| PartPose { x: q.x, y: q.y, z: q.z, x_rot: q.x_rot, y_rot: q.y_rot, z_rot: q.z_rot };
        [c(&m.head), c(&m.body), c(&m.right_arm), c(&m.left_arm), c(&m.right_leg), c(&m.left_leg)]
    }
}

/// 一条手臂的内外两层（PlayerModel.createMesh）。
pub(crate) fn arm_cubes(right: bool, slim: bool) -> [Cube; 2] {
    let w = if slim { 3.0 } else { 4.0 };
    let x = if right { 1.0 - w } else { -1.0 };
    let (inner, sleeve) = if right { ((40.0, 16.0), (40.0, 32.0)) } else { ((32.0, 48.0), (48.0, 48.0)) };
    [(inner, 0.0), (sleeve, 0.25)].map(|((u, v), grow)| Cube { u, v, min: [x, -2.0, -2.0], size: [w, 12.0, 4.0], grow })
}

/// 披风的三个角度：前后、左右、上下掀（AvatarRenderer.extractCapeState），单位是度。
pub(crate) fn cape_angles(p: &Player, pt: f32) -> [f32; 3] {
    let d = p.cloak_at(pt) - p.pos_at(pt as f64);
    let body = rot_lerp(pt, p.y_body_rot_o, p.y_body_rot).to_radians();
    let (fx, fz) = (body.sin() as f64, -body.cos() as f64);
    let fly = ((p.gliding as f32 + pt).powi(2) / 100.0).clamp(0.0, 1.0);
    let lean = ((d.x * fx + d.z * fz) as f32 * 100.0 * (1.0 - fly)).clamp(0.0, 150.0);
    let side = ((d.x * fz - d.z * fx) as f32 * 100.0).clamp(-20.0, 20.0);
    let flap = (d.y as f32 * 10.0).clamp(-6.0, 32.0) + (p.walk_dist_at(pt) * 6.0).sin() * 32.0 * p.bob_at(pt);
    [lean, side, flap]
}

/// CapeLayer、PlayerCapeModel。`body` 是身体的矩阵。
fn cape(out: &mut Vec<EntityVertex>, body: &Mat4, p: &Player, pt: f32, slot: &crate::skins::Slot, light: [f32; 2]) {
    let [lean, side, flap] = cape_angles(p, pt);
    let turn = Mat4::from_rotation_x((6.0 + lean / 2.0 + flap).to_radians())
        * Mat4::from_rotation_z((side / 2.0).to_radians())
        * Mat4::from_rotation_y((180.0 - side / 2.0).to_radians());
    let m = *body * Mat4::from_translation(Vec3::Z * 2.0 / 16.0) * turn;
    let start = out.len();
    emit_cube(out, &m, &Cube { u: 0.0, v: 0.0, min: [-5.0, 0.0, -1.0], size: [10.0, 16.0, 1.0], grow: 0.0 });
    slot.apply(&mut out[start..], 32.0);
    for v in &mut out[start..] {
        v.light = light;
    }
}

/// 画哪些部位。
#[derive(Clone, Copy, PartialEq)]
pub enum Show {
    All,
    /// 旁观模式。
    Head,
    /// 镜头就在头里。
    Body,
}

/// 两只手在做什么。
#[derive(Clone, Copy, Default)]
pub struct Arms {
    /// 主手、副手拿着东西。
    pub holding: [bool; 2],
    /// 主手、副手拿的东西举起来是挡（`blocks_attacks`）。
    pub blocks: [bool; 2],
    /// 正在挥的是副手。
    pub swing_off: bool,
}

impl From<bool> for Arms {
    /// 只说主手拿没拿东西。
    fn from(main: bool) -> Self {
        [main, false].into()
    }
}

impl From<[bool; 2]> for Arms {
    fn from(holding: [bool; 2]) -> Self {
        Self { holding, ..Self::default() }
    }
}

/// `HumanoidModel.poseBlockingArm`：举着挡的那只胳膊的 (x_rot, y_rot)。`x_rot` 是只有走路摆动时的。
fn blocking_arm(x_rot: f32, head: &PartPose, right: bool) -> (f32, f32) {
    use std::f32::consts::{FRAC_PI_6, PI};
    let side = if right { -FRAC_PI_6 } else { FRAC_PI_6 };
    (x_rot * 0.5 - 0.942_477_9 + head.x_rot.clamp(-PI * 4.0 / 9.0, 0.436_332_32), side + head.y_rot.clamp(-FRAC_PI_6, FRAC_PI_6))
}

#[cfg(test)]
mod blocking_arm_tests {
    use super::*;

    fn close(a: (f32, f32), b: (f32, f32)) {
        assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?} 应是 {b:?}");
    }

    // vanilla-extra-shields / 盾牌的样子：手臂跟着头转，转到头为止
    #[test]
    fn follows_the_head_within_limits() {
        let look = |x: f32, y: f32| PartPose { x_rot: x, y_rot: y, ..PartPose::offset(0.0, 0.0, 0.0) };
        close(blocking_arm(0.0, &look(0.0, 0.0), true), (-0.942_478, -0.523_599));
        close(blocking_arm(0.4, &look(0.1, 0.2), false), (-0.642_478, 0.723_599));
        close(blocking_arm(0.0, &look(1.5, 1.5), true), (-0.506_146, 0.0));
        close(blocking_arm(0.0, &look(-1.5, -1.5), true), (-2.338_741, -1.047_198));
    }
}

/// `attack` = 挥手进度（0 = 没在挥）。
/// `moves` = 做模组换的动作（第三人称）。
pub fn pose(p: &Player, pt: f32, attack: f32, arms: impl Into<Arms>, moves: bool, mods: &crate::modworld::ModRender) -> Pose {
    let Arms { holding, blocks, swing_off } = arms.into();
    let crouch = p.is_crouching_pose();
    let body_rot = rot_lerp(pt, p.y_body_rot_o, p.y_body_rot);
    let head_rot = rot_lerp(pt, p.y_head_rot_o, p.y_head_rot);
    let head_yaw = wrap(head_rot - body_rot);
    let walk_pos = p.walk.position_at(pt);
    let walk_speed = p.walk.speed_at(pt);
    let age = p.tick_count as f32 + pt;

    // HumanoidModel.setupAnim（speedValue = 1，空手）。
    let pi = std::f32::consts::PI;
    let mut head = PartPose::offset(0.0, 0.0, 0.0);
    let mut body = PartPose::offset(0.0, 0.0, 0.0);
    let mut right_arm = PartPose::offset(-5.0, 2.0, 0.0);
    let mut left_arm = PartPose::offset(5.0, 2.0, 0.0);
    let mut right_leg = PartPose::offset(-1.9, 12.0, 0.0);
    let mut left_leg = PartPose::offset(1.9, 12.0, 0.0);
    let fly = p.gliding > 0;
    let swim = p.swim_amount_at(pt);
    // 模组换的动作（第一人称不做）
    let anim = mods.content.animation().filter(|_| moves);
    let ctx = AnimationCtx { player: p, partial_tick: pt, age, limb_swing: walk_pos, limb_swing_amount: walk_speed, net_head_yaw: head_yaw, head_pitch: p.x_rot, attacking: attack > 0.0, body_rot };
    let mut cancel = false;
    let mut whole = Mat4::IDENTITY;
    if let Some(a) = anim {
        let mut m = Pose::parts_to_humanoid([head, body, right_arm, left_arm, right_leg, left_leg]);
        cancel = a.pre(&ctx, &mut m);
        [head, body, right_arm, left_arm, right_leg, left_leg] = Pose::humanoid_to_parts(&m);
    }
    if !cancel {
        // 滑翔时手脚摆得慢（HumanoidRenderState.speedValue）、抬着头
        let calm = if fly { ((p.delta.length_squared() / 0.2) as f32).powi(3).max(1.0) } else { 1.0 };
        let walk_speed = walk_speed / calm;
        head.x_rot = if fly { -pi / 4.0 } else { p.x_rot.to_radians() };
        head.y_rot = head_yaw.to_radians();
        right_arm.x_rot = (walk_pos * 0.6662 + pi).cos() * 2.0 * walk_speed * 0.5;
        left_arm.x_rot = (walk_pos * 0.6662).cos() * 2.0 * walk_speed * 0.5;
        right_leg.x_rot = (walk_pos * 0.6662).cos() * 1.4 * walk_speed;
        left_leg.x_rot = (walk_pos * 0.6662 + pi).cos() * 1.4 * walk_speed;
        right_leg.y_rot = 0.005;
        left_leg.y_rot = -0.005;
        right_leg.z_rot = 0.005;
        left_leg.z_rot = -0.005;
        if p.riding {
            right_arm.x_rot -= pi / 5.0;
            left_arm.x_rot -= pi / 5.0;
            (right_leg.x_rot, right_leg.y_rot, right_leg.z_rot) = (-1.413_716_7, pi / 10.0, 0.078_539_82);
            (left_leg.x_rot, left_leg.y_rot, left_leg.z_rot) = (-1.413_716_7, -pi / 10.0, -0.078_539_82);
        }
        // HumanoidModel.poseRightArm、poseLeftArm（ArmPose.ITEM）：拿着东西手往前抬
        for (off, _) in [false, true].into_iter().zip(holding).filter(|h| h.1) {
            let arm = if p.left_handed != off { &mut left_arm } else { &mut right_arm };
            if p.holding == off as u8 + 1 && blocks[off as usize] {
                (arm.x_rot, arm.y_rot) = blocking_arm(arm.x_rot, &head, p.left_handed == off);
                continue;
            }
            arm.x_rot = arm.x_rot * 0.5 - pi / 10.0;
            arm.y_rot = 0.0;
        }
        // ArmPose.SPYGLASS：举着望远镜贴到眼睛上（WarBorn 的望远镜用的就是它）
        let up = (head.x_rot - 1.919_862_2 - if crouch { 0.261_799_4 } else { 0.0 }).clamp(-2.4, 3.3);
        // 主手在左边时，主手举着的是左臂，副手举着的是右臂
        match (p.scoping, p.left_handed) {
            (0, _) => {}
            (1, false) | (2, true) => (right_arm.x_rot, right_arm.y_rot) = (up, head.y_rot - 0.261_799_4),
            _ => (left_arm.x_rot, left_arm.y_rot) = (up, head.y_rot + 0.261_799_4),
        }
        // HumanoidModel.setupAttackAnimation（WHACK）：在走路摆臂之后、潜行之前。
        let left_swings = p.left_handed != swing_off;
        if attack > 0.0 {
            body.y_rot = (attack.sqrt() * pi * 2.0).sin() * if left_swings { -0.2 } else { 0.2 };
            right_arm.z = body.y_rot.sin() * 5.0;
            right_arm.x = -body.y_rot.cos() * 5.0;
            left_arm.z = -body.y_rot.sin() * 5.0;
            left_arm.x = body.y_rot.cos() * 5.0;
            right_arm.y_rot += body.y_rot;
            left_arm.y_rot += body.y_rot;
            left_arm.x_rot += body.y_rot;
            let out_quart = 1.0 - (1.0 - attack).powi(4);
            let aa = (out_quart * pi).sin();
            let bb = (attack * pi).sin() * -(head.x_rot - 0.7) * 0.75;
            let arm = if left_swings { &mut left_arm } else { &mut right_arm };
            arm.x_rot -= aa * 1.2 + bb;
            arm.y_rot += body.y_rot * 2.0;
            arm.z_rot += (attack * pi).sin() * -0.4;
        }
        if crouch {
            body.x_rot = 0.5;
            right_arm.x_rot += 0.4;
            left_arm.x_rot += 0.4;
            right_leg.z += 4.0;
            left_leg.z += 4.0;
            head.y += 4.2;
            body.y += 3.2;
            left_arm.y += 3.2;
            right_arm.y += 3.2;
        }
        // AnimationUtils.bobModelPart（下面 swim 动画之前）
        right_arm.z_rot += (age * 0.09).cos() * 0.05 + 0.05;
        right_arm.x_rot += (age * 0.067).sin() * 0.05;
        left_arm.z_rot -= (age * 0.09).cos() * 0.05 + 0.05;
        left_arm.x_rot -= (age * 0.067).sin() * 0.05;

        // HumanoidModel.setupSwimAnimation（陆地上趴着爬）
        if swim > 0.0 {
            let lerp = |a: f32, from: f32, to: f32| from + (to - from) * a;
            let rot_lerp_rad = |a: f32, from: f32, to: f32| {
                let mut d = to - from;
                while d < -pi {
                    d += 2.0 * pi;
                }
                while d >= pi {
                    d -= 2.0 * pi;
                }
                from + a * d
            };
            let q = |x: f32| -65.0 * x + x * x;
            head.x_rot = rot_lerp_rad(swim, head.x_rot, -pi / 4.0);
            let sp = walk_pos % 26.0;
            if p.holding != 0 {
                // 用着东西的手不划水（state.isUsingItem）
            } else if sp < 14.0 {
                left_arm.x_rot = rot_lerp_rad(swim, left_arm.x_rot, 0.0);
                right_arm.x_rot = lerp(swim, right_arm.x_rot, 0.0);
                left_arm.y_rot = rot_lerp_rad(swim, left_arm.y_rot, pi);
                right_arm.y_rot = lerp(swim, right_arm.y_rot, pi);
                left_arm.z_rot = rot_lerp_rad(swim, left_arm.z_rot, pi + 1.870_796_4 * q(sp) / q(14.0));
                right_arm.z_rot = lerp(swim, right_arm.z_rot, pi - 1.870_796_4 * q(sp) / q(14.0));
            } else if sp < 22.0 {
                let t = (sp - 14.0) / 8.0;
                left_arm.x_rot = rot_lerp_rad(swim, left_arm.x_rot, pi / 2.0 * t);
                right_arm.x_rot = lerp(swim, right_arm.x_rot, pi / 2.0 * t);
                left_arm.y_rot = rot_lerp_rad(swim, left_arm.y_rot, pi);
                right_arm.y_rot = lerp(swim, right_arm.y_rot, pi);
                left_arm.z_rot = rot_lerp_rad(swim, left_arm.z_rot, 5.012_389 - 1.870_796_4 * t);
                right_arm.z_rot = lerp(swim, right_arm.z_rot, 1.270_796_3 + 1.870_796_4 * t);
            } else {
                let t = (sp - 22.0) / 4.0;
                left_arm.x_rot = rot_lerp_rad(swim, left_arm.x_rot, pi / 2.0 - pi / 2.0 * t);
                right_arm.x_rot = lerp(swim, right_arm.x_rot, pi / 2.0 - pi / 2.0 * t);
                left_arm.y_rot = rot_lerp_rad(swim, left_arm.y_rot, pi);
                right_arm.y_rot = lerp(swim, right_arm.y_rot, pi);
                left_arm.z_rot = rot_lerp_rad(swim, left_arm.z_rot, pi);
                right_arm.z_rot = lerp(swim, right_arm.z_rot, pi);
            }
            left_leg.x_rot = lerp(swim, left_leg.x_rot, 0.3 * (walk_pos * 0.333_333_34 + pi).cos());
            right_leg.x_rot = lerp(swim, right_leg.x_rot, 0.3 * (walk_pos * 0.333_333_34).cos());
        }

        // 模组的姿势后处理（Mixin 注入 HumanoidModel#setupAnim 末尾；setupAnim 被换掉时一起跳过）
        if mods.content.has_setup_anim() {
            let mut m = Pose::parts_to_humanoid([head, body, right_arm, left_arm, right_leg, left_leg]);
            mods.content.fire_setup_anim(&mut m, &crate::modworld::render_state(p, pt, mods.player));
            whole = m.root;
            [head, body, right_arm, left_arm, right_leg, left_leg] = Pose::humanoid_to_parts(&m);
        }
    }
    if let Some(a) = anim {
        let mut m = Pose::parts_to_humanoid([head, body, right_arm, left_arm, right_leg, left_leg]);
        a.post(&ctx, &mut m);
        [head, body, right_arm, left_arm, right_leg, left_leg] = Pose::humanoid_to_parts(&m);
    }
    // LivingEntityRenderer：平移到实体位置（含潜行的渲染偏移）→ 转身体朝向 → 翻转 → 0.9375 → 下移 1.501。
    let sink = if crouch { Vec3::new(0.0, -2.0 / 16.0, 0.0) } else { Vec3::ZERO };
    // AvatarRenderer.setupRotations：趴着时身体往前放平，姿势是趴下时再挪一下。
    let mut lie = Mat4::IDENTITY;
    if swim > 0.0 {
        lie = Mat4::from_rotation_x((swim * -90.0f32).to_radians());
        if p.is_crawling_pose() {
            lie *= Mat4::from_translation(Vec3::new(0.0, -1.0, 0.3));
        }
    }
    // AvatarRenderer.setupRotations：滑翔时身体放平、朝着飞的方向侧
    if fly {
        let t = p.gliding as f32 + pt;
        lie = Mat4::from_rotation_x(((t * t / 100.0).min(1.0) * (-90.0 - p.x_rot)).to_radians());
        let (l, v) = (p.look_vector(), p.delta.as_vec3());
        let (lh, vh) = (l.x * l.x + l.z * l.z, v.x * v.x + v.z * v.z);
        if lh > 0.0 && vh > 0.0 {
            let dot = (v.x * l.x + v.z * l.z) / (lh * vh).sqrt();
            lie *= Mat4::from_rotation_y((v.x * l.z - v.z * l.x).signum() * dot.abs().min(1.0).acos());
        }
    }
    // LivingEntityRenderer.setupRotations：死了往旁边倒
    let fall = if p.alive() { 0.0 } else { (((p.vitals.death_time as f32 + pt - 1.0) / 20.0 * 1.6).max(0.0).sqrt()).min(1.0) };
    let vanilla = Mat4::from_rotation_y((180.0 - body_rot).to_radians()) * Mat4::from_rotation_z((fall * 90.0).to_radians()) * lie;
    let turn = anim.map_or(vanilla, |a| a.rotate(&ctx, vanilla));
    let root = Mat4::from_translation(sink)
        * turn
        * whole
        * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(0.9375))
        * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
    Pose { root, sink, head, body, right_arm, left_arm, right_leg, left_leg }
}

/// 生成玩家模型的顶点（相对相机坐标）。`held` = 主手拿的东西，`light` = (天空, 方块) / 15。
#[allow(clippy::too_many_arguments)]
pub fn build(verts: &mut crate::blockitem::Verts, p: &Player, pt: f32, cam_pos: glam::DVec3, show: Show, attack: f32, held: Option<sim::item::Stack>, gear: crate::curio::Gear, light: [f32; 2], cam_yaw: f32, moves: bool, mods: &crate::modworld::ModRender) -> [Mat4; 2] {
    let out = &mut verts.solid;
    let start = out.len();
    let hands = [held.clone(), gear.offhand.clone()];
    let arms = Arms { holding: hands.clone().map(|s| s.is_some()), blocks: [0, 1].map(|k| p.holding == k as u8 + 1 && hands[k].clone().is_some_and(|s| sim::blocking::raises(&s))), swing_off: gear.swing_off };
    let pose = pose(p, pt, attack, arms, moves, mods);
    let Pose { root, sink, head, body, right_arm, left_arm, right_leg, left_leg } = pose;
    let at = (p.pos_at(pt as f64) - cam_pos).as_vec3();
    let root = Mat4::from_translation(at) * root;
    let show_body = show != Show::Head;

    let cube = |u: f32, v: f32, min: [f32; 3], size: [f32; 3], grow: f32| Cube { u, v, min, size, grow };
    let parts: [(PartPose, [Cube; 2], bool); 6] = [
        (head, [cube(0.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.0), cube(32.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.5)], show != Show::Body),
        (body, [cube(16.0, 16.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.0), cube(16.0, 32.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.25)], show_body),
        (right_arm, arm_cubes(true, gear.look.slim), show_body),
        (left_arm, arm_cubes(false, gear.look.slim), show_body),
        (right_leg, [cube(0.0, 16.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0), cube(0.0, 32.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.25)], show_body),
        (left_leg, [cube(16.0, 48.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0), cube(0.0, 48.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.25)], show_body),
    ];
    // parts 的顺序 → MODEL_PARTS 的下标
    for ((pose, cubes, visible), layer) in parts.iter().zip([5, 0, 2, 1, 4, 3]) {
        if !visible {
            continue;
        }
        let m = root * pose.matrix();
        emit_cube(out, &m, &cubes[0]);
        if outer(layer) {
            emit_cube(out, &m, &cubes[1]);
        }
    }
    gear.look.body.apply(&mut out[start..], 64.0);
    if gear.wings && show_body {
        let first = out.len();
        crate::things::wings(out, &root, p, pt, light, gear.look.wings);
        if gear.armor[2].as_ref().is_some_and(|s| s.name() == "elytra" && s.has_foil()) {
            for v in &mut out[first..] {
                v.info[2] |= 512;
            }
        }
    }
    let red = if p.vitals.hurt_time > 0 || !p.alive() { [1.0, 0.45, 0.45, 1.0] } else { [1.0; 4] };
    for v in &mut out[start..] {
        (v.light, v.color) = (light, red);
    }
    if let Some(slot) = gear.look.cape.filter(|_| show == Show::All && !gear.wings) {
        // CapeLayer：穿着胸甲往外让一点
        let off = if gear.chest { Vec3::new(0.0, -0.053125, 0.06875) } else { Vec3::ZERO };
        cape(out, &(root * Mat4::from_translation(off) * body.matrix()), p, pt, &slot, light);
    }
    if show_body {
        crate::curio::worn(verts, &(root * body.matrix()), &gear, light);
    }
    // 护甲照着身上各部分的姿势摆
    let b = crate::outfit::Body { root, parts: [head, body, right_arm, left_arm, right_leg, left_leg], head: show != Show::Body, body: show_body };
    let model = Pose::parts_to_humanoid(b.parts);
    let wearer = if gear.other { modapi::client::worn::Wearer::Other } else { modapi::client::worn::Wearer::Me };
    let ctx = modapi::client::worn::WornCtx { wearer, pose: root, model: &model, head: show != Show::Body, body: show_body, light, armor: gear.armor, extra: &gear.extra };
    crate::curio::worn_layers(verts, mods.content, cam_pos, ctx);
    let out = &mut verts.solid;
    if p.vitals.fire > 0 && show_body {
        flames(out, at + sink, p, cam_yaw);
    }
    // ItemInHandLayer：translateToHand(右臂) → rotX(−90°) → rotY(180°) → translate(1/16, 0.125, −0.625) → thirdperson_righthand。
    // PlayerModel.translateToHand：细手臂往里挪半格
    let thin = if gear.look.slim { 0.5 } else { 0.0 };
    let hands = [(right_arm, 1.0), (left_arm, -1.0)].map(|(arm, side)| {
        root * PartPose { x: arm.x + thin * side, ..arm }.matrix()
            * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
            * Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_translation(Vec3::new(side / 16.0, 0.125, -0.625))
    });
    // ItemInHandLayer：主手、副手各在自己那只胳膊上
    for (off, held) in [(false, held), (true, gear.offhand)] {
        let Some(s) = held.filter(|h| show_body && !(mods.player.is_local() && crate::modmodels::owns_hand(Some(h.clone()), false))) else { continue };
        let left = p.left_handed != off;
        let hand = hands[left as usize];
        if crate::modmodels::is_solid(s.id) {
            use modapi::client::render::ItemDisplayContext::{ThirdPersonLeftHand, ThirdPersonRightHand};
            let at = hand * crate::modmodels::display(&s, if left { ThirdPersonLeftHand } else { ThirdPersonRightHand });
            verts.solids.push(crate::blockitem::Solid { stack: s, at, light });
        } else if let Some(look) = crate::gui::held_by(crate::gui::in_hand(p, gear.other, off, &s), || crate::blockitem::paint_stack(&s, false, crate::blockitem::At::Hand)) {
            let m = hand * crate::blockitem::display(&look.third[left as usize], left);
            crate::blockitem::emit_paint(verts, &look, &m, &Mat4::IDENTITY, light, false);
        }
    }
    // 模组的层（RenderLayer.submit）：在写死的附加物之后；旁观（Show::Head）、真实第一人称的身体（Show::Body）不调
    if mods.layers && show == Show::All && mods.content.has_layers() {
        let model = Pose::parts_to_humanoid([head, body, right_arm, left_arm, right_leg, left_leg]);
        let state = crate::modworld::render_state(p, pt, mods.player);
        let ctx = modapi::client::render::LayerCtx { pose: root, light, partial_tick: pt, state: &state, model: &model };
        let mut g = crate::modworld::ModWorld { verts, mode: crate::modworld::Mode::Layer, cam_pos };
        mods.content.fire_layers(&mut g, &ctx);
    }
    hands
}
