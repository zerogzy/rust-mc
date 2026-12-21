//! 画枪：第一人称（姿势、瞄准对齐、手臂、镜片、火光、弹壳）、别人看到的、地上的、飞着的。

use gfx::FxVertex;
use glam::{DVec3, EulerRot, Mat3, Mat4, Quat, Vec3};
use sim::item::Stack;

use super::data::{self, Ctx, Show, show};
use super::effects::{Eye, cell, ease_out, once};
use super::held::Held;
use super::look::{self, CENTER, Layer, Paint, Piece, assemble, bones, hidden, place, texture};
use super::stack;
use super::state::St;
use super::Guns;

/// 从哪看。
pub struct Cam {
    pub pos: DVec3,
    /// 相对相机的世界 → 相机空间（含走路晃动）。
    pub view: Mat4,
    pub clip: Mat4,
    /// 世界和手的竖直视野（弧度）。
    pub fov: f32,
    pub hand_fov: f32,
    pub aspect: f32,
    pub pt: f32,
    pub light: [f32; 2],
}

/// 贴在枪上的特效。
pub struct Flash {
    pub name: &'static str,
    pub off: bool,
    pub at: f64,
    pub roll: f32,
    /// 激光打到多远。
    pub len: f32,
}

impl Flash {
    pub fn life(&self) -> f64 {
        match self.name {
            "laser" => 200.0,
            n if n.starts_with("muzzle_flash") => 50.0,
            _ => 1000.0,
        }
    }
}

/// 换瞄具时，瞄准的姿势慢慢挪过去。
#[derive(Default)]
pub struct View {
    path: String,
    from: Mat4,
    to: Mat4,
    since: Option<f64>,
}

fn mix(a: Mat4, b: Mat4, k: f32) -> Mat4 {
    a + (b + a * -1.0) * k
}

impl View {
    fn at(&self, now: f64) -> (Mat4, bool) {
        match self.since {
            Some(t) if now - t < 200.0 => (mix(self.from, self.to, ((now - t) / 200.0) as f32), true),
            _ => (self.to, false),
        }
    }

    fn resolve(&mut self, now: f64, to: Mat4, path: &str, aim: f32) -> Mat4 {
        if aim < 0.999 {
            (self.path, self.to, self.since) = (path.into(), to, None);
            return mix(Mat4::IDENTITY, to, aim);
        }
        if self.path != path {
            self.from = self.at(now).0;
            (self.path, self.since) = (path.into(), Some(now));
        }
        self.to = to;
        let (m, moving) = self.at(now);
        if !moving {
            self.since = None;
        }
        m
    }
}

const PLAIN: Show = [Vec3::ZERO, Vec3::ZERO, Vec3::ONE];

fn shown(name: &str, at: &str) -> Show {
    show(name, at).copied().unwrap_or(PLAIN)
}

/// 摆放的转动（弧度）和位移（格）；左手镜像。
fn parts(s: &Show, f: f32) -> (Vec3, Vec3) {
    (Vec3::new(s[0].x, s[0].y * f, s[0].z * f) * (std::f32::consts::PI / 180.0), Vec3::new(s[1].x * f, s[1].y, s[1].z) / 16.0)
}

