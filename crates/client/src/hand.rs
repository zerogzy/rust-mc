//! 第一人称手和挥手动画（原版 26.3 FirstPersonHandsAndItems / FirstPersonHandsAndItemsRenderer / LivingEntity.SwingState，
//! 见 原版交互参考.md 第 1、2 章）。
//!
//! - 挥手：时长 6 刻；一次挥动中前半（0 < ticks ≤ 3）不能重启；同一种挥动重启时不清进度，所以按住挖时手连续挥；
//! - 装备高度：每刻向目标走、单步最多 ±0.4；目标 = 显示的物品和手上的不同 ? 0 : swap³（swap = (换物计时+1)/5）；
//!   放方块成功后高度直接归零（手落下再升起）；高度 < 0.1 时才把显示物品换成手上的；
//! - 视角滞后：xBob/yBob 每刻追 50%，画手时 rotX/rotY((视角 − bob) × 0.1°)；
//! - 投影：固定 70° 竖直视野，深度挤到最前（gfx 里 hand = 1 的顶点）；法线转回世界朝向，用世界的两盏方向光。

use glam::{EulerRot, Mat4, Quat, Vec3};
use sim::player::Player;
use world::BlockId;

use crate::player_model::{PartPose, emit_cube};

#[derive(Default, Clone, Copy)]
pub struct Swing {
    pub active: bool,
    pub ticks: u32,
    /// 这一下挥几刻。
    pub duration: u32,
    pub animation: f32,
    pub old: f32,
}

const SWING_DURATION: u32 = 6;

impl Swing {
    /// LivingEntity.swing → SwingState.startIfAble。
    pub fn start(&mut self) {
        self.start_for(SWING_DURATION);
    }

    /// 同上，挥 `ticks` 刻（`swing` 命令能改时长）。
    pub fn start_for(&mut self, ticks: u32) {
        if self.active && self.ticks > 0 && self.ticks <= self.duration / 2 {
            return;
        }
        // 和正在挥的不一样就从头画
        if !self.active || self.duration != ticks {
            self.animation = 0.0;
            self.old = 0.0;
        }
        self.active = true;
        self.duration = ticks;
        self.ticks = 0;
    }

    /// 每个实体刻开头（LivingEntity.baseTick 第一行）。
    pub fn tick(&mut self) {
        self.old = self.animation;
        if self.active {
            self.animation = (self.ticks as f32 / self.duration.max(1) as f32).min(1.0);
            let t = self.ticks;
            self.ticks += 1;
            if t > self.duration {
                self.active = false;
                self.animation = 0.0;
            }
        } else {
            self.animation = 0.0;
        }
    }

    pub fn get(&self, pt: f32) -> f32 {
        if self.animation >= self.old {
            self.old + (self.animation - self.old) * pt
        } else {
            self.old + (self.animation + 1.0 - self.old) * pt
        }
    }
}

#[derive(Default)]
pub struct Hands {
    /// 自己的皮肤（披风、鞘翅也在里面）。
    pub look: crate::skins::Look,
    pub swing: Swing,
    pub height: f32,
    pub height_o: f32,
    /// 手上画的物品（换物品时等手落到底才换）。
    pub shown: Option<BlockId>,
    /// 手上那一叠（按内容选模型的要看它），和 `shown` 是同一种。
    pub shown_stack: Option<sim::item::Stack>,
    /// Player.itemSwapTicker。
    pub swap_ticker: u32,
    pub x_bob: f32,
    pub y_bob: f32,
    pub x_bob_o: f32,
    pub y_bob_o: f32,
    last_item: Option<BlockId>,
    /// 右手正在吃：(还剩几刻, 一共几刻)。
    pub eating: Option<(u32, u32)>,
    /// 正举着望远镜看（第一人称不画望远镜）。
    pub scoping: bool,
    /// 森罗烧烤：右手正在摇调料瓶，摇了几刻（SeasoningFirstPersonAnimation）。
    pub shake: Option<u32>,
    /// 森罗酒馆：摇雪克杯摇了几刻（ShakerExtensions.applyForgeHandTransform）。
    pub shaker: Option<u32>,
    /// 燃烧瓶蓄了几刻（UseAnim.SPEAR）。
    pub spear: Option<u32>,
}

