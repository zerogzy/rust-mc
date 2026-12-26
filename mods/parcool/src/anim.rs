//! 跑酷（ParCool 3.4.3.3）的画面部分：玩家模型的动作（各 Animator 的 animatePre/Post、rotatePre/Post，
//! 角度、缓动照原版抄）、被动的下落动作、第一人称镜头动作。状态都在 [`crate::action`]。
//!
//! 原版 enable_fpv_animation = false：第一人称下模型动作全关（镜头动作照开）。

use crate::action::{A, Anim, Animator, Dir4, DiveHost, Facing, Parkour, SkyDive, dive_factor, from_yaw, yaw_deg};
use modapi::DVec3;
use modapi::client::animation::{AnimationCtx, PlayerAnimation};
use modapi::client::render::{HumanoidPose, Mat4, PartPose, Vec3};
use modapi::player::{Player, Pose};
use std::cell::Cell;
use std::f32::consts::PI;

/// 登记给引擎的动作。
pub struct Animation;

fn pk(p: &Player) -> &Parkour {
    p.ext.get().expect("只在玩家有跑酷状态时调")
}

/// 玩家身上有没有跑酷状态（刚进世界的第一帧还没有）。
fn has(p: &Player) -> bool {
    p.ext.get::<Parkour>().is_some()
}

fn with_parts<R>(c: &AnimationCtx, pose: &mut HumanoidPose, f: impl FnOnce(&mut Tf) -> R) -> R {
    let mut m = [pose.head, pose.body, pose.right_arm, pose.left_arm, pose.right_leg, pose.left_leg];
    let r = f(&mut Tf { m: &mut m, age: c.age, limb: c.limb_swing, limb_amt: c.limb_swing_amount, yaw: c.net_head_yaw, pitch: c.head_pitch, pt: c.partial_tick, attack: c.attacking });
    [pose.head, pose.body, pose.right_arm, pose.left_arm, pose.right_leg, pose.left_leg] = m;
    r
}

impl PlayerAnimation for Animation {
    fn pre(&self, c: &AnimationCtx, pose: &mut HumanoidPose) -> bool {
        has(c.player) && pk(c.player).animator().is_some_and(|a| with_parts(c, pose, |t| anim_pre(c.player, a, t)))
    }

    fn post(&self, c: &AnimationCtx, pose: &mut HumanoidPose) {
        if !has(c.player) {
            return;
        }
        with_parts(c, pose, |t| match pk(c.player).animator() {
            Some(a) => anim_post(c.player, a, t),
            None => passive(c.player, t),
        });
    }

    /// PlayerModelRotator：rotatePre 换掉原版那一整段，rotatePost 接在后面。
    fn rotate(&self, c: &AnimationCtx, vanilla: Mat4) -> Mat4 {
        let Some(a) = c.player.ext.get::<Parkour>().and_then(|k| k.animator()) else { return vanilla };
        let mut r = Rot::new(c.player, c.partial_tick, c.body_rot);
        if rot_pre(c.player, a, &mut r) {
            return r.m;
        }
        rot_post(c.player, a, &mut r, c.limb_swing);
        vanilla * r.m
    }

    fn camera(&self, p: &Player, pt: f32, x_rot: f32) -> (f32, f32) {
        if has(p) { camera(p, pt, x_rot) } else { (x_rot, 0.0) }
    }

    /// HideInBlock：藏着时强制第三人称。
    fn detached(&self, p: &Player) -> bool {
        p.ext.get::<Parkour>().is_some_and(|k| k.hiding())
    }
}

fn rad(d: f32) -> f32 {
    d.to_radians()
}

fn lerp(a: f32, b: f32, f: f32) -> f32 {
    a + (b - a) * f
}

/// EasingFunctions.SinInOutBySquare。
fn sin_io(p: f32) -> f32 {
    if p < 0.5 { 2.0 * p * p } else { 1.0 - 2.0 * (p - 1.0) * (p - 1.0) }
}

/// EasingFunctions.CubicInOut。
fn cubic_io(p: f32) -> f32 {
    if p < 0.5 {
        4.0 * p * p * p
    } else {
        let q = 1.0 - p;
        1.0 - 4.0 * q * q * q
    }
}

/// utilities.Easing：第一个落进区间的那段算数，都没落进就是 phase 本身。
#[derive(Clone, Copy)]
struct E {
    p: f32,
    r: Option<f32>,
}

fn ease(p: f32) -> E {
    E { p, r: None }
}

impl E {
    fn seg(mut self, s: f32, u: f32, f: impl FnOnce(f32) -> f32) -> Self {
        if self.r.is_none() && s <= self.p && self.p < u {
            self.r = Some(f((self.p - s) / (u - s)));
        }
        self
    }
    fn sin(self, s: f32, u: f32, a: f32, b: f32) -> Self {
        self.seg(s, u, |t| lerp(a, b, sin_io(t)))
    }
    fn sq_in(self, s: f32, u: f32, a: f32, b: f32) -> Self {
        self.seg(s, u, |t| lerp(a, b, t * t))
    }
    fn sq_out(self, s: f32, u: f32, a: f32, b: f32) -> Self {
        self.seg(s, u, |t| lerp(a, b, 1.0 - (1.0 - t) * (1.0 - t)))
    }
    fn lin(self, s: f32, u: f32, a: f32, b: f32) -> Self {
        self.seg(s, u, |t| lerp(a, b, t))
    }
    fn get(self) -> f32 {
        self.r.unwrap_or(self.p)
    }
}

// 部位顺序：头、身体、右臂、左臂、右腿、左腿
const HEAD: usize = 0;
const RA: usize = 2;
const LA: usize = 3;
const RL: usize = 4;
const LL: usize = 5;

/// PlayerModelTransformer：改模型各部位（弧度，位置是像素）。
pub struct Tf<'a> {
    pub m: &'a mut [PartPose; 6],
    pub age: f32,
    pub limb: f32,
    pub limb_amt: f32,
    /// netHeadYaw、headPitch（度）。
    pub yaw: f32,
    pub pitch: f32,
    pub pt: f32,
    /// 正在挥右手（attackTime > 0）。
    pub attack: bool,
}

impl Tf<'_> {
    fn rot(&mut self, i: usize, x: f32, y: f32, z: f32) -> &mut Self {
        let q = &mut self.m[i];
        (q.x_rot, q.y_rot, q.z_rot) = (x, y, z);
        self
    }
    fn rot_f(&mut self, i: usize, x: f32, y: f32, z: f32, f: f32) -> &mut Self {
        let q = &mut self.m[i];
        (q.x_rot, q.y_rot, q.z_rot) = (lerp(q.x_rot, x, f), lerp(q.y_rot, y, f), lerp(q.z_rot, z, f));
        self
    }
    fn add(&mut self, i: usize, x: f32, y: f32, z: f32) -> &mut Self {
        let q = &mut self.m[i];
        (q.x_rot, q.y_rot, q.z_rot) = (q.x_rot + x, q.y_rot + y, q.z_rot + z);
        self
    }
    fn add_f(&mut self, i: usize, x: f32, y: f32, z: f32, f: f32) -> &mut Self {
        self.add(i, x * f, y * f, z * f)
    }
    fn tr(&mut self, i: usize, x: f32, y: f32, z: f32) -> &mut Self {
        let q = &mut self.m[i];
        (q.x, q.y, q.z) = (q.x + x, q.y + y, q.z + z);
        self
    }
    /// AnimationUtils.bobArms（makeArmsNatural / makeLegsLittleMoving 用在腿上）。
    fn bob(&mut self, r: usize, l: usize) -> &mut Self {
        let (c, s) = ((self.age * 0.09).cos() * 0.05 + 0.05, (self.age * 0.067).sin() * 0.05);
        self.m[r].z_rot += c;
        self.m[l].z_rot -= c;
        self.m[r].x_rot += s;
        self.m[l].x_rot -= s;
        self
    }
    fn natural(&mut self) -> &mut Self {
        self.bob(RA, LA)
    }
    fn legs_little(&mut self) -> &mut Self {
        self.bob(RL, LL)
    }
    /// makeArmsMoveDynamically / makeLegsMoveDynamically。
    fn dynamic(&mut self, r: usize, l: usize, f: f32) -> &mut Self {
        let (c, s) = ((self.age * 0.56).cos() * 0.8 * f + 0.05, (self.age * 0.56).sin() * 0.8 * f);
        self.m[r].z_rot += c;
        self.m[l].z_rot -= c;
        self.m[r].x_rot += s;
        self.m[l].x_rot -= s;
        self
    }
    fn legs_shake(&mut self, f: f32) -> &mut Self {
        let (c, s) = ((self.age * 0.56).cos() * 0.8 * f + 0.05, (self.age * 0.56).sin() * 0.2 * f);
        self.m[RL].z_rot += c;
        self.m[LL].z_rot += c;
        self.m[RL].x_rot += s;
        self.m[LL].x_rot -= s;
        self
    }
    fn head_pitch_add(&mut self, d: f32) -> &mut Self {
        self.m[HEAD].x_rot = rad(d + self.pitch);
        self
    }
    fn head_pitch(&mut self, d: f32) -> &mut Self {
        self.m[HEAD].x_rot = rad(d);
        self
    }
    fn head_yaw_rad(&mut self, r: f32) -> &mut Self {
        self.m[HEAD].y_rot = r;
        self
    }
    fn head_yaw_add(&mut self, d: f32) -> &mut Self {
        self.m[HEAD].y_rot = rad(d + self.yaw);
        self
    }
    /// rotateAdditionallyHeadRoll：原版加的是 netHeadYaw（照抄）。
    fn head_roll_add(&mut self, d: f32) -> &mut Self {
        self.m[HEAD].z_rot = rad(d + self.yaw);
        self
    }
}