fn rot(r: Vec3) -> Mat4 {
    Mat4::from_quat(Quat::from_euler(EulerRot::XYZ, r.x, r.y, r.z))
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// applyFirstPersonPreScopePose：把物品摆放换成枪自己的摆法，aim = 瞄准到几成。
fn pre_scope(base: Mat4, app: &Show, tgt: &Show, side: f32, scale: f32, aim: f32, spread: f32) -> Mat4 {
    let v = 1.0 - aim;
    let ((ar, at), (tr, tt)) = (parts(app, side), parts(tgt, side));
    let mut m = base * shift(0.5, 0.5, 0.5) * rot(-ar) * Mat4::from_translation(-at);
    m.w_axis = (m.w_axis.truncate() * scale).extend(1.0);
    m = m * Mat4::from_translation(tt * scale) * rot(tr * v) * Mat4::from_translation(tt * -aim * scale) * Mat4::from_scale(Vec3::splat(scale)) * shift(-0.5, -0.5, -0.5);
    if spread > 1e-4 {
        let k = 0.2 * spread;
        m *= shift(side * k, 0.0, 0.0);
        let deep = m.w_axis.z.abs().max(1.25);
        let inward = k.atan2(deep).to_degrees().clamp(0.0, 4.0);
        let yaw = side * (inward - 5.0 * spread * (1.0 - 0.65 * aim));
        m *= Mat4::from_rotation_y(yaw.to_radians());
    }
    let c = (std::f32::consts::PI * aim).sin();
    let tilt = -0.01f32.to_radians() * c;
    m * shift(0.0, -0.07 * c, 0.3 * c) * Mat4::from_quat(Quat::from_xyzw(tilt, tilt, tilt, 1.0).normalize()) * shift(side * 0.48 * v, -1.12 * v, -0.72 * v) * shift(side * -0.006, 0.6, 0.0)
}

/// 一把枪哪几块的枪口是管用的（装了消音器就是消音器的）。
fn muzzles<'a, 'b>(pieces: &'a [Piece<'b>], c: &Ctx) -> Vec<&'a Piece<'b>> {
    let on = |p: &&Piece| match &p.build.def().feats.muzzle {
        Some(w) => w.test(&Ctx { item: p.build, ..*c }),
        None => p.path == "/",
    };
    pieces.iter().filter(on).collect()
}

fn vert(clip: &Mat4, p: Vec3, uv: [f32; 2], alpha: f32) -> FxVertex {
    look::vert(*clip * p.extend(1.0), uv, [1.0, 1.0, 1.0, alpha], true)
}

/// 一片正对 z 的方块贴图（MuzzleFlashEffect、AttachedProjectileEffect 的顶点顺序）。
fn card(clip: &Mat4, at: Vec3, w: f32, [u0, v0, u1, v1]: [f32; 4], alpha: f32) -> [FxVertex; 4] {
    let c = |x: f32, y: f32, u: f32, v: f32| vert(clip, at + Vec3::new(x, y, 0.0), [u, v], alpha);
    [c(w, -w, u1, v1), c(-w, -w, u0, v1), c(-w, w, u0, v0), c(w, w, u1, v0)]
}

/// 视线和镜片平面交在哪（镜片自己的坐标），还有正对的程度。
fn gaze(m: &Mat4, p0: Vec3) -> Option<(Vec3, f32)> {
    let inv = m.inverse();
    let eye = inv.transform_point3(Vec3::ZERO);
    let l = (inv.transform_point3(Vec3::new(0.0, 0.0, -5.0)) - eye).normalize_or_zero();
    let d = -l.z;
    (d > 0.0).then(|| (l * (-(p0 - eye).z / d) + eye, d))
}

fn parallax(at: Vec3) -> Vec3 {
    (at * 0.8).clamp(Vec3::splat(-1.0), Vec3::splat(1.0))
}

/// 换算成“四边形自己的坐标”：在里面就是 |x|,|y| < z。
fn window(q: [Vec3; 4]) -> Option<Mat3> {
    let c = (q[0] + q[1] + q[2] + q[3]) * 0.25;
    let m = Mat3::from_cols((q[0] - q[1]) * 0.5, (q[1] - q[2]) * 0.5, c);
    (m.determinant().abs() > 1e-12).then(|| m.inverse())
}

impl Guns {
    /// 世界拉近以后的视野（度）。
    pub fn fov(&self, base: f32) -> f32 {
        base * (1.0 - self.zoomed) - self.rumble.roll as f32
    }

    /// 手的视野（度）。
    pub fn hand_fov(&self) -> f32 {
        let k = self.main.as_ref().map_or(0.0, |m| m.b.zoom() * m.aim.value as f32);
        70.0 * (1.0 - k) - self.rumble.roll as f32
    }

    /// 第一人称要自己画手吗（拿着枪或手雷）。
    pub fn takes_hands(&self) -> bool {
        self.main.is_some() || self.off.is_some() || self.bomb.is_some()
    }

    fn sway_matrix(&self, h: &Held) -> Mat4 {
        let lone = self.off.is_none() || self.dual();
        let c = if lone { self.main.as_ref().unwrap_or(h).camera() } else { Vec3::ZERO };
        Mat4::from_rotation_y(-c.y)
            * Mat4::from_rotation_x(-c.x)
            * Mat4::from_rotation_z(-c.z)
            * h.sway.off.matrix(1.0)
            * h.kick.off.matrix(1.0)
            * self.leap.off.matrix(h.b.gun().jump)
            * Mat4::from_rotation_z(self.lean.roll as f32)
    }