impl Hands {
    /// 手上那件画成什么样。`shown` 被直接改过（测试）时按没有附加内容的画。
    fn paint(&self, id: BlockId) -> Option<crate::blockitem::Paint> {
        let s = self.shown_stack.filter(|s| s.id == id).unwrap_or(sim::item::Stack::new(id, 1));
        crate::blockitem::paint_stack(&s, false, crate::blockitem::At::Hand)
    }

    /// 玩家换了不同种物品（Player.tick 里 !isSameItem）或挥空 / 停止挖掘：重置换物计时。
    pub fn reset_swap(&mut self) {
        self.swap_ticker = 0;
    }

    /// 放方块成功（player.itemUsed）。
    pub fn item_used(&mut self) {
        self.height = 0.0;
    }

    /// 每刻（在玩家物理之后，原版 LocalPlayer.tick 里）。
    pub fn tick(&mut self, p: &Player, stack: Option<sim::item::Stack>) {
        let held = stack.map(|s| s.id);
        // LocalPlayer.aiStep：视角滞后
        self.x_bob_o = self.x_bob;
        self.y_bob_o = self.y_bob;
        self.x_bob += (p.x_rot - self.x_bob) * 0.5;
        self.y_bob += (p.y_rot - self.y_bob) * 0.5;
        // Player.tick：换物计时
        self.swap_ticker += 1;
        if held != self.last_item {
            self.swap_ticker = 0;
            self.last_item = held;
        }
        // FirstPersonHandsAndItems.tick
        self.height_o = self.height;
        let swap = ((self.swap_ticker as f32 + 1.0) / 5.0).clamp(0.0, 1.0);
        let target = if self.shown != held { 0.0 } else { swap * swap * swap };
        self.height += (target - self.height).clamp(-0.4, 0.4);
        if self.height < 0.1 {
            self.shown = held;
        }
        if self.shown == held {
            self.shown_stack = stack;
        }
    }