/// PlayerModelRotator：在 setupRotations 那一层（模型翻转之前，y 朝上，单位方块）乘变换。
pub struct Rot {
    pub m: Mat4,
    h: f32,
    pt: f32,
    /// 身体朝向（插值后）。
    y_rot: f32,
    center: bool,
    top: bool,
}

impl Rot {
    pub fn new(p: &Player, pt: f32, y_rot: f32) -> Self {
        let h = if matches!(p.pose, Pose::Crawling | Pose::Crouching) { 0.6 } else { 1.8 };
        Self { m: Mat4::IDENTITY, h, pt, y_rot, center: false, top: false }
    }
    fn center(&mut self) -> &mut Self {
        self.center = true;
        self.ty(self.h / 2.0)
    }
    fn top(&mut self) -> &mut Self {
        self.top = true;
        self.ty(self.h)
    }
    fn ty(&mut self, y: f32) -> &mut Self {
        self.tr(0.0, y, 0.0)
    }
    fn tr(&mut self, x: f32, y: f32, z: f32) -> &mut Self {
        self.m *= Mat4::from_translation(Vec3::new(x, y, z));
        self
    }
    fn pitch(&mut self, a: f32) -> &mut Self {
        self.m *= Mat4::from_rotation_x(-rad(a));
        self
    }
    fn roll(&mut self, a: f32) -> &mut Self {
        self.m *= Mat4::from_rotation_z(-rad(a));
        self
    }
    fn yaw(&mut self, a: f32) -> &mut Self {
        self.m *= Mat4::from_rotation_y(-rad(a));
        self
    }
    fn end(&mut self) {
        if self.center {
            self.m *= Mat4::from_translation(Vec3::new(0.0, -self.h / 2.0, 0.0));
        }
        if self.top {
            self.m *= Mat4::from_translation(Vec3::new(0.0, -self.h, 0.0));
        }
    }
}

fn bb_height(p: &Player) -> f32 {
    p.height(p.pose) as f32
}

fn nrm(v: DVec3) -> DVec3 {
    let l = v.length();
    if l < 1.0e-4 { DVec3::ZERO } else { v / l }
}

/// 视线相对身体朝向偏了多少（原版 FastRun / FastSwim 的 differenceVec.z）。
fn look_side(p: &Player, pt: f32) -> f64 {
    let l = p.look_vector().as_dvec3();
    let b = from_yaw(lerp(p.y_body_rot_o, p.y_body_rot, pt));
    nrm(DVec3::new(l.x * b.x + l.z * b.z, 0.0, -l.x * b.z + l.z * b.x)).z
}

const ROLL_TICKS: f32 = 9.0;
const TAP_TICKS: f32 = 8.0;

thread_local!(static DIVE_OLD: Cell<f32> = const { Cell::new(0.0) });

fn dive_ys(p: &Player, pt: f32) -> f64 {
    pk(p).dive_ys_o + (pk(p).dive_ys - pk(p).dive_ys_o) * pt as f64
}

/// animatePre：返回 true = 不跑原版 setupAnim。
pub fn anim_pre(p: &Player, a: &Animator, t: &mut Tf) -> bool {
    let tick = a.tick as f32 + t.pt;
    match a.kind {
        Anim::ChargeJump => {
            let ap = (tick / 10.0).min(1.0);
            let af = ease(ap).lin(0.0, 8.0, 1.0, 1.0).sin(0.8, 1.0, 1.0, 0.0).get();
            let out = ease(ap).sin(0.0, 1.0, 1.0, 0.0).get();
            let arm_y = ease(ap).sq_out(0.0, 0.35, 0.4, -1.2).sin(0.35, 1.0, -1.2, 0.0).get();
            t.tr(LL, 0.0, -3.4 * af * ease(ap).sq_out(0.0, 0.35, 1.0, -0.25).sin(0.35, 1.0, -0.25, 0.0).get(), -2.6 * af * ease(ap).sq_out(0.0, 0.4, 1.0, -0.4).sin(0.4, 1.0, -0.4, 0.0).get())
                .tr(RL, 0.0, -1.4 * ease(ap).sq_out(0.0, 0.4, 1.0, 1.2).sin(0.4, 1.0, 1.0, 0.0).get(), -1.6 * ease(ap).sq_out(0.0, 0.4, 1.0, 1.5).sin(0.4, 1.0, 1.0, 0.0).get())
                .tr(RA, 0.3 * out, arm_y, 0.0)
                .tr(LA, -0.3 * out, arm_y, 0.0)
                .rot_f(LL, rad(-15.0 + 55.0 * ease(ap).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 1.0, 1.0, 0.15).get()), 0.0, 0.0, af)
                .rot_f(RL, rad(10.0 - 40.0 * ease(ap).sq_out(0.0, 0.25, 0.0, 1.0).sin(0.25, 1.0, 1.0, 0.25).get()), 0.0, 0.0, af)
                .rot(
                    LA,
                    rad(ease(ap).sq_out(0.0, 0.35, 6.0, -190.0).lin(0.35, 0.5, -180.0, -180.0).sin(0.5, 1.0, -180.0, 0.0).get()),
                    0.0,
                    rad(ease(ap).sq_out(0.0, 0.35, -4.0, 2.0).sq_in(0.35, 0.85, 5.0, -15.0).sq_out(0.85, 1.0, -15.0, 0.0).get()),
                )
                .rot(
                    RA,
                    rad(ease(ap).sq_out(0.0, 0.35, -22.0, -190.0).lin(0.35, 0.5, -180.0, -180.0).sin(0.5, 1.0, -180.0, 0.0).get()),
                    0.0,
                    rad(ease(ap).sq_out(0.0, 0.35, 4.0, -2.0).sq_in(0.35, 0.85, -5.0, 15.0).sq_out(0.85, 1.0, 15.0, 0.0).get()),
                )
                .natural()
                .head_pitch_add(ease(ap).sin(0.0, 1.0, -45.0, 0.0).get());
            true
        }
        Anim::JumpCharging => {
            let af = charging_factor(p, t.pt);
            t.tr(LL, 0.0, -3.4 * af, -2.6 * af)
                .tr(RL, 0.0, -1.4 * af, -1.6 * af)
                .tr(RA, 0.3 * af, 0.4 * af, 0.0)
                .tr(LA, -0.3 * af, 0.4 * af, 0.0)
                .rot_f(LL, rad(-15.0), 0.0, 0.0, af)
                .rot_f(RL, rad(10.0), 0.0, 0.0, af)
                .rot_f(LA, rad(6.0), 0.0, rad(-4.0), af)
                .rot_f(RA, rad(-22.0), 0.0, rad(4.0), af)
                .natural()
                .head_pitch_add(-45.0 * af);
            true
        }
        _ => false,
    }
}

/// JumpChargingAnimator.getAnimFactor。
fn charging_factor(p: &Player, pt: f32) -> f32 {
    let pt = if pk(p).charge_not == 0 { pt } else { -pt };
    let tp = ((pk(p).charge_tick as f32 + pt) / 18.0).min(1.0);
    ease(tp).sin(0.0, 1.0, 0.0, 1.0).get()
}

/// 被动的下落动作（PassiveCustomAnimation.animateFalling），没有别的动画时。
pub fn passive(p: &Player, t: &mut Tf) {
    if pk(p).falling_tick < 14 || pk(p).doing(A::Dive) {
        return;
    }
    let phase = (pk(p).falling_tick as f32 + t.pt - 14.0) / 14.0;
    let f = if phase > 1.0 { 1.0 } else { sin_io(phase) };
    t.add(RA, 0.0, 0.0, rad(80.0 * f))
        .add(LA, 0.0, 0.0, rad(-80.0 * f))
        .add(RL, 0.0, 0.0, rad(10.0 * f))
        .add(LL, 0.0, 0.0, rad(-10.0 * f))
        .dynamic(RA, LA, f)
        .legs_shake(f);
}

/// 后空翻（BackwardWallJump、Flipping 后翻共用的那几个曲线）。
fn back_arm_x(p: f32) -> f32 {
    if p < 0.1 {
        1.0 - 100.0 * (p - 0.1) * (p - 0.1)
    } else if p < 0.6 {
        1.0 - sin_io((p - 0.1) * 2.0)
    } else {
        0.1 * sin_io((p - 0.6) * 2.5)
    }
}
fn back_leg(p: f32) -> f32 {
    if p < 0.5 { 8.0 * (p - 0.25) * (p - 0.25) } else { 1.0 - 8.0 * (p - 0.75) * (p - 0.75) }
}
fn arm_z(p: f32) -> f32 {
    if p < 0.5 {
        p * 0.4
    } else if p < 0.75 {
        0.2 + 0.8 * cubic_io((p - 0.5) * 4.0)
    } else {
        1.0 - cubic_io((p - 0.75) * 4.0)
    }
}