    /// 整个人往哪边带一点（身体惯性）。
    fn inertia(&self, aim: f32) -> Mat4 {
        let pitch = (-self.lean.pitch as f32 * (1.0 - aim)).clamp(-0.010_471_975, 0.010_471_975);
        let yaw = (-1.5 * self.lean.yaw as f32 * (1.0 - aim)).clamp(-0.022_689_28, 0.022_689_28);
        shift(0.0, 0.0, -2.0) * Mat4::from_rotation_x(pitch) * Mat4::from_rotation_y(yaw) * shift(0.0, 0.0, 2.0)
    }

    /// 第一人称手里的枪和手臂。
    pub fn draw_first(&mut self, paint: &mut Paint, cam: &Cam) {
        self.muzzles = [None; 2];
        let hands = gfx::hand_front(Mat4::perspective_infinite_reverse_rh(cam.hand_fov, cam.aspect, 0.05));
        let both = self.main.is_some() && self.off.is_some();
        for off in [true, false] {
            let Some(mut h) = (if off { self.off.take() } else { self.main.take() }) else { continue };
            // 放回去再算要看另一只手的东西
            let m = h.bones(self.now);
            if off { self.off = Some(h) } else { self.main = Some(h) }
            let mut view = std::mem::take(&mut self.view);
            let h = if off { self.off.as_ref() } else { self.main.as_ref() }.unwrap();
            if h.m.st != St::Hidden {
                let at = self.draw_gun(paint, cam, &hands, h, m, &mut view, both);
                self.muzzles[off as usize] = at;
            }
            self.view = view;
        }
        if self.main.is_none()
            && let Some(b) = &self.bomb
        {
            let t = shown("grenade", "firstperson_righthand");
            let (r, v) = parts(&t, 1.0);
            let half = shift(0.5, 0.5, 0.5);
            let m = place(&t, false) * shift(-0.5, -0.5, -0.5) * half * rot(-r) * Mat4::from_translation(-v) * Mat4::from_translation(v) * rot(r) * shift(-0.5, -0.5, -0.5);
            let m = m * shift(0.48, -1.12, -0.72) * shift(-0.006, 0.6, 0.0) * Mat4::from_translation(CENTER);
            let mut mats = Vec::new();
            b.rig.matrices(&mut mats);
            let root = cam.view.inverse() * m;
            let build = stack::fresh(data::named("grenade").unwrap().id);
            let c = Ctx::of(&build);
            for (i, arm) in b.look.arms.iter().enumerate() {
                if let Some(a) = arm {
                    self.arm(paint, &root, &b.look, *a, &mats, i == 1, cam.light);
                }
            }
            let pieces = assemble(&build, b.look.clone(), mats);
            paint.whole(Layer::Hands, &pieces, &c, &root, cam.light, None);
        }
    }

    /// 玩家的胳膊，对到枪上那根手的骨头。
    #[allow(clippy::too_many_arguments)]
    fn arm(&self, paint: &mut Paint, root: &Mat4, l: &look::Look, bone: u16, mats: &[Mat4], left: bool, light: [f32; 2]) {
        let Some(a) = look::look(if left { "left_arm" } else { "right_arm" }) else { return };
        let Some(b) = a.arms[left as usize] else { return };
        let m = mats[bone as usize] * Mat4::from_translation(l.corner(bone) - a.corner(b));
        let n = a.model.bones.len();
        let show: Vec<bool> = (0..n).map(|i| i == b as usize).collect();
        paint.piece(Layer::Hands, &a, look::skin(), root, &vec![m; n], &show, light, [1.0, 1.0, 1.0, 0.0], false);
    }