    /// 手的相机空间（视角晃动、转头滞后）和相机空间 → 世界朝向。
    pub fn base(&self, p: &Player, pt: f32, bob: Mat4) -> (Mat4, Mat4) {
        let view_rot = Mat4::from_quat(Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - p.y_rot.to_radians(), -p.x_rot.to_radians(), 0.0).conjugate());
        let x_bob = self.x_bob_o + (self.x_bob - self.x_bob_o) * pt;
        let y_bob = self.y_bob_o + (self.y_bob - self.y_bob_o) * pt;
        let m = bob * Mat4::from_rotation_x(((p.x_rot - x_bob) * 0.1).to_radians()) * Mat4::from_rotation_y(((p.y_rot - y_bob) * 0.1).to_radians());
        (m, view_rot.inverse())
    }

    /// 生成手的顶点（相机空间位置，法线转成世界朝向）。
    #[allow(clippy::too_many_arguments)]
    ///
    /// 模组订阅了画手之前的事件时（mod-client-render D2），画主手之前、画副手那部分之前各触发一次
    /// （照 `ItemInHandRenderer.renderHandsWithItems` 对两只手各调 `ClientHooks.renderSpecificFirstPersonHand`）；
    /// 取消了就不画这只手原来的东西。副手现在没有自己的画法，事件照样触发。
    pub fn build(&self, verts: &mut crate::blockitem::Verts, p: &Player, pt: f32, bob: Mat4, light: [f32; 2], map: Option<HeldMap>, mods: &crate::modworld::ModRender) {
        use modapi::client::render::{InteractionHand, RenderHand};
        let (m, to_world) = self.base(p, pt, bob);
        let content = mods.content;
        if !content.has_render_hand() {
            self.main_hand(verts, p, pt, m, to_world, light, map);
            return;
        }
        let state = crate::modworld::render_state(p, pt, mods.player);
        let cam_pos = p.pos_at(pt as f64) + glam::DVec3::Y * p.eye_height_at(pt) as f64;
        let fire = |verts: &mut crate::blockitem::Verts, hand: InteractionHand| {
            let stack = if hand == InteractionHand::MainHand { mods.player.main_hand() } else { mods.player.off_hand() };
            let mut ev = RenderHand::new(hand, m, pt, stack, light, &state);
            content.fire_render_hand(&mut ev, &mut crate::modworld::ModWorld { verts, mode: crate::modworld::Mode::Hand { to_world }, cam_pos })
        };
        if !fire(verts, InteractionHand::MainHand) {
            self.main_hand(verts, p, pt, m, to_world, light, map);
        }
        fire(verts, InteractionHand::OffHand);
    }

    /// 主手原来的画法（手臂、手持物品、两只手捧着的地图）。
    #[allow(clippy::too_many_arguments)]
    fn main_hand(&self, verts: &mut crate::blockitem::Verts, p: &Player, pt: f32, mut m: Mat4, to_world: Mat4, light: [f32; 2], map: Option<HeldMap>) {
        let a = if self.swing.active || self.swing.animation > 0.0 || self.swing.old > 0.0 { self.swing.get(pt) } else { 0.0 };
        let inv_h = 1.0 - (self.height_o + (self.height - self.height_o) * pt);
        let i = 1.0f32; // 右手
        let pi = std::f32::consts::PI;
        let deg = |d: f32| d.to_radians();
        let out = &mut verts.solid;
        // renderPlayerArm
        let reach = |m: Mat4| {
            let mut m = m;
            {
                let s = a.sqrt();
                m *= Mat4::from_translation(Vec3::new(
                    i * (-0.3 * (s * pi).sin() + 0.640_000_05),
                    0.4 * (s * pi * 2.0).sin() - 0.6 - 0.6 * inv_h,
                    -0.4 * (a * pi).sin() - 0.719_999_97,
                ));
                m *= Mat4::from_rotation_y(deg(i * 45.0));
                m *= Mat4::from_rotation_y(deg(i * (s * pi).sin() * 70.0));
                m *= Mat4::from_rotation_z(deg(i * (a * a * pi).sin() * -20.0));
                m *= Mat4::from_translation(Vec3::new(i * -1.0, 3.6, 3.5));
                m *= Mat4::from_rotation_z(deg(i * 120.0));
                m *= Mat4::from_rotation_x(deg(200.0));
                m *= Mat4::from_rotation_y(deg(i * -135.0));
                m *= Mat4::from_translation(Vec3::new(i * 5.6, 0.0, 0.0));
            }
            m
        };
        match self.shown {
            None => arm(out, &reach(m), 1.0, &to_world, light, &self.look),
            Some(id) if let Some(h) = map.filter(|h| h.id == id) => {
                let s = a.sqrt();
                let (xs, zs) = ((s * pi).sin(), (a * pi).sin());
                if h.both {
                    // renderTwoHandedMap：低头看得全，平视时放低
                    m *= Mat4::from_translation(Vec3::new(0.0, 0.1 * zs, -0.4 * xs));
                    let tilt = (1.0 - p.x_rot / 45.0 + 0.1).clamp(0.0, 1.0);
                    let tilt = 0.5 - (tilt * pi).cos() * 0.5;
                    m *= Mat4::from_translation(Vec3::new(0.0, 0.04 - 1.2 * inv_h - 0.5 * tilt, -0.72));
                    m *= Mat4::from_rotation_x(deg(tilt * -85.0));
                    for side in [1.0, -1.0] {
                        let hand = m * Mat4::from_rotation_y(deg(182.0)) * Mat4::from_rotation_x(deg(45.0)) * Mat4::from_rotation_z(deg(side * -41.0)) * Mat4::from_translation(Vec3::new(side * 0.3, -1.1, 0.45));
                        arm(out, &hand, side, &to_world, light, &self.look);
                    }
                    m *= Mat4::from_rotation_x(deg(xs * 20.0)) * Mat4::from_scale(Vec3::splat(2.0));
                } else {
                    m *= Mat4::from_translation(Vec3::new(0.125, -0.125, 0.0));
                    arm(out, &reach(m * Mat4::from_rotation_z(deg(10.0))), 1.0, &to_world, light, &self.look);
                    m *= Mat4::from_translation(Vec3::new(0.51, -0.08 - 1.2 * inv_h, -0.75));
                    m *= Mat4::from_translation(Vec3::new(-0.5 * xs, 0.4 * (s * pi * 2.0).sin() - 0.3 * xs, -0.3 * zs));
                    m *= Mat4::from_rotation_x(deg(xs * -45.0)) * Mat4::from_rotation_y(deg(xs * -30.0));
                }
                if h.pocket {
                    crate::cc_hand::in_hand(out, h.gui, h.lv, h.tag, m, &to_world);
                } else {
                    h.maps.in_hand(out, h.gui, h.seen, h.tag, m, &to_world, light);
                }
            }
            Some(id) => {
                // SeasoningFirstPersonAnimation：摇调料瓶，整个换掉原版的拿法
                if let Some(used) = self.shake {
                    let wave = ((used as f32 + pt) * 1.8).sin();
                    let arc = 1.0;
                    m *= Mat4::from_translation(Vec3::new(i * (0.5 + wave * 0.08), -0.41 + arc * 0.1, -0.82));
                    m *= Mat4::from_rotation_x(deg(-28.0 + arc * 42.0));
                    m *= Mat4::from_rotation_y(deg(180.0 + i * wave * 18.0));
                    m *= Mat4::from_rotation_z(deg(i * (22.0 + wave * 25.0)));
                    let Some(look) = self.paint(id) else { return };
                    m *= crate::blockitem::display(&look.first[0], false);
                    crate::blockitem::emit_paint(verts, &look, &m, &to_world, light, true);
                    return;
                }
                // ItemInHandRenderer 的 SPEAR：举起来往后拉，蓄满 10 刻抖一抖
                if let Some(used) = self.spear {
                    m *= Mat4::from_translation(Vec3::new(i * 0.56, -0.52, -0.72));
                    m *= Mat4::from_translation(Vec3::new(i * -0.5, 0.7, 0.1));
                    m *= Mat4::from_rotation_x(deg(-55.0)) * Mat4::from_rotation_y(deg(i * 35.3)) * Mat4::from_rotation_z(deg(i * -9.785));
                    let f8 = used as f32 + pt - 1.0;
                    let f12 = (f8 / 10.0).min(1.0);
                    if f12 > 0.1 {
                        let f20 = ((f8 - 0.1) * 1.3).sin() * (f12 - 0.1);
                        m *= Mat4::from_translation(Vec3::new(0.0, f20 * 0.004, 0.0));
                    }
                    m *= Mat4::from_translation(Vec3::new(0.0, 0.0, f12 * 0.2)) * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + f12 * 0.2));
                    m *= Mat4::from_rotation_y(deg(-i * 45.0));
                    let Some(look) = self.paint(id) else { return };
                    m *= crate::blockitem::display(&look.first[0], false);
                    crate::blockitem::emit_paint(verts, &look, &m, &to_world, light, true);
                    return;
                }
                // 森罗酒馆 ShakerExtensions.applyForgeHandTransform：顶替拿东西的摆法，上下晃
                if let Some(used) = self.shaker {
                    let o = ((used as f32 + pt) * 1.5).sin() * 0.25;
                    m *= Mat4::from_translation(Vec3::new(i * 0.56, -0.52 - o * 0.6, -0.72));
                    m *= Mat4::from_rotation_x(deg(15.0));
                    let Some(look) = self.paint(id) else { return };
                    m *= crate::blockitem::display(&look.first[0], false);
                    crate::blockitem::emit_paint(verts, &look, &m, &to_world, light, true);
                    return;
                }
                if let Some((left, total)) = self.eating {
                    // applyEatTransform：送到嘴边，一上一下
                    let t = left as f32 - pt + 1.0;
                    let k = t / total as f32;
                    if k < 0.8 {
                        m *= Mat4::from_translation(Vec3::new(0.0, ((t / 4.0 * pi).cos() * 0.1).abs(), 0.0));
                    }
                    let j = 1.0 - k.powi(27);
                    m *= Mat4::from_translation(Vec3::new(j * 0.6, j * -0.5, 0.0));
                    m *= Mat4::from_rotation_y(deg(j * 90.0)) * Mat4::from_rotation_x(deg(j * 10.0)) * Mat4::from_rotation_z(deg(j * 30.0));
                }
                // applyItemArmTransform
                m *= Mat4::from_translation(Vec3::new(i * 0.56, -0.52 - 0.6 * inv_h, -0.72));
                if self.swing.active && a > 0.0 && self.eating.is_none() {
                    let s = a.sqrt();
                    // swingArm
                    m *= Mat4::from_translation(Vec3::new(i * (-0.4 * (s * pi).sin()), 0.2 * (s * pi * 2.0).sin(), -0.2 * (a * pi).sin()));
                    // applyItemArmAttackTransform
                    m *= Mat4::from_rotation_y(deg(i * (45.0 + (a * a * pi).sin() * -20.0)));
                    m *= Mat4::from_rotation_z(deg(i * (s * pi).sin() * -20.0));
                    m *= Mat4::from_rotation_x(deg((s * pi).sin() * -80.0));
                    m *= Mat4::from_rotation_y(deg(i * -45.0));
                }
                if crate::warborn::is_binocular(id) {
                    // BinocularRenderer：举着看的时候第一人称不画
                    if self.scoping {
                        return;
                    }
                    let left = i < 0.0;
                    let at = to_world * m * crate::warborn::display(if left { "firstperson_lefthand" } else { "firstperson_righthand" }, left);
                    verts.solids.push(crate::blockitem::Solid { id, tag: 0, at, light });
                    return;
                }
                if crate::guns::view::is_solid(id) {
                    let at = to_world * m * crate::guns::view::display(id, "firstperson_righthand", false);
                    verts.solids.push(crate::blockitem::Solid { id, tag: 0, at, light });
                    return;
                }
                let Some(look) = self.paint(id) else { return };
                m *= crate::blockitem::display(&look.first[0], false);
                crate::blockitem::emit_paint(verts, &look, &m, &to_world, light, true);
            }
        }
    }
}