/// 后翻的手脚（f = 动画系数，Flipping 是 1）。
fn back_flip(t: &mut Tf, phase: f32, f: f32) {
    let arm_x = lerp(20.0, -190.0, back_arm_x(phase));
    let az = lerp(if phase > 0.75 { 0.0 } else { 14.0 }, 28.0, arm_z(phase));
    let leg = lerp(35.0, -35.0, back_leg(phase));
    let head = lerp(0.0, -45.0, 1.0 - 4.0 * (phase - 0.5) * (phase - 0.5));
    t.head_pitch_add(head)
        .rot_f(RA, rad(arm_x), 0.0, rad(az), f)
        .rot_f(LA, rad(arm_x), 0.0, -rad(az), f)
        .natural()
        .rot_f(RL, rad(leg - 15.0), 0.0, 0.0, f)
        .rot_f(LL, rad(leg + 15.0), 0.0, 0.0, f)
        .legs_little();
}

/// 侧向翻滚的手脚：Dodge.Left 和 Roll.Left 一样（只有总系数不同）。
fn side_left(t: &mut Tf, phase: f32, af: f32) {
    let rax = ease(phase).sin(0.0, 0.4, 0.0, 1.0).lin(0.4, 0.7, 1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
    let lax = ease(phase).sin(0.0, 0.3, 0.0, -0.8).sin(0.3, 0.6, -0.8, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
    let laz = ease(phase).lin(0.0, 0.3, 0.0, 0.0).sin(0.4, 0.7, 0.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
    let raz = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
    let llx = ease(phase).sin(0.0, 0.35, 0.0, 1.0).lin(0.35, 0.65, 1.0, 1.0).sin(0.65, 1.0, 1.0, 0.0).get();
    let llz = ease(phase).lin(0.0, 0.5, 0.0, 0.2).sin(0.5, 0.75, 0.2, 1.0).sin(0.75, 1.0, 1.0, 0.0).get();
    let rlx = ease(phase).lin(0.0, 0.2, 0.0, 0.0).sin(0.2, 0.6, 0.0, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
    let rlz = ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 0.75, 1.0, 0.2).lin(0.75, 1.0, 0.2, 0.0).get();
    let hy = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
    t.rot_f(RL, rad(-85.0 * rlx + 15.0), 0.0, rad(30.0 * rlz), af)
        .rot_f(LL, rad(-85.0 * llx), 0.0, rad(-35.0 * llz), af)
        .rot_f(RA, rad(-60.0 * rax), 0.0, rad(40.0 * raz), af)
        .rot_f(LA, rad(-5.0 + 45.0 * lax), 0.0, rad(-20.0 * laz), af)
        .head_pitch_add(40.0 * hy)
        .head_yaw_add(30.0 * hy);
}

/// 左右翻滚、躲闪时身体：侧着翻一圈。
#[allow(clippy::too_many_arguments)]
fn side_rot(r: &mut Rot, left: bool, ty: f32, yaw_f: f32, yaw0: f32, pitch: f32, body_yaw: f32) {
    let s = if left { 1.0 } else { -1.0 };
    r.center().ty(ty).yaw(s * (25.0 * yaw_f - yaw0)).pitch(pitch).yaw(s * 360.0 * body_yaw).end();
}

/// animatePost（原版 setupAnim 之后）。
pub fn anim_post(p: &Player, a: &Animator, t: &mut Tf) {
    let pk = pk(p);
    let tick = a.tick as f32 + t.pt;
    match a.kind {
        Anim::BackwardWallJump => {
            let phase = tick / 12.0;
            let f = if phase < 0.3 {
                sin_io(phase * 3.33)
            } else if phase > 0.7 {
                1.0 - sin_io((phase - 0.7) * 3.33)
            } else {
                1.0
            };
            back_flip(t, phase, f);
        }
        Anim::CatLeap => {
            let phase = ((pk.doing_tick(A::CatLeap) as f32 + t.pt) / 20.0).min(1.0);
            let f = if phase > 0.2 { 1.0 - cubic_io((phase - 0.2) * 1.25) } else { (1.0 - 25.0 * (phase as f64 - 0.2) * (phase as f64 - 0.2)) as f32 };
            let af = 1.0 - phase * phase * phase * phase;
            let (arm_y, arm_z) = (1.2 * f * af, 0.8 * f * af);
            let leg_z = ease(phase).sq_out(0.0, 0.1, 0.0, -1.2).sin(0.1, 0.25, -1.2, 0.6).sin(0.25, 1.0, 0.6, 0.0).get();
            t.tr(LA, 0.0, -arm_y, -arm_z)
                .tr(RA, 0.0, -arm_y, -arm_z)
                .tr(LL, 0.0, 0.0, -leg_z)
                .tr(RL, 0.0, 0.0, leg_z)
                .rot_f(LA, -rad(lerp(-25.0, 170.0, f)), 0.0, -rad(lerp(24.0, -4.0, f)), af)
                .rot_f(RA, -rad(lerp(-25.0, 170.0, f)), 0.0, rad(lerp(24.0, -4.0, f)), af)
                .natural()
                .rot_f(LL, rad(-15.0 + ease(phase).sq_out(0.0, 0.1, -5.0, 65.0).sin(0.1, 0.25, 65.0, -40.0).sin(0.25, 0.65, -40.0, 20.0).sin(0.65, 1.0, 20.0, 0.0).get()), 0.0, 0.0, af)
                .rot_f(RL, rad(-15.0 + ease(phase).sq_out(0.0, 0.1, 10.0, -40.0).sin(0.1, 0.25, -40.0, 65.0).sin(0.25, 0.65, 65.0, -15.0).sin(0.65, 1.0, -15.0, 0.0).get()), 0.0, 0.0, af);
        }
        Anim::ClimbUp => {
            let phase = tick / 10.0;
            let arm = if phase <= 0.3 { lerp(0.0, -170.0, 11.1 * (phase - 0.3) * (phase - 0.3)) } else { 0.0 };
            let body = climb_body(phase);
            t.rot(RA, rad(arm), 0.0, 0.0).rot(LA, rad(arm), 0.0, 0.0).add(LL, rad(body * -50.0), 0.0, 0.0).add(RL, rad(body * -50.0), 0.0, 0.0).natural();
        }
        Anim::ClingToCliff => match pk.cling_facing {
            Some(Facing::ToWall) => {
                let z = (10.0 + 20.0 * ((24.0 * pk.cling_arm) as f64).sin()) as f32;
                t.rot(LA, rad(-155.0), 0.0, rad(z)).rot(RA, rad(-155.0), 0.0, -rad(z)).natural().rot(RL, 0.0, 0.0, 0.0).rot(LL, 0.0, 0.0, 0.0).legs_little();
            }
            // 腿的 6 / −6 原版就是直接当弧度用的（照抄）
            Some(Facing::RightAgainstWall) => {
                t.head_pitch_add(-10.0).rot(RA, 0.0, 0.0, rad(20.0)).natural().rot(LA, 0.0, 0.0, rad(-100.0)).rot(LL, 6.0, 0.0, rad(-15.0)).rot(RL, -6.0, 0.0, rad(-25.0));
            }
            Some(Facing::LeftAgainstWall) => {
                t.head_pitch_add(-10.0).rot(LA, 0.0, 0.0, rad(-20.0)).natural().rot(RA, 0.0, 0.0, rad(100.0)).rot(LL, -6.0, 0.0, rad(25.0)).rot(RL, 6.0, 0.0, rad(15.0));
            }
            None => {}
        },
        Anim::Crawl => {
            let f = (t.limb / 10.0 * PI).sin();
            let mut lz = (t.limb / 10.0 * PI).cos();
            let mut rz = -lz;
            if lz < 0.0 {
                lz /= 5.0;
            }
            if rz < 0.0 {
                rz /= 5.0;
            }
            t.tr(LL, 0.0, -0.1 + 0.8 * f, -0.6 + 0.6 * f)
                .tr(RL, 0.0, -0.1 - 0.8 * f, -0.6 - 0.6 * f)
                .rot(LA, rad(-15.0 + 45.0 * lz), 0.0, rad(-130.0 - 30.0 * f))
                .rot(RA, rad(-15.0 + 45.0 * rz), 0.0, rad(130.0 - 30.0 * f))
                .rot(LL, rad(-11.0 + 7.0 * f), 0.0, rad(-5.0 + 5.0 * f))
                .rot(RL, rad(-11.0 - 7.0 * f), 0.0, rad(5.0 + 5.0 * f));
        }
        Anim::Dive(h) => dive_post(p, &h, a.tick, t),
        Anim::DiveIntoWater { .. } => {
            let phase = tick / 9.0;
            if phase <= 1.0 {
                let af = ease(phase).sin(0.0, 0.1, 0.0, 1.0).lin(0.1, 0.7, 1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                let hp = ease(phase).sq_out(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                let lp = ease(phase).sq_out(0.0, 0.65, 0.0, 1.0).sin(0.65, 1.0, 1.0, 0.0).get();
                let ar = ease(phase).sq_out(0.0, 1.0, 1.0, 0.0).get();
                t.rot_f(LA, 0.0, 0.0, rad(-170.0 * ar), af)
                    .rot_f(RA, 0.0, 0.0, rad(170.0 * ar), af)
                    .rot_f(LL, rad(-75.0 * lp), 0.0, 0.0, af)
                    .rot_f(RL, rad(20.0 - 95.0 * lp), 0.0, 0.0, af)
                    .legs_little()
                    .natural()
                    // 原版把弧度当度数传进去（照抄）
                    .head_pitch_add(rad(30.0 * hp));
            }
        }
        Anim::Dodge(dir) => {
            let phase = tick / 11.0;
            if phase > 1.0 {
                return;
            }
            let af = ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).lin(0.25, 0.75, 1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
            match dir {
                Dir4::Right => {
                    let lax = ease(phase).sin(0.0, 0.4, 0.0, 1.0).lin(0.4, 0.7, 1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                    let rax = ease(phase).sin(0.0, 0.3, 0.0, -0.8).sin(0.3, 0.6, -0.8, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
                    let raz = ease(phase).lin(0.0, 0.3, 0.0, 0.0).sin(0.4, 0.7, 0.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                    let laz = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                    let rlx = ease(phase).sin(0.0, 0.35, 0.0, 1.0).lin(0.35, 0.65, 1.0, 1.0).sin(0.65, 1.0, 1.0, 0.0).get();
                    let rlz = ease(phase).lin(0.0, 0.35, 0.0, -0.9).sin(0.35, 0.75, -0.9, 1.0).sin(0.75, 1.0, 1.0, 0.0).get();
                    let llx = ease(phase).lin(0.0, 0.2, 0.0, 0.0).sin(0.2, 0.6, 0.0, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
                    let llz = ease(phase).lin(0.0, 0.3, 0.0, -0.5).sin(0.3, 0.6, -0.5, 0.8).sin(0.6, 1.0, 0.8, 0.0).get();
                    let hy = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                    t.rot_f(RL, rad(-85.0 * rlx), 0.0, rad(30.0 * rlz), af)
                        .rot_f(LL, rad(-85.0 * llx + 15.0), 0.0, rad(30.0 * llz), af)
                        .rot_f(RA, rad(-5.0 + 45.0 * rax), 0.0, rad(-20.0 * raz), af)
                        .rot_f(LA, rad(-60.0 * lax), 0.0, rad(40.0 * laz), af)
                        .head_pitch_add(40.0 * hy)
                        .head_yaw_add(-30.0 * hy);
                }
                Dir4::Left => side_left(t, phase, af),
                Dir4::Front => {
                    let rlx = ease(phase).sin(0.0, 0.2, 0.0, -0.3).sin(0.2, 0.4, -0.3, 1.0).sin(0.4, 0.85, 1.0, -0.3).sin(0.85, 1.0, -0.3, 0.0).get();
                    let llx = ease(phase).sin(0.0, 0.1, 0.0, -0.3).sin(0.1, 0.3, -0.3, 1.0).sin(0.3, 0.75, 1.0, -0.3).sin(0.75, 1.0, -0.3, 0.0).get();
                    let ax = ease(phase).sq_out(0.0, 0.2, -0.1, 1.0).sin(0.0, 1.0, 1.0, 0.0).get();
                    let hp = ease(phase).sin(0.0, 0.1, 0.0, -0.2).sin(0.1, 0.25, -0.2, 1.0).sin(0.25, 1.0, 1.0, 0.0).get();
                    let az = ease(phase).sin(0.0, 0.4, 0.0, 1.0).sin(0.4, 1.0, 1.0, 0.0).get();
                    t.tr(LA, -0.8 * az, 0.0, 0.0)
                        .tr(RA, 0.8 * az, 0.0, 0.0)
                        .rot_f(RL, rad(rlx * -70.0), 0.0, 0.0, af)
                        .rot_f(LL, rad(llx * -70.0), 0.0, 0.0, af)
                        .rot_f(RA, rad(-170.0 * ax), 0.0, rad(15.0 * az), af)
                        .rot_f(LA, rad(-170.0 * ax), 0.0, rad(-15.0 * az), af)
                        .head_pitch_add(40.0 * hp);
                }
                Dir4::Back => {
                    let llx = ease(phase).sin(0.0, 0.2, 0.0, -0.3).sin(0.2, 0.4, -0.3, 1.0).sin(0.4, 0.85, 1.0, -0.3).sin(0.85, 1.0, -0.3, 0.0).get();
                    let rlx = ease(phase).sin(0.0, 0.1, 0.0, -0.3).sin(0.1, 0.4, -0.3, 1.0).sin(0.4, 0.8, 1.0, -0.3).sin(0.8, 1.0, -0.3, 0.0).get();
                    let ax = ease(phase).sin(0.0, 0.1, 0.0, -0.2).sin(0.1, 0.4, -0.2, 1.0).sin(0.4, 1.0, 1.0, 0.0).get();
                    let hp = ease(phase).sin(0.0, 0.1, 0.0, -0.2).sin(0.1, 0.35, -0.2, 1.0).sin(0.35, 1.0, 1.0, 0.0).get();
                    let az = ease(phase).sin(0.0, 0.4, 0.0, 1.0).sin(0.4, 1.0, 1.0, 0.0).get();
                    t.rot_f(RL, rad(rlx * 70.0), 0.0, 0.0, af)
                        .rot_f(LL, rad(llx * 70.0), 0.0, 0.0, af)
                        .rot_f(RA, rad(-180.0 * ax), 0.0, rad(10.0 * az), af)
                        .rot_f(LA, rad(-180.0 * ax), 0.0, rad(-10.0 * az), af)
                        .head_pitch_add(-40.0 * hp);
                }
            }
        }
        Anim::FastRun => {
            let phase = (tick / 10.0).min(1.0);
            let bf = ease(phase).sq_out(0.0, 1.0, 0.0, 1.0).get();
            let limb = t.limb as f64;
            let rx = (limb * 0.6662 + std::f64::consts::PI).cos();
            let lx = (limb * 0.6662).cos();
            let (left_ok, right_ok) = (true, !t.attack);
            if left_ok {
                t.tr(LA, -lx.abs() as f32, bf * 0.8, (lx * 2.0) as f32);
            }
            if right_ok {
                t.tr(RA, rx.abs() as f32, bf * 0.8, (rx * 2.0) as f32);
            }
            let (rlx, llx) = (t.m[RL].x_rot as f64, t.m[LL].x_rot as f64);
            t.tr(RL, 0.0, (rlx / (std::f64::consts::PI / 2.0)).min(0.0) as f32, (rlx / (std::f64::consts::PI / 3.0)) as f32)
                .tr(LL, 0.0, (llx / (std::f64::consts::PI / 2.0)).min(0.0) as f32, (llx / (std::f64::consts::PI / 3.0)) as f32);
            let body_yaw = (10.0 * (limb * 0.6662).cos()) as f32;
            let amt = t.limb_amt as f64;
            if left_ok {
                let z = (bf * -15.0) as f64 + (0.65 + (limb * 1.3324).cos()) / 2.0 * (limb * 1.3324).sin() * -30.0;
                t.rot(LA, ((-25.0 * bf).to_radians() as f64 + 1.2 * lx * amt) as f32, 0.0, z.to_radians() as f32);
            }
            if right_ok {
                let a = limb * 1.3324 + std::f64::consts::PI;
                let z = (bf * 15.0) as f64 + (0.65 + a.cos()) / 2.0 * a.sin() * 30.0;
                t.rot(RA, ((-25.0 * bf).to_radians() as f64 + 1.2 * rx * amt) as f32, 0.0, z.to_radians() as f32);
            }
            t.head_pitch_add(bf * -30.0 - 5.0 * (PI * tick / 10.0).sin())
                .head_yaw_add(body_yaw)
                .add(RL, rad(-15.0 * bf), rad(body_yaw), 0.0)
                .add(LL, rad(-15.0 * bf), rad(body_yaw), 0.0);
        }
        Anim::FastSwim => {
            let af = (tick / 10.0).min(1.0);
            let s = (PI * tick / 15.0).sin();
            let arm = (std::f64::consts::PI * tick as f64 / 15.0).cos();
            let (left_ok, right_ok) = (true, !t.attack);
            let mut lxa = 45.0 * arm;
            let mut rxa = -lxa;
            if rxa < 0.0 {
                rxa = -3.0 * (-rxa).sqrt();
            }
            if lxa < 0.0 {
                lxa = -3.0 * (-lxa).sqrt();
            }
            if right_ok {
                t.tr(RA, (2.4 * s).max(0.0), (1.2 * s).max(0.0), -1.2 * s);
            }
            if left_ok {
                t.tr(LA, -(-2.4 * s).max(0.0), (-1.2 * s).max(0.0), 1.2 * s);
            }
            t.tr(HEAD, 0.0, 0.0, 0.5 * af)
                .head_yaw_add(-5.0 * s)
                .rot(RA, ((-190.0 + rxa) as f32).to_radians(), 0.0, rad(-40.0 + 50.0 * s))
                .rot(LA, ((-190.0 + lxa) as f32).to_radians(), 0.0, rad(40.0 + 50.0 * s));
            let c = (PI * tick / 9.0).cos();
            if right_ok {
                t.rot_f(RL, rad(-40.0 * c), 0.0, 0.0, af);
            }
            if left_ok {
                t.rot_f(LL, rad(40.0 * c), 0.0, 0.0, af);
            }
        }
        Anim::Flipping { back } => {
            let phase = tick / 12.0;
            if back {
                back_flip(t, phase, 1.0);
            } else {
                let x = if phase < 0.1 {
                    1.0 - 100.0 * (phase - 0.1) * (phase - 0.1)
                } else if phase < 0.6 {
                    1.0 - 0.8 * cubic_io((phase - 0.1) * 2.0)
                } else {
                    -0.5 * phase + 0.5
                };
                let arm_x = -180.0 * x + 25.0;
                let az = lerp(if phase > 0.75 { 0.0 } else { 14.0 }, 28.0, arm_z(phase));
                let lf = 1.0 - 4.0 * (phase - 0.5) * (phase - 0.5);
                let leg = lerp(0.0, -50.0, lf);
                t.head_pitch_add(lerp(0.0, 45.0, lf))
                    .rot(RA, rad(arm_x), 0.0, rad(az))
                    .rot(LA, rad(arm_x), 0.0, -rad(az))
                    .natural()
                    .rot(RL, rad(leg - 15.0), 0.0, 0.0)
                    .rot(LL, rad(leg + 15.0), 0.0, 0.0)
                    .legs_little();
            }
        }
        Anim::Hang => {
            if pk.hang_axis.is_some() {
                t.tr(RA, 0.3, -2.0, 0.0).tr(LA, -0.3, -2.0, 0.0);
                let sw = ((24.0 * pk.hang_arm) as f64).sin();
                if pk.hang_ortho {
                    let z = (10.0 + 20.0 * sw).to_radians() as f32;
                    t.rot(RA, PI, 0.0, -z).rot(LA, PI, 0.0, z);
                } else {
                    let x = (180.0 + 25.0 * sw).to_radians() as f32;
                    t.rot(RA, x, 0.0, rad(15.0)).rot(LA, -x, 0.0, -rad(15.0));
                }
                t.rot(RL, 0.0, 0.0, 0.0).rot(LL, 0.0, 0.0, 0.0).legs_little();
            }
        }
        Anim::HideInBlock { stand, diving } => {
            let phase = (tick / if diving { 2.0 } else { 5.0 }).min(1.0);
            let f = ease(phase).sin(0.0, 1.0, 0.0, 1.0).get();
            let hy = t.m[HEAD].y_rot;
            if stand {
                t.head_yaw_rad(hy.clamp(-PI / 4.0, PI / 4.0) / 1.4)
                    .rot_f(RA, 0.0, 0.0, rad(6.0), f)
                    .rot_f(LA, 0.0, 0.0, rad(-6.0), f)
                    .natural()
                    .rot(RL, 0.0, 0.0, 0.0)
                    .rot(LL, 0.0, 0.0, 0.0);
            } else {
                t.head_pitch(-40.0 * f)
                    .head_yaw_rad(hy.clamp(-PI / 5.0, PI / 5.0) / 2.0)
                    .rot_f(LA, rad(-15.0), 0.0, rad(-160.0), f)
                    .rot_f(RA, rad(-15.0), 0.0, rad(160.0), f)
                    .tr(LL, 0.0, -0.8 * f, -0.7 * f)
                    .tr(RL, 0.0, -0.8 * f, -0.7 * f)
                    .rot_f(LL, rad(-15.0), 0.0, rad(-10.0), f)
                    .rot_f(RL, rad(-15.0), 0.0, rad(10.0), f);
            }
        }
        Anim::HorizontalWallRun { right } => {
            let f = hwall_factor(tick);
            let angle = f * 15.0 * if right { -1.0 } else { 1.0 };
            let asp = t.limb * 0.6662;
            t.head_pitch_add(-15.0 * f).head_roll_add(angle);
            if right {
                t.add(LA, 0.0, 0.0, rad(-30.0))
                    .natural()
                    .rot(RA, rad(20.0 - 8.0 * asp.cos()), 0.0, rad(110.0))
                    .tr(RA, -1.0, 0.0, 0.8 - 0.5 * asp.cos())
                    .add_f(LA, rad(-10.0), 0.0, -rad(35.0 + 5.0 * asp.sin()), f)
                    .tr(LA, 0.0, 1.0, 0.0)
                    .add(RL, 0.0, 0.0, rad(17.0))
                    .add(LL, 0.0, 0.0, rad(25.0))
                    .head_yaw_add(-5.0 + 8.0 * asp.cos());
            } else {
                t.add(RA, 0.0, 0.0, rad(30.0))
                    .natural()
                    .rot(LA, rad(20.0 - 8.0 * asp.cos()), 0.0, rad(-110.0))
                    .tr(LA, 1.0, 0.0, 0.8 - 0.5 * asp.cos())
                    .add_f(RA, rad(-10.0), 0.0, rad(35.0 + 5.0 * asp.sin()), f)
                    .tr(RA, 0.0, 1.0, 0.0)
                    .add(RL, 0.0, 0.0, rad(-25.0))
                    .add(LL, 0.0, 0.0, rad(-17.0))
                    .head_yaw_add(5.0 - 8.0 * asp.cos());
            }
        }
        Anim::JumpFromBar => {
            let phase = tick / 8.0;
            let f = if phase < 0.333 {
                0.5 + 0.5 * sin_io(phase * 3.0)
            } else if phase < 0.666 {
                1.0 - sin_io((phase - 0.333) * 3.0)
            } else {
                0.5 * sin_io((phase - 0.666) * 3.0)
            };
            let arm = (phase - 1.0) * (phase - 1.0);
            let ay = 1.0 - 4.0 * (phase - 0.5) * (phase - 0.5);
            let af = 1.0 - phase * phase * phase;
            t.head_pitch(ay * 40.0)
                .rot_f(RA, rad(180.0 * arm), rad(-45.0 * ay), 0.0, af)
                .rot_f(LA, rad(180.0 * arm), rad(45.0 * ay), 0.0, af)
                .rot_f(RL, rad(30.0 - 60.0 * f), 0.0, 0.0, af)
                .rot_f(LL, rad(30.0 - 60.0 * f), 0.0, 0.0, af)
                .legs_little();
        }
        Anim::KongVault { yrd, yrd_o } => {
            let phase = tick / 11.0;
            let arm = if phase < 0.2 { 1.0 - 25.0 * (phase - 0.2) * (phase - 0.2) } else { 1.0 - sin_io((phase - 0.2) * 1.25) };
            let f = kong_factor(phase);
            let af = ease(phase).sin(0.0, 0.15, 0.0, 1.0).lin(0.15, 0.85, 1.0, 1.0).sin(0.85, 1.0, 1.0, 0.0).get();
            let diff = lerp(yrd_o, yrd, t.pt);
            t.tr(LL, 0.0, -0.7 * f, -0.9 * f)
                .tr(RL, 0.0, -0.7 * f, -0.9 * f)
                .head_pitch_add(-40.0 * arm)
                .rot_f(RA, rad(30.0 - 195.0 * arm), 0.0, rad(30.0 - 30.0 * arm), af)
                .rot_f(LA, rad(25.0 - 195.0 * arm), 0.0, rad(-30.0 + 30.0 * arm), af)
                .rot_f(RL, rad(ease(phase).sq_out(0.0, 0.1, 5.0, -5.0).sin(0.1, 0.47, -5.0, 25.0).sin(0.47, 0.9, 25.0, -25.0).sin(0.9, 1.0, -25.0, 0.0).get()), 0.0, diff - rad(5.0 * f), af)
                .rot_f(LL, rad(ease(phase).sin(0.0, 0.33, -20.0, 20.0).sin(0.33, 0.79, 20.0, -45.0).sin(0.79, 1.0, -45.0, 0.0).get()), 0.0, diff + rad(5.0 * f), af)
                .legs_little();
        }
        Anim::Roll(dir) => {
            let phase = tick / ROLL_TICKS;
            if phase > 1.0 {
                return;
            }
            match dir {
                Dir4::Front | Dir4::Back => {
                    let f = 1.0 - 4.0 * (0.5 - phase) * (0.5 - phase);
                    let af = ease(phase).sq_out(0.0, 0.1, 0.0, 1.0).lin(0.0, 0.8, 1.0, 1.0).sin(0.8, 1.0, 1.0, 0.0).get();
                    t.add_f(LL, rad(-70.0 * f), 0.0, 0.0, af).add_f(RL, rad(-70.0 * f), 0.0, 0.0, af).add_f(RA, rad(-80.0 * f), 0.0, 0.0, af).add_f(LA, rad(-80.0 * f), 0.0, 0.0, af);
                }
                _ => {
                    let af = ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).lin(0.25, 0.75, 1.0, 1.0).sq_in(0.75, 1.0, 1.0, 0.0).get();
                    if dir == Dir4::Left {
                        side_left(t, phase, af);
                    } else {
                        let lax = ease(phase).sin(0.0, 0.4, 0.0, 1.0).lin(0.4, 0.7, 1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                        let rax = ease(phase).sin(0.0, 0.3, 0.0, -0.8).sin(0.3, 0.6, -0.8, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
                        let raz = ease(phase).lin(0.0, 0.3, 0.0, 0.0).sin(0.4, 0.7, 0.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                        let laz = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                        let rlx = ease(phase).sin(0.0, 0.35, 0.0, 1.0).lin(0.35, 0.65, 1.0, 1.0).sin(0.65, 1.0, 1.0, 0.0).get();
                        let rlz = ease(phase).lin(0.0, 0.5, 0.0, 0.2).sin(0.5, 0.75, 0.2, 1.0).sin(0.75, 1.0, 1.0, 0.0).get();
                        let llx = ease(phase).lin(0.0, 0.2, 0.0, 0.0).sin(0.2, 0.6, 0.0, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
                        let llz = ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 0.75, 1.0, 0.2).lin(0.75, 1.0, 0.2, 0.0).get();
                        let hy = ease(phase).sin(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                        t.rot_f(RL, rad(-85.0 * rlx), 0.0, rad(30.0 * rlz), af)
                            .rot_f(LL, rad(-85.0 * llx + 15.0), 0.0, rad(-35.0 * llz), af)
                            .rot_f(RA, rad(-5.0 + 45.0 * rax), 0.0, rad(-20.0 * raz), af)
                            .rot_f(LA, rad(-60.0 * lax), 0.0, rad(40.0 * laz), af)
                            .head_pitch_add(40.0 * hy)
                            .head_yaw_add(-30.0 * hy);
                    }
                }
            }
        }
        Anim::Sliding => {
            let af = slide_factor(p, a, t.pt);
            t.tr(LL, 0.0, -1.2 * af, -2.0 * af)
                .tr(RA, 0.0, 1.2 * af, 1.2 * af)
                .tr(HEAD, 0.0, 0.0, -af)
                .head_pitch(50.0 * af)
                .head_yaw_add(50.0 * af)
                .head_roll_add(-10.0 * af)
                .rot_f(RA, rad(50.0), rad(-40.0), 0.0, af)
                .rot_f(LA, rad(20.0), 0.0, rad(-100.0), af)
                .rot_f(RL, rad(-30.0), rad(40.0), 0.0, af)
                .rot_f(LL, rad(40.0), rad(-30.0), rad(15.0), af)
                .legs_little()
                .natural();
        }
        Anim::SpeedVault { right } => {
            let phase = tick / 11.0;
            let af = ease(phase).sin(0.0, 0.25, 0.0, 1.0).lin(0.25, 0.75, 1.0, 1.0).sin(0.75, 1.0, 1.0, 0.0).get();
            let fx = ease(phase).sq_out(0.0, 0.65, 1.0, -1.0).sin(0.65, 1.0, -1.0, 0.0).get();
            let fz = ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 0.65, 1.0, -0.3).sin(0.65, 1.0, -0.3, 0.0).get();
            let f = kong_factor(phase);
            if right {
                t.rot(LA, rad(lerp(-45.0, 45.0, phase)), 0.0, -rad(f * 70.0))
                    .rot_f(RA, rad(20.0 + fx * 50.0), 0.0, rad(fz * 40.0), af)
                    .add(RL, 0.0, 0.0, rad(f * 30.0))
                    .add(LL, 0.0, 0.0, rad(f * 20.0))
                    .head_roll_add(f * -15.0);
            } else {
                t.rot(RA, rad(lerp(-45.0, 45.0, phase)), 0.0, rad(f * 70.0))
                    .rot_f(LA, rad(20.0 + fx * 50.0), 0.0, rad(fz * -40.0), af)
                    .add(RL, 0.0, 0.0, rad(f * -20.0))
                    .add(LL, 0.0, 0.0, rad(f * -30.0))
                    .head_roll_add(f * 35.0);
            }
        }
        Anim::Tap => {
            let phase = (tick / TAP_TICKS).min(1.0);
            let f = tap_factor(phase);
            let af = ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).lin(0.25, 0.75, 1.0, 1.0).sq_in(0.75, 1.0, 1.0, 0.0).get();
            t.tr(RL, 0.0, -2.0 * f, f)
                .tr(LL, 0.0, -5.0 * f, -1.5 * f)
                .tr(RA, 0.0, 4.0 * f, 0.0)
                .rot_f(LL, rad(-30.0 * f), 0.0, 0.0, af)
                .rot_f(RL, rad(-15.0 * f), 0.0, 0.0, af)
                .rot_f(RA, rad(20.0 * f), 0.0, rad(13.0 * f), af)
                .rot_f(LA, rad(-80.0 * f), 0.0, 0.0, af)
                .head_pitch_add(-40.0 * f)
                .natural();
        }
        Anim::VerticalWallRun => {
            let phase = tick / 10.0;
            if phase > 1.0 {
                return;
            }
            let af = ease(phase).lin(0.0, 0.75, 1.0, 1.0).sq_in(0.75, 1.0, 1.0, 0.0).get();
            let rlx = ease(phase).sq_out(0.0, 0.25, 0.0, -1.0).sin(0.25, 0.55, -1.0, 1.0).sin(0.55, 1.0, 1.0, 0.0).get();
            let llx = ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).sin(0.25, 0.55, 1.0, -1.0).sin(0.55, 1.0, -1.0, 0.0).get();
            let rax = ease(phase).sq_out(0.0, 0.55, 0.0, 1.0).sin(0.55, 1.0, 1.0, 0.0).get();
            let raz = ease(phase).sin(0.0, 0.3, 0.0, 1.0).sin(0.3, 0.6, 1.0, 0.1).lin(0.6, 1.0, 0.1, 0.0).get();
            let lax = ease(phase).sin(0.0, 0.65, 1.0, -0.3).sin(0.65, 1.0, -0.3, 0.0).get();
            let laz = ease(phase).lin(0.0, 0.25, 0.0, 0.0).sin(0.25, 0.6, 0.0, 1.0).sin(0.6, 1.0, 1.0, 0.0).get();
            let hf = ease(phase).sin(0.0, 0.3, 0.0, 1.0).sin(0.3, 1.0, 1.0, 0.0).get();
            let rf = vwall_roll(phase);
            t.head_pitch_add(15.0 * hf)
                .head_roll_add(-15.0 * rf / 2.0)
                .rot_f(RL, rad(-45.0 + 50.0 * rlx), 0.0, (-14.25 * rf as f64).to_radians() as f32, af)
                .rot_f(LL, rad(-40.0 + 55.0 * llx), 0.0, (-18.0 * rf as f64).to_radians() as f32, af)
                .rot_f(RA, rad(-180.0 * rax), 0.0, rad(-15.0 * rf - 20.0 * raz), af)
                .rot_f(LA, rad(-180.0 * lax), 0.0, rad(laz * -30.0), af);
        }
        Anim::WallJump { right } => {
            let phase = tick / 11.0;
            let f = walljump_factor(phase);
            let fade = (1.0 - ((2.0 * phase - 1.0) as f64).powi(8)) as f32;
            let ly = -1.1 * ease(phase).sq_out(0.0, 0.15, -1.0, 1.0).sin(0.15, 1.0, 1.0, 0.0).get();
            let lz = 3.2 * ease(phase).sq_out(0.0, 0.15, -0.9, 1.0).sin(0.15, 1.0, 1.0, 0.0).get();
            if right {
                t.tr(RL, 0.0, ly, lz)
                    .tr(LL, -1.1 * f, 0.0, -2.3 * f)
                    .tr(RA, f, -1.9 * f, -2.5 * f)
                    .tr(LA, f, f, 1.9 * f)
                    .rot_f(RL, rad(75.0 * f), 0.0, 0.0, fade)
                    .rot_f(LL, rad(-70.0 * f), 0.0, 0.0, fade)
                    .rot_f(RA, rad(f * -120.0), 0.0, rad(-35.0 * f), fade)
                    .rot_f(LA, rad(f * 55.0), 0.0, rad(-35.0 * f), fade)
                    .natural();
            } else {
                t.tr(LL, 0.0, ly, lz)
                    .tr(RL, 1.1 * f, 0.0, -2.3 * f)
                    .tr(LA, -f, -1.9 * f, -2.5 * f)
                    .tr(RA, -f, f, 1.9 * f)
                    .rot_f(RL, rad(-70.0 * f), 0.0, 0.0, fade)
                    .rot_f(LL, rad(75.0 * f), 0.0, 0.0, fade)
                    .rot_f(RA, rad(f * 55.0), 0.0, rad(35.0 * f), fade)
                    .rot_f(LA, rad(f * -120.0), 0.0, rad(35.0 * f), fade)
                    .natural();
            }
        }
        Anim::WallSlide => {
            if let Some(w) = pk.ws_wall {
                let b = from_yaw(p.y_body_rot);
                let v = nrm(DVec3::new(b.x, 0.0, b.z));
                let d = nrm(DVec3::new(v.x * w.x + v.z * w.z, 0.0, -v.x * w.z + v.z * w.x));
                let y = -((yaw_deg(d) as f64 + 90.0).to_radians()) as f32;
                t.rot(if d.z < 0.0 { RA } else { LA }, rad(-160.0), y, 0.0);
            }
        }
        Anim::ChargeJump | Anim::JumpCharging => {}
    }
}

fn climb_body(phase: f32) -> f32 {
    if phase <= 0.3 { 1.0 - 11.1 * (phase - 0.3) * (phase - 0.3) } else { 1.0 - sin_io((phase - 0.3) * 1.45) }
}

fn hwall_factor(tick: f32) -> f32 {
    if tick < 5.0 {
        let q = (5.0 - tick) / 5.0;
        1.0 - q * q
    } else {
        1.0
    }
}

/// KongVault / SpeedVault 的 getFactor（phase = tick / 11）。
fn kong_factor(phase: f32) -> f32 {
    if phase < 0.5 { sin_io(phase * 2.0) } else { sin_io(2.0 - phase * 2.0) }
}

fn tap_factor(phase: f32) -> f32 {
    ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).sin(0.25, 1.0, 1.0, 0.0).get()
}

fn vwall_roll(phase: f32) -> f32 {
    ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).lin(0.4, 0.75, 1.0, 1.0).sin(0.75, 1.0, 1.0, 0.0).get()
}

fn walljump_factor(phase: f32) -> f32 {
    ease(phase).sq_out(0.0, 0.3, 0.0, 1.0).lin(0.3, 0.5, 1.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get()
}

/// SlidingAnimator.getAnimFactor。
fn slide_factor(p: &Player, a: &Animator, pt: f32) -> f32 {
    let doing = pk(p).doing(A::Slide);
    let tick = if doing { a.tick } else { pk(p).not_doing_tick(A::Slide) };
    let mut f = ((tick as f32 + pt) / 5.0).min(1.0);
    if !doing {
        f = 1.0 - f;
    }
    ease(f).sin(0.0, 1.0, 0.0, 1.0).get()
}

fn sky_counts(c: i32, o: i32, pt: f32) -> f32 {
    if c == 0 { 0.0 } else { (lerp(o as f32, c as f32, pt) / 8.0).clamp(-1.0, 1.0) }
}

fn sky_fwd(s: &SkyDive, pt: f32) -> f32 {
    let p = sky_counts(s.fwd, s.fwd_o, pt);
    if p > 0.0 {
        cubic_io(p)
    } else if p < 0.0 {
        -cubic_io(-p)
    } else {
        0.0
    }
}

fn sky_right(s: &SkyDive, pt: f32) -> f32 {
    let p = sky_counts(s.right, s.right_o, pt);
    if p > 0.0 {
        1.0 - (1.0 - p) * (1.0 - p)
    } else if p < 0.0 {
        let p = -p;
        -1.0 + (1.0 - p) * (1.0 - p)
    } else {
        0.0
    }
}

fn sky_pitch(s: &SkyDive, pt: f32) -> f32 {
    let base = if s.tick >= 6 { 90.0 } else { lerp(s.start_pitch, 90.0, (s.tick as f32 + pt) / 6.0) };
    base + 24.0 * sky_fwd(s, pt)
}

fn trans_factor(h: &DiveHost, pt: f32) -> f32 {
    if h.trans { (h.trans_tick as f32 + pt) / 6.0 } else { 1.0 }
}

/// DiveAnimationHostAnimator.animatePost。
fn dive_post(p: &Player, h: &DiveHost, tick: i32, t: &mut Tf) {
    let dive = |t: &mut Tf, f: f32| {
        let bf = dive_factor(dive_ys(p, t.pt), h.init_y);
        let old = DIVE_OLD.with(|c| c.replace(bf));
        t.head_pitch(-50.0 * bf)
            .rot_f(RA, 0.0, 0.0, rad(195.0 * bf), f)
            .rot_f(LA, 0.0, 0.0, rad(-195.0 * bf), f)
            .rot_f(RL, rad(-180.0 * (bf - old)), 0.0, 0.0, f)
            .rot_f(LL, rad(-180.0 * (bf - old)), 0.0, 0.0, f);
    };
    let sky = |t: &mut Tf, s: &SkyDive, f: f32| {
        let (ff, rf) = (sky_fwd(s, t.pt), sky_right(s, t.pt));
        t.head_pitch(-20.0)
            .rot_f(RA, rad(20.0 - 10.0 * rf), 0.0, rad(70.0 - 30.0 * ff), f)
            .rot_f(LA, rad(20.0 + 10.0 * rf), 0.0, rad(-(70.0 - 30.0 * ff)), f)
            .rot_f(RL, rad(20.0 - 10.0 * rf), 0.0, rad(25.0 - 10.0 * ff), f)
            .rot_f(LL, rad(20.0 + 10.0 * rf), 0.0, rad(-(25.0 - 10.0 * ff)), f)
            .dynamic(RA, LA, 0.06)
            .dynamic(RL, LL, 0.06);
    };
    if h.in_air && tick < 10 {
        let phase = (tick as f32 + t.pt) / 10.0;
        dive(t, ease(phase).sq_out(0.0, 1.0, 0.0, 1.0).get());
        let leg = -45.0 * rad(ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 1.0, 1.0, 0.0).get());
        t.add(LL, leg, 0.0, 0.0).add(RL, leg, 0.0, 0.0);
    } else if let (true, Some(s)) = (pk(p).doing(A::SkyDive), &h.sky) {
        let f = trans_factor(h, t.pt);
        if h.trans {
            dive(t, 1.0);
        }
        sky(t, s, f);
    } else if let (true, Some(s)) = (h.trans, &h.sky) {
        let f = trans_factor(h, t.pt);
        sky(t, s, 1.0);
        dive(t, f);
    } else {
        dive(t, 1.0);
    }
}

/// rotatePre：返回 true = 不用原版 setupRotations（身体朝向也由这里转）。
pub fn rot_pre(p: &Player, a: &Animator, r: &mut Rot) -> bool {
    let tick = a.tick as f32 + r.pt;
    match a.kind {
        Anim::ChargeJump => {
            let ap = (tick / 10.0).min(1.0);
            let af = ease(ap).lin(0.0, 8.0, 1.0, 1.0).sin(0.8, 1.0, 1.0, 0.0).get();
            let y = r.y_rot;
            r.yaw(180.0 + y)
                .tr(0.0, 0.0, 0.3 * af * ease(ap).lin(0.0, 1.0, 1.0, 0.0).get())
                .pitch(25.0 * af * ease(ap).sq_out(0.0, 0.45, 1.0, -0.2).lin(0.45, 0.55, -0.2, -0.2).sq_in(0.55, 1.0, -0.2, 0.0).get());
            true
        }
        Anim::JumpCharging => {
            let af = charging_factor(p, r.pt);
            let y = r.y_rot;
            r.yaw(180.0 + y).tr(0.0, 0.0, 0.3 * af).pitch(25.0 * af);
            true
        }
        Anim::HideInBlock { stand, diving } => {
            let Some(look) = pk(p).hide_look else { return false };
            let f = ease((tick / 5.0).min(1.0)).sin(0.0, 1.0, 0.0, 1.0).get();
            let yr = yaw_deg(look);
            if stand {
                let py = 180.0 + p.y_rot;
                let d = 180.0 + yr - py;
                let d = d - 360.0 * ((d + 180.0) / 360.0).floor();
                r.yaw(py + d * f);
            } else {
                r.yaw(180.0 + yr).pitch(if diving { 180.0 - 90.0 * f } else { 90.0 * f }).tr(0.0, -0.95 * f, 0.3 * f);
            }
            true
        }
        Anim::Sliding => {
            let Some(v) = pk(p).slide_vec else { return false };
            let af = slide_factor(p, a, r.pt);
            let yr = if pk(p).doing(A::Slide) { yaw_deg(v) } else { r.y_rot };
            r.yaw(180.0 + yr).pitch(-55.0 * af).tr(0.35 * af, 0.0, 0.0).yaw(-55.0 * af).tr(0.0, -0.7 * af, -0.3 * af);
            true
        }
        _ => false,
    }
}

/// rotatePost（原版 setupRotations 之后）。`limb` = 走路摆动的位置。
pub fn rot_post(p: &Player, a: &Animator, r: &mut Rot, limb: f32) {
    let pk = pk(p);
    let pt = r.pt;
    let tick = a.tick as f32 + pt;
    let bbh = bb_height(p);
    match a.kind {
        Anim::BackwardWallJump => {
            r.center().pitch(sin_io(tick / 12.0) * -360.0).end();
        }
        Anim::ClimbUp => {
            r.center().pitch(climb_body(tick / 10.0) * 50.0).end();
        }
        Anim::ClingToCliff => match pk.cling_facing {
            Some(Facing::RightAgainstWall) => r.center().roll(20.0).end(),
            Some(Facing::LeftAgainstWall) => r.center().roll(-20.0).end(),
            _ => {}
        },
        Anim::Dive(h) => {
            let dive = |r: &mut Rot, f: f32, base: f32| {
                let pa = 180.0 * dive_factor(dive_ys(p, r.pt), h.init_y);
                r.center().pitch(lerp(base, pa, f)).end();
            };
            if h.in_air && a.tick < 10 {
                dive(r, ease(tick / 10.0).sq_out(0.0, 1.0, 0.0, 1.0).get(), 0.0);
            } else if let (true, Some(s)) = (pk.doing(A::SkyDive), &h.sky) {
                let rf = sky_right(s, r.pt);
                r.center().pitch(sky_pitch(s, pt)).yaw(-24.0 * rf).end();
            } else if let (true, Some(s)) = (h.trans, &h.sky) {
                dive(r, trans_factor(&h, r.pt), sky_pitch(s, r.pt));
            } else {
                dive(r, 1.0, 0.0);
            }
        }
        Anim::DiveIntoWater { sky } => {
            let phase = tick / 9.0;
            if phase <= 1.0 {
                let pf = ease(phase).lin(0.0, 0.1, 0.0, 0.0).sq_out(0.1, 1.0, 0.0, 1.0).get();
                r.center().pitch(if sky { 90.0 + 270.0 * pf } else { 180.0 + 180.0 * pf }).end();
            }
        }
        Anim::Dodge(dir) => {
            let phase = tick / 11.0;
            if phase > 1.0 {
                return;
            }
            match dir {
                Dir4::Left | Dir4::Right => {
                    let bp = ease(phase).sq_out(0.0, 0.25, 0.0, 1.0).lin(0.25, 0.4, 1.0, 1.0).sin(0.4, 1.0, 1.0, 0.0).get();
                    let by = ease(phase).sq_in(0.0, 0.15, 0.0, 0.2).sq_out(0.15, 1.0, 0.2, 1.0).get();
                    let yf = ease(phase).sin(0.0, 0.15, 0.0, -1.0).sin(0.15, 0.8, -1.0, 1.0).sin(0.8, 1.0, 1.0, 0.0).get();
                    let yt = ease(phase).sq_out(0.0, 0.3, 0.0, 1.0).lin(0.3, 0.5, 1.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get();
                    side_rot(r, dir == Dir4::Left, -yt * bbh / 3.0, yf, 4.0, 105.0 * bp, by);
                }
                Dir4::Front => {
                    let bp = ease(phase).sq_out(0.0, 1.0, 0.0, 1.0).get();
                    let ty = ease(phase).sq_out(0.0, 0.4, 0.0, 1.0).sin(0.4, 1.0, 1.0, 0.0).get();
                    r.center().ty(-ty * bbh / 4.0).pitch(360.0 * bp).end();
                }
                Dir4::Back => {
                    let bp = ease(phase).lin(0.0, 0.4, 0.0, 0.4).sin(0.4, 1.0, 0.4, 1.0).get();
                    r.center().pitch(-360.0 * bp).end();
                }
            }
        }
        Anim::FastRun => {
            let phase = (tick / 10.0).min(1.0);
            let by = (-10.0 * (limb as f64 * 0.6662).cos()) as f32;
            let pitch = ease(phase).sq_out(0.0, 1.0, 0.0, 1.0).get() * 30.0 + 5.0 * (PI * tick / 10.0).sin();
            let y = 0.145 * (limb as f64 * 0.6662).cos().powi(2) as f32;
            r.ty(y);
            r.center().pitch(pitch).yaw(by).roll((30.0 * phase as f64 * look_side(p, pt).asin()) as f32).end();
        }
        Anim::FastSwim => {
            r.center().yaw((-15.0 * look_side(p, pt).asin() + 12.0 * (std::f64::consts::PI * tick as f64 / 15.0).sin()) as f32).end();
        }
        Anim::Flipping { back } => {
            let f = sin_io(tick / 12.0);
            r.center().pitch(if back { f * -360.0 } else { f * 360.0 }).end();
        }
        Anim::Hang => {
            let a = hang_angle(p, r.pt);
            r.top().pitch(a).end();
        }
        Anim::HorizontalWallRun { right } => {
            let f = hwall_factor(tick);
            let sign = if right { -1.0 } else { 1.0 };
            let y = 0.145 * (limb as f64 * 0.6662).cos().powi(2) as f32;
            r.ty(y).center().roll(f * 30.0 * sign).pitch(20.0 * f).yaw(sign * (-5.0 + 8.0 * (limb * 0.66662).cos())).end();
        }
        Anim::JumpFromBar => {
            let phase = tick / 8.0;
            r.center().pitch(-(1.0 - 4.0 * (phase - 0.5) * (phase - 0.5)) * 40.0).end();
        }
        Anim::KongVault { .. } => {
            let phase = tick / 11.0;
            let yf = ease(phase).sq_out(0.0, 0.5, 0.0, 1.0).sq_in(0.5, 1.0, 1.0, 0.0).get();
            r.center().ty(-yf * bbh / 5.0).pitch(kong_factor(phase) * 95.0).end();
        }
        Anim::Roll(dir) => {
            let phase = tick / ROLL_TICKS;
            if phase > 1.0 {
                return;
            }
            match dir {
                Dir4::Front | Dir4::Back => {
                    let f = 1.0 - (phase - 1.0) * (phase - 1.0);
                    let front = dir == Dir4::Front;
                    let ty = if front {
                        ease(phase).sq_out(0.0, 0.5, 0.0, 1.0).sin(0.5, 1.0, 1.0, 0.0).get()
                    } else {
                        ease(phase).sq_out(0.0, 0.35, 0.0, 0.6).sin(0.35, 0.9, 0.6, 0.0).lin(0.9, 1.0, 0.0, 0.0).get()
                    };
                    r.center().ty(-ty * bbh / 4.0).pitch(if front { 1.0 } else { -1.0 } * lerp(0.0, 360.0, f)).end();
                }
                _ => {
                    let bp = ease(phase).sq_out(0.0, 0.45, 0.0, 1.0).lin(0.45, 0.55, 1.0, 1.0).sin(0.55, 1.0, 1.0, 0.0).get();
                    let by = ease(phase).sin(0.0, 1.0, 0.0, 1.0).get();
                    let yf = ease(phase).sin(0.0, 0.3, 0.0, -1.0).sin(0.3, 0.7, -1.0, 1.0).sin(0.7, 1.0, 1.0, 0.0).get();
                    let yt = ease(phase).sq_out(0.0, 0.45, 0.0, 1.0).lin(0.45, 0.55, 1.0, 1.0).sin(0.55, 1.0, 1.0, 0.0).get();
                    side_rot(r, dir == Dir4::Left, -yt * bbh / 3.5, yf, 13.0, 110.0 * bp, by);
                }
            }
        }
        Anim::SpeedVault { right } => {
            let phase = tick / 11.0;
            let ff = (phase as f64 * 2.0 * std::f64::consts::PI).sin() as f32 + 0.5;
            let yf = ease(phase).sq_out(0.0, 0.5, 0.0, 1.0).sq_in(0.5, 1.0, 1.0, 0.0).get();
            r.center().ty(-yf * bbh / 5.0).roll(kong_factor(phase) * 60.0 * if right { -1.0 } else { 1.0 }).pitch(30.0 * ff).end();
        }
        Anim::Tap => {
            let f = tap_factor((tick / TAP_TICKS).min(1.0));
            r.center().ty(-f * bbh / 5.0).pitch(80.0 * f).end();
        }
        Anim::VerticalWallRun => {
            let phase = tick / 10.0;
            if phase <= 1.0 {
                let f = ease(phase).sin(0.0, 0.3, 0.0, 1.0).sin(0.3, 1.0, 1.0, 0.0).get();
                r.center().pitch(-10.0 * f).roll(-15.0 * vwall_roll(phase)).end();
            }
        }
        Anim::WallJump { right } => {
            let f = walljump_factor(tick / 11.0);
            r.center().pitch(f * 20.0).roll(if right { -1.0 } else { 1.0 } * 15.0 * f).end();
        }
        _ => {}
    }
}

fn hang_angle(p: &Player, pt: f32) -> f32 {
    (-pk(p).hang_swing * 40.0 * ((pk(p).doing_tick(A::HangDown) as f64 + pt as f64) / 10.0 * std::f64::consts::PI).sin()) as f32
}

/// 第一人称镜头动作（onCameraSetUp；整合包只开了后蹬墙跳、翻滚、横向跑墙、挂杠）。返回 (俯仰, 翻滚)，度。
pub fn camera(p: &Player, pt: f32, pitch: f32) -> (f32, f32) {
    let (mut x, mut roll) = (pitch, 0.0);
    let Some(a) = pk(p).animator() else { return (x, roll) };
    let tick = a.tick as f32 + pt;
    match a.kind {
        Anim::BackwardWallJump => {
            let phase = tick / 12.0;
            x = pitch - sin_io(phase) * 360.0 + if phase > 0.5 { 360.0 } else { 0.0 };
        }
        Anim::Roll(dir) if pk(p).doing(A::Roll) => match dir {
            Dir4::Front | Dir4::Back => {
                let q = (pk(p).doing_tick(A::Roll) as f32 + pt) / ROLL_TICKS;
                let f = 1.0 - (q - 1.0) * (q - 1.0);
                let sign = if dir == Dir4::Front { 1.0 } else { -1.0 };
                x = sign * (if f > 0.5 { f - 1.0 } else { f }) * 360.0 + pitch;
            }
            _ => {
                let phase = tick / ROLL_TICKS;
                if phase <= 1.0 {
                    let rf = ease(phase).sq_out(0.0, 1.0, 0.0, 1.0).get();
                    roll += if dir == Dir4::Right { 360.0 } else { -360.0 } * rf;
                }
            }
        },
        Anim::HorizontalWallRun { right } => roll = hwall_factor(tick) * 20.0 * if right { -1.0 } else { 1.0 },
        Anim::Hang => x = pitch + hang_angle(p, pt),
        _ => {}
    }
    (x, roll)
}