    /// 画一把，返回枪口在世界哪里。
    #[allow(clippy::too_many_arguments)]
    fn draw_gun(&self, paint: &mut Paint, cam: &Cam, hands: &Mat4, h: &Held, mats: Vec<Mat4>, view: &mut View, both: bool) -> Option<DVec3> {
        let b = h.b.clone();
        let g = b.gun();
        let aim = h.aim.value as f32;
        let (side, scale) = (if h.off { -1.0 } else { 1.0 }, g.scale);
        let tgt = shown(&g.name, "firstperson_righthand");
        let app = if h.off { shown(&g.name, "firstperson_lefthand") } else { tgt };
        let base = self.sway_matrix(h) * place(&app, h.off) * shift(-0.5, -0.5, -0.5);
        let spread = if self.dual() { self.spread.value as f32 } else { 0.0 };
        let pre = |aim: f32| pre_scope(base, &app, &tgt, side, scale, aim, spread) * Mat4::from_translation(CENTER);
        let mut pose = pre(aim);
        let pieces = assemble(&b, h.look.clone(), mats);
        let c = h.m.ctx(&b);
        if aim > 1e-4 {
            let mut scopes = bones(&pieces, |l| l.scope);
            if scopes.is_empty() {
                scopes = bones(&pieces, |l| l.pip);
            }
            if let Some((path, m)) = scopes.iter().find(|s| s.0 == b.scope).or(scopes.first()) {
                let to = pre(1.0).inverse() * shift(-0.00625, 0.0, -0.7 * scale) * m.inverse();
                pose *= view.resolve(self.now, to, path, aim);
            }
        }
        let pose = pose * self.inertia(aim);
        let back = cam.view.inverse();
        let root = back * pose;
        let clip = *hands * pose;
        let busy = h.m.st.reloading() || h.m.st == St::Inspect;
        let overlay = g.scope_overlay.is_some() && aim > 0.4 && !h.m.st.reloading();
        let sight = pieces.iter().find(|p| std::ptr::eq(p.build, b.sight()));
        let lens = b.pip().zip(sight).and_then(|(f, p)| p.look.pip.map(|i| (f, p, i)));
        if !overlay {
            let first = paint.f.instances.len();
            paint.whole(Layer::Hands, &pieces, &c, &root, cam.light, None);
            for (i, arm) in h.look.arms.iter().enumerate() {
                let left = i == 1;
                if let Some(a) = arm
                    && if h.off { left } else { !left || !both }
                {
                    self.arm(paint, &root, &h.look, *a, &pieces[0].mats, left, cam.light);
                }
            }
            if let Some(e) = h.look.eject {
                let at = pieces[0].mats[e as usize] * Mat4::from_translation(h.look.model.bones[e as usize].pivot / 16.0);
                for s in &h.casings {
                    let name = s.shell.model.rsplit('/').next().unwrap_or("");
                    if let Some(l) = look::look(name) {
                        let m = at * s.matrix(cam.pt);
                        let mats: Vec<Mat4> = l.rest.iter().map(|r| m * *r).collect();
                        paint.piece(Layer::Hands, &l, texture(&s.shell.texture), &root, &mats, &vec![true; mats.len()], cam.light, [1.0, 1.0, 1.0, 0.0], false);
                    }
                }
            }
            // 镜片开洞，透过去看世界
            if let Some((f, p, i)) = lens
                && aim > 0.01
            {
                let m = pose * p.mats[i as usize];
                let q = p.look.south(i);
                let mid = (q[0] + q[1] + q[2] + q[3]) * 0.25;
                let near = q.map(|v| m.transform_point3(v));
                let far = q.map(|v| m.transform_point3(mid + (v - mid) * 4.6 * aim - Vec3::Z * 2.0));
                if let (Some(a), Some(z)) = (window(near), window(far)) {
                    paint.hole(first, Mat4::from_mat3(a) * cam.view, Mat4::from_mat3(z) * cam.view, f.mask.ends_with("hi_red_mask.png"));
                }
            }
            for p in &pieces {
                glow(paint, p, &c, &clip);
                if let Some((w, r)) = &p.build.def().feats.reticle
                    && let Some(i) = p.look.reticle
                    && aim >= 0.8
                    && w.test(&Ctx { item: p.build, ..c })
                {
                    let m = pose * p.mats[i as usize];
                    let q = p.look.south(i);
                    let mid = (q[0] + q[1] + q[2] + q[3]) * 0.25;
                    let limit = if aim >= 1.0 && !busy { r.limit } else { 2f32.to_radians().cos() };
                    if let Some((at, d)) = gaze(&(m * p.look.turn(i) * Mat4::from_translation(mid)), Vec3::ZERO)
                        && d > limit
                    {
                        let k = *hands * m * Mat4::from_translation(parallax(at));
                        let v: [_; 4] = std::array::from_fn(|n| vert(&k, q[n], FULL[n], 1.0));
                        paint.fx(texture(&r.texture), None, false, &v);
                    }
                }
            }
            if let Some((f, p, i)) = lens
                && let Some(tex) = &f.overlay
                && aim > 0.0
            {
                let m = pose * p.mats[i as usize];
                let q = p.look.south(i);
                let mid = (q[0] + q[1] + q[2] + q[3]) * 0.25;
                let off = if f.parallax { gaze(&(m * p.look.turn(i) * Mat4::from_translation(mid)), Vec3::Z * 0.01).map(|g| parallax(g.0)) } else { None }.unwrap_or_default();
                let k = *hands * m * Mat4::from_translation(off + Vec3::Z * 0.001);
                let size = ((q[0] - q[1]).length(), (q[1] - q[2]).length());
                // 遮罩跟着镜片走，不跟着分划板走
                let open = (1.19 * aim).min(1.0);
                let slip = [off.x / size.0.max(1e-5), -off.y / size.1.max(1e-5)];
                let v: [FxVertex; 4] = std::array::from_fn(|n| {
                    let mut v = vert(&k, q[n], FULL[n], aim);
                    v.uv[2] = (FULL[n][0] + slip[0] - 0.5) / open + 0.5;
                    v.uv[3] = (FULL[n][1] + slip[1] - 0.5) / open + 0.5;
                    v.flags = 2;
                    v
                });
                paint.fx(texture(tex), Some(texture(&f.mask)), false, &v);
            }
        }
        // 枪口
        let live = muzzles(&pieces, &c);
        let mut mouth = None;
        for p in &live {
            let gone = hidden(p, &c);
            let list = if p.look.muzzles.is_empty() { &p.look.flashes } else { &p.look.muzzles };
            for &i in list.iter().filter(|i| !gone[**i as usize]) {
                mouth.get_or_insert(p.mats[i as usize] * p.look.muzzle(i));
            }
            if busy {
                continue;
            }
            for f in self.flashes.iter().filter(|f| f.off == h.off && f.name.starts_with("muzzle_flash")) {
                let w = match f.name {
                    "muzzle_flash_small" => 1.0,
                    "muzzle_flash_big" => 1.5,
                    "muzzle_flash_big_ex" => 2.5,
                    _ => 1.25,
                };
                let uv = cell(1, 9, f.roll as u32 % 9);
                let a = ease_out(0.6, ((self.now - f.at) / 50.0).clamp(0.0, 1.0) as f32);
                for &i in p.look.flashes.iter().filter(|i| !gone[**i as usize]) {
                    paint.fx(texture("guns/textures/effect/flashes.png"), None, true, &card(&(clip * p.mats[i as usize]), p.look.center(i), w, uv, a));
                }
            }
        }
        let mouth = mouth?;
        for f in self.flashes.iter().filter(|f| f.off == h.off && !f.name.starts_with("muzzle_flash")) {
            attached(paint, &(clip * mouth), f, self.now);
        }
        let p = (pose * mouth).transform_point3(Vec3::ZERO);
        let k = (cam.fov * 0.5).tan() / (cam.hand_fov * 0.5).tan();
        Some(cam.pos + back.transform_point3(Vec3::new(p.x * k, p.y * k, p.z)).as_dvec3())
    }