/// 手里拿着的地图，画它要用的东西。
pub struct HeldMap<'a> {
    pub id: BlockId,
    pub tag: u32,
    /// 副手空着：两只手捧着。
    pub both: bool,
    /// CC 口袋电脑（ItemMapLikeRenderer，拿法和地图一样）。
    pub pocket: bool,
    pub lv: &'a sim::level::Level,
    pub gui: &'a mut crate::gui::Gui,
    pub maps: &'a mut crate::things::Maps,
    pub seen: &'a crate::replica::maps::Pictures,
}

/// 一条胳膊（renderRightHand / renderLeftHand）：resetPose 后 zRot = ±0.1，袖子外扩 0.25。side = 1 右、−1 左。
fn arm(out: &mut Vec<gfx::EntityVertex>, m: &Mat4, side: f32, to_world: &Mat4, light: [f32; 2], look: &crate::skins::Look) {
    let start = out.len();
    let right = side > 0.0;
    let pm = *m * PartPose { x: -5.0 * side, y: 2.0, z_rot: 0.1 * side, ..Default::default() }.matrix();
    let [inner, sleeve] = crate::player_model::arm_cubes(right, look.slim);
    emit_cube(out, &pm, &inner);
    if crate::player_model::outer(if right { 2 } else { 1 }) {
        emit_cube(out, &pm, &sleeve);
    }
    look.body.apply(&mut out[start..], 64.0);
    for v in &mut out[start..] {
        v.normal = to_world.transform_vector3(Vec3::from(v.normal)).normalize_or_zero().to_array();
        v.light = light;
        v.info = [0, 0, 1, 1];
    }
}
