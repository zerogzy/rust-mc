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
    /// 挥的是副手。
    pub off: bool,
}

const SWING_DURATION: u32 = 6;

impl Swing {
    /// LivingEntity.swing → SwingState.startIfAble。
    pub fn start(&mut self) {
        self.start_for(SWING_DURATION, false);
    }

    /// 同上，挥副手。
    pub fn start_off(&mut self) {
        self.start_for(SWING_DURATION, true);
    }

    /// 同上，挥 `ticks` 刻（`swing` 命令能改时长），`off` = 挥副手。
    pub fn start_for(&mut self, ticks: u32, off: bool) {
        if self.active && self.ticks > 0 && self.ticks <= self.duration / 2 {
            return;
        }
        // 和正在挥的不一样就从头画
        if !self.active || (self.duration, self.off) != (ticks, off) {
            self.animation = 0.0;
            self.old = 0.0;
        }
        self.off = off;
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

/// 手上画着 `shown`，现在拿着 `now`：这一刻手要不要落；能直接换上的当场换。
/// 先照 `FirstPersonHandsAndItems.shouldInstantlyReplaceVisibleItem`，除了耐久都一样的换上；
/// 再问 NeoForge 的 `shouldCauseReequipAnimation`（`turned` 是它的 slotChanged），不落的也换上。
/// 原版自己用掉几个、转投影仪是改手上那一叠，不算换；我们只有值，按还在这一格（`moved` 是假）认。
fn reequips(shown: &mut Option<sim::item::Stack>, now: Option<sim::item::Stack>, turned: bool, moved: bool) -> bool {
    let (Some(a), Some(b)) = (shown.clone(), now.clone()) else { return *shown != now };
    let count = a.count == b.count || !moved && b.count < a.count;
    let edited = !moved && a.id == b.id && a.name() == "projector";
    if edited || count && a == (sim::item::Stack { count: a.count, damage: a.damage, ..b.clone() }) {
        *shown = now.clone();
    }
    let id = a.id;
    let old = shown.clone().unwrap_or(a);
    let dips = sim::item_behavior::of(id).map_or(old != b, |i| i.should_cause_reequip_animation(&old, &b, turned));
    if !dips {
        *shown = now;
    }
    dips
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
    /// 上一刻选着快捷栏第几格，画着的那一叠是从第几格来的。
    slot: usize,
    shown_slot: usize,
    /// 正在吃：(副手的？, 还剩几刻, 一共几刻)。
    pub eating: Option<(bool, u32, u32)>,
    /// 正举着望远镜看（第一人称两只手都不画）。
    pub scoping: bool,
    /// 副手的高度和画着的那一叠，同主手的 `height`、`shown`。
    off_height: f32,
    off_height_o: f32,
    off_shown: Option<sim::item::Stack>,
}

impl Hands {
    /// 这只手上画着的那一叠。`shown` 被直接改过（测试）时按没有附加内容的画。
    pub fn drawn(&self, off: bool) -> Option<sim::item::Stack> {
        if off {
            return self.off_shown.clone();
        }
        let id = self.shown?;
        Some(self.shown_stack.clone().filter(|s| s.id == id).unwrap_or(sim::item::Stack::new(id, 1)))
    }

    /// 玩家换了不同种物品（Player.tick 里 !isSameItem）或挥空 / 停止挖掘：重置换物计时。
    pub fn reset_swap(&mut self) {
        self.swap_ticker = 0;
    }

    /// 手里的东西用成功了（player.itemUsed），`off` = 副手的。
    pub fn item_used(&mut self, off: bool) {
        *if off { &mut self.off_height } else { &mut self.height } = 0.0;
    }

    /// 每刻，副手的那一半：没有换物计时，换了东西才落下去。
    pub fn tick_off(&mut self, stack: Option<sim::item::Stack>) {
        self.off_height_o = self.off_height;
        let target = if reequips(&mut self.off_shown, stack.clone(), false, false) { 0.0 } else { 1.0 };
        self.off_height += (target - self.off_height).clamp(-0.4, 0.4);
        if self.off_height < 0.1 {
            self.off_shown = stack;
        }
    }

    /// 每刻（在玩家物理之后，原版 LocalPlayer.tick 里）。`slot` = 选着快捷栏第几格。
    pub fn tick(&mut self, p: &Player, slot: usize, stack: Option<sim::item::Stack>) {
        let held = stack.clone().map(|s| s.id);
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
        // `ClientHooks.shouldCauseReequipAnimation` 的 slotChanged 只在换格的那一刻是真
        let turned = std::mem::replace(&mut self.slot, slot) != slot;
        let dips = reequips(&mut self.shown_stack, stack.clone(), turned, self.shown_slot != slot);
        let target = if dips { 0.0 } else { swap * swap * swap };
        self.height += (target - self.height).clamp(-0.4, 0.4);
        if self.shown_stack == stack || self.height < 0.1 {
            (self.shown, self.shown_stack, self.shown_slot) = (held, stack, slot);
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
    /// 取消了就不画这只手原来的东西。
    pub fn build(&self, verts: &mut crate::blockitem::Verts, p: &Player, pt: f32, bob: Mat4, light: [f32; 2], mut map: Option<HeldMap>, mods: &crate::modworld::ModRender) {
        use modapi::client::render::{InteractionHand, RenderHand};
        let (m, to_world) = self.base(p, pt, bob);
        let content = mods.content;
        // FirstPersonHandsAndItems.evaluateWhichHandsToRender：拉着弓、弩时只画那一只手
        let using = (p.holding != 0).then_some(p.holding == 2);
        let only = using.filter(|&off| self.drawn(off).is_some_and(|s| matches!(s.name(), "bow" | "crossbow")));
        if !content.has_render_hand() {
            for off in [false, true].into_iter().filter(|&off| only.is_none_or(|o| o == off)) {
                self.one_hand(off, verts, p, pt, m, to_world, light, &mut map);
            }
            return;
        }
        let state = crate::modworld::render_state(p, pt, mods.player);
        let cam_pos = p.pos_at(pt as f64) + glam::DVec3::Y * p.eye_height_at(pt) as f64;
        let fire = |verts: &mut crate::blockitem::Verts, hand: InteractionHand| {
            let stack = if hand == InteractionHand::MainHand { mods.player.main_hand() } else { mods.player.off_hand() };
            let mut ev = RenderHand::new(hand, m, pt, stack, light, &state);
            content.fire_render_hand(&mut ev, &mut crate::modworld::ModWorld { verts, mode: crate::modworld::Mode::Hand { to_world }, cam_pos })
        };
        if only != Some(true) && !fire(verts, InteractionHand::MainHand) {
            self.one_hand(false, verts, p, pt, m, to_world, light, &mut map);
        }
        if only != Some(false) && !fire(verts, InteractionHand::OffHand) {
            self.one_hand(true, verts, p, pt, m, to_world, light, &mut map);
        }
    }

    /// 一只手原来的画法（`submitArmWithItem`）：手持物品、地图，主手空着时画手臂，副手空着时什么也不画。
    #[allow(clippy::too_many_arguments)]
    fn one_hand(&self, off: bool, verts: &mut crate::blockitem::Verts, p: &Player, pt: f32, mut m: Mat4, to_world: Mat4, light: [f32; 2], map: &mut Option<HeldMap>) {
        let shown = self.drawn(off);
        // 举着望远镜看的时候两只手都不画
        if self.scoping || off && shown.is_none() {
            return;
        }
        let swinging = self.swing.off == off && (self.swing.active || self.swing.animation > 0.0 || self.swing.old > 0.0);
        let a = if swinging { self.swing.get(pt) } else { 0.0 };
        let eating = self.eating.filter(|e| e.0 == off);
        let (old, new) = if off { (self.off_height_o, self.off_height) } else { (self.height_o, self.height) };
        let inv_h = 1.0 - (old + (new - old) * pt);
        let left = p.left_handed != off; // 这只手在左边
        let i = if left { -1.0f32 } else { 1.0 };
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
        match shown {
            None => arm(out, &reach(m), i, &to_world, light, &self.look),
            Some(s) if let Some((h, held)) = map.as_mut().and_then(|h| h.held[off as usize].clone().filter(|x| x.0.id == s.id).map(|x| (h, x))) => {
                let s = a.sqrt();
                let (xs, zs) = ((s * pi).sin(), (a * pi).sin());
                if !off && self.off_shown.is_none() {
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
                    m *= Mat4::from_translation(Vec3::new(i * 0.125, -0.125, 0.0));
                    arm(out, &reach(m * Mat4::from_rotation_z(deg(i * 10.0))), i, &to_world, light, &self.look);
                    m *= Mat4::from_translation(Vec3::new(i * 0.51, -0.08 - 1.2 * inv_h, -0.75));
                    m *= Mat4::from_translation(Vec3::new(i * -0.5 * xs, 0.4 * (s * pi * 2.0).sin() - 0.3 * xs, -0.3 * zs));
                    m *= Mat4::from_rotation_x(deg(xs * -45.0)) * Mat4::from_rotation_y(deg(i * xs * -30.0));
                }
                match held {
                    (s, Some(p)) => h.maps.picture(out, h.gui, p, &s, h.time, m, &to_world),
                    (s, None) => h.maps.in_hand(verts, h.gui, h.seen, s.tag, m, &to_world, light),
                }
            }
            Some(stack) => {
                if let Some((_, rest, total)) = eating {
                    // applyEatTransform：送到嘴边，一上一下
                    let t = rest as f32 - pt + 1.0;
                    let k = t / total as f32;
                    if k < 0.8 {
                        m *= Mat4::from_translation(Vec3::new(0.0, ((t / 4.0 * pi).cos() * 0.1).abs(), 0.0));
                    }
                    let j = 1.0 - k.powi(27);
                    m *= Mat4::from_translation(Vec3::new(i * j * 0.6, j * -0.5, 0.0));
                    m *= Mat4::from_rotation_y(deg(i * j * 90.0)) * Mat4::from_rotation_x(deg(j * 10.0)) * Mat4::from_rotation_z(deg(i * j * 30.0));
                }
                // applyItemArmTransform
                m *= Mat4::from_translation(Vec3::new(i * 0.56, -0.52 - 0.6 * inv_h, -0.72));
                let using = p.holding == off as u8 + 1;
                if using && stack.name() != "shield" && sim::blocking::raises(&stack) {
                    // case BLOCK：不是盾牌的（剑之类带了 blocks_attacks 的）横过来
                    m *= Mat4::from_translation(Vec3::new(i * -0.141_421_36, 0.08, 0.141_421_36));
                    m *= Mat4::from_rotation_x(deg(-102.25)) * Mat4::from_rotation_y(deg(i * 13.365)) * Mat4::from_rotation_z(deg(i * 78.05));
                }
                // 用着的那只手不挥
                if !using && self.swing.active && a > 0.0 && eating.is_none() {
                    let s = a.sqrt();
                    // swingArm
                    m *= Mat4::from_translation(Vec3::new(i * (-0.4 * (s * pi).sin()), 0.2 * (s * pi * 2.0).sin(), -0.2 * (a * pi).sin()));
                    // applyItemArmAttackTransform
                    m *= Mat4::from_rotation_y(deg(i * (45.0 + (a * a * pi).sin() * -20.0)));
                    m *= Mat4::from_rotation_z(deg(i * (s * pi).sin() * -20.0));
                    m *= Mat4::from_rotation_x(deg((s * pi).sin() * -80.0));
                    m *= Mat4::from_rotation_y(deg(i * -45.0));
                }
                if crate::modmodels::is_solid(stack.id) {
                    use modapi::client::render::ItemDisplayContext::{FirstPersonLeftHand, FirstPersonRightHand};
                    let stack = sim::item::Stack::new(stack.id, 1);
                    let at = to_world * m * crate::modmodels::display(&stack, if left { FirstPersonLeftHand } else { FirstPersonRightHand });
                    verts.solids.push(crate::blockitem::Solid { stack, at, light });
                    return;
                }
                let Some(look) = crate::gui::held_by(crate::gui::in_hand(p, false, off, &stack), || crate::blockitem::paint_stack(&stack, false, crate::blockitem::At::Hand)) else { return };
                m *= crate::blockitem::display(&look.first[left as usize], left);
                crate::blockitem::emit_paint(verts, &look, &m, &to_world, light, true);
            }
        }
    }
}

/// 手里拿着的地图（或者模组的、拿法一样的东西），画它要用的。
pub struct HeldMap<'a> {
    /// 主手、副手的；画面由模组给的带着 [`modapi::client::map_like`]。
    pub held: [Option<(sim::item::Stack, Option<&'a dyn modapi::client::map_like::MapLikeItem>)>; 2],
    pub time: u64,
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