    /// 别人看到的：hand = 右手（或左手）拿东西的位置 → 相对相机。
    pub fn draw_third(&mut self, paint: &mut Paint, cam: &Cam, hands: [Mat4; 2], light: [f32; 2], cast: bool, seen: bool) {
        let now = self.now;
        for off in [false, true] {
            let Some(h) = (if off { self.off.as_ref() } else { self.main.as_ref() }) else { continue };
            if h.m.st == St::Hidden {
                continue;
            }
            let b = h.b.clone();
            let t = shown(&b.gun().name, if off { "thirdperson_lefthand" } else { "thirdperson_righthand" });
            let m = hands[off as usize] * place(&t, off) * shift(-0.5, -0.5, -0.5) * Mat4::from_translation(CENTER);
            let pieces = assemble(&b, h.look.clone(), h.look.rest.clone());
            let c = h.m.ctx(&b);
            if seen {
                paint.whole(Layer::World, &pieces, &c, &m, light, None);
            }
            if cast {
                paint.whole(Layer::Shadow, &pieces, &c, &m, light, None);
            }
            if !seen {
                continue;
            }
            let clip = cam.clip * m;
            for p in &pieces {
                glow(paint, p, &c, &clip);
            }
            let mut mouth = None;
            for p in muzzles(&pieces, &c) {
                let gone = hidden(p, &c);
                let list = if p.look.muzzles.is_empty() { &p.look.flashes } else { &p.look.muzzles };
                for &i in list.iter().filter(|i| !gone[**i as usize]) {
                    mouth.get_or_insert(p.mats[i as usize] * p.look.muzzle(i));
                }
                for f in self.flashes.iter().filter(|f| f.off == off && f.name.starts_with("muzzle_flash")) {
                    let a = ease_out(0.6, ((now - f.at) / 50.0).clamp(0.0, 1.0) as f32);
                    for &i in p.look.flashes.iter().filter(|i| !gone[**i as usize]) {
                        paint.fx(texture("guns/textures/effect/flashes.png"), None, true, &card(&(clip * p.mats[i as usize]), p.look.center(i), 1.0, cell(1, 9, f.roll as u32 % 9), a));
                    }
                }
            }
            if let Some(q) = mouth {
                for f in self.flashes.iter().filter(|f| f.off == off && !f.name.starts_with("muzzle_flash")) {
                    attached(paint, &(clip * q), f, now);
                }
                self.muzzles[off as usize] = Some(cam.pos + (m * q).transform_point3(Vec3::ZERO).as_dvec3());
            }
        }
    }

    /// 飞着的弹、曳光、爆炸、烟。
    pub fn draw_world(&self, paint: &mut Paint, cam: &Cam, cast: bool, light: impl Fn(DVec3) -> [f32; 2]) {
        let eye = Eye { pos: cam.pos, clip: cam.clip, q: Quat::from_mat4(&cam.view).conjugate() };
        let bright = |p: DVec3| {
            let [s, b] = light(p);
            s.max(b).max(0.1)
        };
        self.fx.draw(self.now, cam.pt, &eye, paint, bright);
        self.printers.draw(paint, cam.pos, cast, |p| light(p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5)));
        for m in &self.missiles {
            let Some(d) = data::named(m.item) else { continue };
            let at = m.pos[0].lerp(m.pos[1], cam.pt as f64);
            let v = m.vel;
            let (ry, rx) = (v.x.atan2(v.z) as f32, v.y.atan2(v.x.hypot(v.z)) as f32);
            let pose = Mat4::from_translation((at - cam.pos).as_vec3()) * Mat4::from_rotation_y(ry) * Mat4::from_rotation_x(std::f32::consts::PI - rx);
            let root = pose * place(&shown(m.item, "ground"), false) * shift(-0.5, -0.5, -0.5);
            solid(paint, Layer::World, d.id, 0, &root, light(at));
            if m.burning() {
                let l = look::look(m.item);
                let nozzle = l.as_ref().and_then(|l| l.model.find("nozzle").map(|b| l.model.bones[b as usize].pivot / 16.0)).unwrap_or_default();
                let p = (root * Mat4::from_translation(CENTER)).transform_point3(nozzle);
                self.fx.plume(paint, &eye, cam.pos + p.as_dvec3(), (-v).as_vec3().normalize_or(Vec3::Y), m.roll);
            }
        }
    }
}

/// RenderUtil.renderQuad 的四个角。
const FULL: [[f32; 2]; 4] = [[1.0, 0.0], [0.0, 0.0], [0.0, 1.0], [1.0, 1.0]];

/// 用自己贴图发光的零件（激光点那些）。
fn glow(paint: &mut Paint, p: &Piece, c: &Ctx, clip: &Mat4) {
    let Some(g) = &p.build.def().gun else { return };
    if g.glows.iter().all(|g| g.texture.is_none()) {
        return;
    }
    let gone = hidden(p, c);
    for g in &g.glows {
        let (Some(t), Some(i)) = (&g.texture, p.look.model.find(&g.bone)) else { continue };
        if gone[i as usize] {
            continue;
        }
        let b = &p.look.model.bones[i as usize];
        let k = *clip * p.mats[i as usize];
        const UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let mut quads = Vec::new();
        for v in p.look.model.vertices[b.first as usize * 4..(b.first + b.quads) as usize * 4].chunks_exact(4) {
            if g.west && v[0].normal.x > -0.5 {
                continue;
            }
            quads.extend(v.iter().zip(UV).map(|(v, uv)| vert(&k, v.pos, uv, 1.0)));
        }
        paint.fx(texture(t), None, true, &quads);
    }
}

/// 枪口喷的火、激光。m：枪口 → 裁剪空间（−Z 朝前）。
fn attached(paint: &mut Paint, m: &Mat4, f: &Flash, now: f64) {
    let ms = now - f.at;
    if f.name == "laser" {
        let o = (f.len * 0.1).clamp(0.01, 1.0);
        let segs = [[0.0, o], [o, f.len - o], [f.len - o, f.len]];
        let roll = -(f.roll + 3.0 * 360.0 * (ms / 200.0) as f32);
        let mut quads = Vec::new();
        for k in 0..2 {
            let m = *m * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_x((k as f32 * 90.0 + roll).to_radians());
            for (i, [a, b]) in segs.into_iter().enumerate() {
                let (u0, u1) = (i as f32 / 3.0, (i + 1) as f32 / 3.0);
                let v = |x: f32, y: f32, u: f32, t: f32| vert(&m, Vec3::new(x, y, 0.0), [u, t], 1.0);
                quads.extend([v(b, 0.4, u1, 1.0), v(a, 0.4, u0, 1.0), v(a, -0.4, u0, 0.0), v(b, -0.4, u1, 0.0)]);
            }
        }
        paint.fx(texture("guns/textures/effect/laser_yellow.png"), None, true, &quads);
        return;
    }
    let (tex, rows, fps, size) = match f.name {
        "laser_muzzle" => ("laser_muzzle", 6, 60.0, 2.0),
        "launcher_muzzle" => ("launcher_muzzle", 8, 70.0, 2.0),
        "javelin_muzzle" => ("launcher_muzzle", 8, 70.0, 4.0),
        _ => return,
    };
    if let Some(uv) = once(rows, rows, fps, ms) {
        let m = *m * Mat4::from_rotation_z(f.roll.to_radians());
        paint.fx(texture(&format!("guns/textures/effect/{tex}.png")), None, true, &card(&m, Vec3::ZERO, size * 0.5, uv, 1.0));
    }
}

/// 默认姿势的一件东西（地上的、展示框里的、飞着的）。root 已经含摆放和 −0.5。
pub fn solid(paint: &mut Paint, layer: Layer, id: world::BlockId, tag: u32, root: &Mat4, light: [f32; 2]) {
    if crate::warborn::is_binocular(id) {
        return crate::warborn::draw_binocular(paint, layer, root, light);
    }
    let Some(d) = data::def(id) else { return };
    let Some(l) = look::look(&d.name) else { return };
    let b = stack::build(&Stack { tag, ..Stack::new(id, 1) });
    let rest = l.rest.clone();
    let pieces = assemble(&b, l, rest);
    let c = Ctx::of(&b);
    paint.whole(layer, &pieces, &c, &(*root * Mat4::from_translation(CENTER)), light, None);
}

/// 有没有立体模型可画。
pub fn is_solid(id: world::BlockId) -> bool {
    data::def(id).is_some_and(|d| d.solid)
}

/// 背着、挂着：侧面朝外，和拿在手里一样大。
pub fn side(id: world::BlockId) -> Mat4 {
    let Some(d) = data::def(id) else { return Mat4::IDENTITY };
    let (f, t) = (shown(&d.name, "fixed"), shown(&d.name, "thirdperson_righthand"));
    Mat4::from_scale(Vec3::splat(t[2].x / f[2].x.max(0.01))) * place(&f, false) * shift(-0.5, -0.5, -0.5)
}

/// 摆放矩阵（含 −0.5）；没写的是原样。
pub fn display(id: world::BlockId, at: &str, left: bool) -> Mat4 {
    data::def(id).map_or(Mat4::IDENTITY, |d| place(&shown(&d.name, at), left)) * shift(-0.5, -0.5, -0.5)
}
