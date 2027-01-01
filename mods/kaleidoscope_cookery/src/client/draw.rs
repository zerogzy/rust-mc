//! 方块实体怎么画（`client/render/block/*`）：锅里的料、汤面、石磨、火腿、桌椅、砧板、茶壶、垃圾桶、茶旗、菜谱、蒸笼；头上的草帽和身上的农夫装。

use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::baked::{BakedRegistrar, StandaloneModel, WorldTexture};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{HumanoidPose, ItemDisplayContext, Light, PartPose, WorldGraphics};
use modapi::client::worn::{WornCtx, WornRegistrar};
use modapi::dir::*;
use modapi::{BlockId, IVec3, Registrar, Stack, reg};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::{Arc, Mutex, PoisonError};

use super::Shared;
use super::boxes::{Boxes, Limb, Move, anim, boxes};
use crate::deco::DYES;
use crate::hand::{Home, num, on};
use crate::table::{NS, st};
use crate::{recipe_item, recipes, trash};

pub fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

pub fn ry(deg: f32) -> Mat4 {
    Mat4::from_rotation_y(deg.to_radians())
}

pub fn rx(deg: f32) -> Mat4 {
    Mat4::from_rotation_x(deg.to_radians())
}

pub fn rz(deg: f32) -> Mat4 {
    Mat4::from_rotation_z(deg.to_radians())
}

pub fn scale(k: f32) -> Mat4 {
    Mat4::from_scale(Vec3::splat(k))
}

/// Direction.get2DDataValue × 90（toYRot）：南 0、西 90、北 180、东 270。
pub fn deg(id: BlockId) -> f32 {
    match facing_of(id) {
        W => 90.0,
        N => 180.0,
        E => 270.0,
        _ => 0.0,
    }
}

/// 实体模型的根：脚底在 1.5 格高处倒过来，再转 180 − 朝向。
fn model(c: &BlockEntityRenderCtx) -> Mat4 {
    c.pose * shift(0.5, 1.5, 0.5) * rz(-180.0) * ry(deg(c.state) - 180.0)
}

/// 每格方块自己的一串随机数。
struct Seq(u64);

impl Seq {
    fn at(p: IVec3) -> Self {
        Self((p.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ p.y as u64)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> f32 {
        (self.next() % n) as f32
    }

    /// 0 到 1。
    fn unit(&mut self) -> f32 {
        self.next() as f32 / (1u64 << 31) as f32
    }
}

/// BlockPos.hashCode。
fn java_hash(p: IVec3) -> i32 {
    p.y.wrapping_add(p.z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(p.x)
}

/// ItemRenderReplacer（`item_render_replacer.json`）：锅里、石磨上有几样东西换个样子画。
#[derive(Clone, Copy)]
struct Swaps {
    honey: StandaloneModel,
    egg: StandaloneModel,
    oil: StandaloneModel,
}

impl Swaps {
    /// 按 `fixed` 摆法画一件。
    fn draw(&self, g: &mut dyn WorldGraphics, s: &Stack, mill: bool, at: Mat4, light: Light) {
        let m = match s.name() {
            "kaleidoscope_cookery:oil_pot" if mill => self.oil,
            "honey_bottle" if !mill => self.honey,
            "egg" if !mill => self.egg,
            "kaleidoscope_cookery:cooked_rice" if !mill => {
                if let Some(rice) = st("rice", 1) {
                    g.item(&rice, ItemDisplayContext::Fixed, at, light);
                }
                return;
            }
            _ => return g.item(s, ItemDisplayContext::Fixed, at, light),
        };
        // 这三个都是 item/generated，它的 fixed 摆法只转 180°
        g.standalone(m, at * ry(180.0) * shift(-0.5, -0.5, -0.5), light);
    }
}

/// PotBlockEntityRender：料平摊在锅里，每样按随机角度转开；盛起来不用碗的菜只画成品。
fn pot(g: &mut dyn WorldGraphics, look: &Swaps, c: &BlockEntityRenderCtx) {
    let done = matches!(c.numbers[0], 2 | 3) && c.data::<Home>().is_none_or(|h| h.vessel.is_empty());
    let list: Vec<Stack> = if done { c.items.get(9).cloned().flatten().into_iter().collect() } else { c.items.iter().take(9).flatten().cloned().collect() };
    let mut r = Seq::at(c.pos);
    let mut m = c.pose * shift(0.5, 0.1, 0.5) * ry(-deg(c.state)) * rx(-90.0) * scale(0.5);
    for (i, s) in list.iter().enumerate() {
        let spin = (90.0 + r.below(90)) * i as f32;
        look.draw(g, s, false, m * rz(-spin), c.light);
        m *= shift(0.0, 0.0, 0.025);
    }
}

/// 汤面：`surface/` 下的模型。
fn stockpot(g: &mut dyn WorldGraphics, look: &Swaps, faces: &HashMap<String, StandaloneModel>, c: &BlockEntityRenderCtx) {
    if on(c.state, "has_lid") {
        return;
    }
    let [status, _, left, soup] = *c.numbers;
    let cook = c.data::<Home>().and_then(|h| recipes::stock_of(h.recipe));
    let named = |t: Option<&String>, or: &'static str| t.and_then(|t| t.rsplit('/').next()).filter(|n| faces.contains_key(*n)).unwrap_or(or).to_owned();
    let (face, tint, y) = match status {
        1 => match soup {
            1 => ("lava".to_owned(), 0xFF_FFFF, 0.38),
            2 => ("water".to_owned(), 0xFF_F2D6, 0.38),
            _ => ("water".to_owned(), 0x3F_76E4, 0.38),
        },
        2 => (named(cook.and_then(|r| r.cooking_texture.as_ref()), "default_cooking"), 0xFF_FFFF, 0.38),
        3 => {
            let max = c.items.get(9).cloned().flatten().map_or(1, |s| s.count.clamp(1, 9)) as f32;
            (named(cook.and_then(|r| r.finished_texture.as_ref()), "default_finished"), 0xFF_FFFF, 0.065 + 0.315 / max * left as f32)
        }
        _ => return,
    };
    if let Some(&m) = faces.get(&face) {
        g.standalone_tinted(m, c.pose * shift(0.0, y, 0.0), c.light, [tint; 2]);
    }
    if status == 3 {
        return;
    }
    // 漂着的料
    let p = c.pos;
    let ms = (c.game_time as f64 + c.partial_tick as f64) * 50.0;
    for (i, s) in c.items.iter().take(9).enumerate() {
        let Some(s) = s else { continue };
        let r = ((p.x as i64 * 31 + p.z as i64 * 17 + p.y as i64) * 7919 + i as i64 * 104_729 + s.id as i64).rem_euclid(1 << 20);
        let k = r as f32;
        let (ox, oz, oy) = (k % 100.0 * 0.002, ((r as f64 + ms) * 5.0e-4).sin() as f32 * 0.2, k % 50.0 * 0.004);
        let yaw = if r % 2 == 0 { -20.0 } else { 20.0 } + k % 10.0;
        let at = c.pose * rx(85.0 + k % 10.0) * scale(0.5) * shift(0.9 + ox, 0.9 + oy, -0.5 + oz) * ry(yaw) * rz(k % 360.0);
        look.draw(g, s, false, at, c.light);
    }
}

/// MillstoneBlockEntityRender：有牲口拉着时磨盘跟着转、碾子滚；磨盘上一圈摆开最多 8 个。
fn mill(g: &mut dyn WorldGraphics, look: &Swaps, t: WorldTexture, c: &BlockEntityRenderCtx) {
    if !reg().is(c.state, "part", "center") {
        return;
    }
    let h = c.data::<Home>().cloned().unwrap_or_default();
    let bound = c.numbers[3] != 0;
    let turn = if bound { 360.0 / if h.speed == 0 { 500 } else { h.speed } as f32 * c.partial_tick } else { 0.0 };
    let rot = (deg(c.state) + h.angle + turn).to_radians();
    boxes("MillstoneModel").draw(g, model(c), t, c.light, &|n| {
        Some(match n {
            "wheel" => [Vec3::new(0.0, -rot, 0.0), Vec3::ZERO],
            "roll" if bound => [Vec3::new(0.0, 0.0, rot), Vec3::ZERO],
            _ => Move::default(),
        })
    });
    let Some(s) = c.items.get(1).cloned().flatten().or(c.items.first().cloned().flatten()) else { return };
    let mut r = Seq::at(c.pos);
    for i in 0..s.count.min(8) {
        let a = i as f32 * 45.0 + r.below(15);
        let at = c.pose * shift(0.5, 0.875, 0.5) * ry(a) * shift(-0.5, 0.0, -0.5) * ry(r.below(20)) * rx(-(80.0 + r.below(20))) * scale(0.65);
        look.draw(g, &s, true, at, c.light);
    }
}

/// ColdCutHamSlicesModel.updateBites：吃了几口藏掉几片（bite1 在 bites < 8 时看得见 … bite8 在 bites < 1 时看得见）。
fn eaten(part: &str, bites: u32) -> bool {
    part.strip_prefix("bite").and_then(|n| n.parse::<u32>().ok()).is_some_and(|i| (1..=8).contains(&i) && bites >= 9 - i)
}

/// 椅子上、桌上铺的地毯。
fn carpet(g: &mut dyn WorldGraphics, models: &HashMap<String, StandaloneModel>, name: String, rot: f32, c: &BlockEntityRenderCtx) {
    if let Some(&m) = models.get(&name) {
        g.standalone(m, c.pose * shift(0.5, 0.0, 0.5) * ry(-rot) * shift(-0.5, 0.0, -0.5), c.light);
    }
}

fn carpet_color(c: &BlockEntityRenderCtx, slot: usize) -> Option<&'static str> {
    c.items.get(slot).cloned().flatten().filter(|_| on(c.state, "has_carpet"))?.name().strip_suffix("_carpet")
}

/// TableBlockEntityRender：桌布，和桌上摆的一到四样。
fn table(g: &mut dyn WorldGraphics, models: &HashMap<String, StandaloneModel>, c: &BlockEntityRenderCtx) {
    let x = reg().is(c.state, "axis", "x");
    if let Some(color) = carpet_color(c, 4) {
        let part = ["single", "left", "middle", "right"][num(c.state, "position").min(3) as usize];
        carpet(g, models, format!("table/{color}_{part}"), if x { 180.0 } else { 270.0 }, c);
    }
    const AT: [&[[f32; 3]]; 4] = [
        &[[0.0, 0.0, 0.0]],
        &[[-0.25, 0.0, 0.1], [0.25, 0.01, -0.1]],
        &[[0.25, 0.0, -0.2], [-0.25, 0.01, 0.0], [0.24, 0.02, 0.2]],
        &[[0.25, 0.0, -0.3], [-0.24, 0.01, -0.1], [0.24, 0.02, 0.1], [-0.25, 0.03, 0.3]],
    ];
    let shown: Vec<Stack> = c.items.iter().take(4).flatten().cloned().collect();
    let Some(layout) = shown.len().checked_sub(1).and_then(|n| AT.get(n)) else { return };
    for (s, o) in shown.iter().zip(*layout) {
        let low = if reg().as_block(s.id).is_some() { 0.25 } else { 0.0 };
        let at = c.pose * shift(0.5, 1.3125, 0.5) * scale(0.65) * ry(if x { 180.0 } else { 90.0 }) * shift(o[0], o[1] - low, o[2]);
        g.item(s, ItemDisplayContext::Fixed, at, c.light);
    }
}

/// 砧板的模型：`<命名空间>:<模型>/<切了几刀>`。
pub type Boards = Arc<Mutex<HashMap<String, StandaloneModel>>>;

/// 登记一个模组自带的 `models/chopping_board/` 下全部模型；`resources` 是它的自带文件。
pub fn add_boards(r: &mut Registrar, boards: &Boards, ns: &str, resources: &[(&str, &[u8])]) {
    let dir = format!("assets/{ns}/models/chopping_board/");
    for path in resources.iter().filter_map(|f| f.0.strip_prefix(&dir)?.strip_suffix(".json")) {
        let m = r.register_standalone_model(&format!("{ns}:chopping_board/{path}"));
        boards.lock().unwrap_or_else(PoisonError::into_inner).insert(format!("{ns}:{path}"), m);
    }
}

/// ChoppingBoardBlockEntityRender：切到第几刀换哪个模型。
fn board(g: &mut dyn WorldGraphics, boards: &Boards, c: &BlockEntityRenderCtx) {
    let Some(r) = c.data::<Home>().and_then(|h| recipes::board_of(h.recipe)) else { return };
    let Some(name) = &r.model else { return };
    let i = c.numbers[0].min(r.count.unwrap_or(4));
    let Some(&m) = boards.lock().unwrap_or_else(PoisonError::into_inner).get(&format!("{name}/{i}")) else { return };
    g.standalone(m, c.pose * shift(0.5, 0.0, 0.5) * ry(deg(c.state)) * shift(-0.5, 0.125, -0.5), c.light);
}

/// BambooTrayBlockEntityRender：四格平铺，一组越多叠越多份（最多 5）。
fn tray(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    const AT: [[f32; 2]; 4] = [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]];
    for (slot, s) in c.items.iter().take(4).enumerate() {
        let Some(s) = s else { continue };
        let copies = if s.count == 1 { 1 } else { 5.min((s.count as usize - 1) / 16 + 2) };
        let mut r = Seq(Seq::at(c.pos).0.wrapping_add(slot as u64 * 31));
        for k in 0..copies {
            let (dx, dz) = ((r.unit() - 0.5) * 0.1, (r.unit() - 0.5) * 0.1);
            let at = c.pose * shift(AT[slot][0] + dx, 0.14 + k as f32 * 0.01 + slot as f32 * 0.005, AT[slot][1] + dz) * rx(90.0) * rz(r.unit() * 360.0) * scale(0.5);
            g.item(s, ItemDisplayContext::Fixed, at, c.light);
        }
    }
}

/// FruitBasketBlockEntityRender：两排各四个，斜靠着。
fn fruit(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let row = c.pose * shift(0.5, 0.0, 0.5) * ry(-deg(c.state)) * shift(-0.4, 0.3, -0.15);
    for i in 0..2 {
        let mut at = row * shift(0.0, 0.0, 0.32 * i as f32);
        for j in 0..4 {
            let k = i * 4 + j;
            let Some(s) = c.items.get(k).cloned().flatten() else { continue };
            at *= shift(0.15, 0.0, 0.0);
            let m = at * shift(0.0, 0.0, if k % 2 == 0 { -0.01 } else { 0.01 }) * ry(-90.0) * rx(30.0) * scale(0.375);
            g.item(&s, ItemDisplayContext::Fixed, m, c.light);
        }
    }
}

/// KitchenwareRacksBlockEntityRender：左右各挂一件，刃朝下斜着。
fn racks(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let at = c.pose * shift(0.5, 0.0, 0.5) * ry(-deg(c.state));
    for (s, x) in c.items.iter().zip([-0.2, 0.2]) {
        if let Some(s) = s {
            g.item(s, ItemDisplayContext::Fixed, at * shift(x, 0.4375, -0.3) * scale(0.75) * rx(-180.0) * ry(25.0) * rz(-45.0), c.light);
        }
    }
}

/// ShawarmaSpitBlockEntityRender：一圈八个，通着电转。
fn spit(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(cooked) = c.items.get(1).cloned().flatten() else { return };
    let s = c.items[0].clone().unwrap_or(cooked);
    let mut at = c.pose;
    if on(c.state, "powered") {
        let ms = ((c.game_time as f64 + c.partial_tick as f64) * 50.0) % 3600.0;
        at = at * shift(0.5, 0.0, 0.5) * ry(ms as f32 / 10.0) * shift(-0.5, 0.0, -0.5);
    }
    at *= shift(0.5, if reg().is(c.state, "half", "upper") { 0.5 } else { 0.875 }, 0.5);
    for i in 0..s.count {
        g.item(&s, ItemDisplayContext::Fixed, at * ry(i as f32 * 45.0) * shift(-0.25, 0.0, -0.25) * scale(0.65), c.light);
    }
}

/// TeapotBlockEntityRender：带架子或者吊链；煮好了还在火上就盖子一跳一跳，每 11 刻重新开始一次。
fn teapot(g: &mut dyn WorldGraphics, t: WorldTexture, c: &BlockEntityRenderCtx) {
    let variant = num(c.state, "variant");
    let boiling = c.numbers[0] == 2 && c.numbers[3] != 0;
    let secs = ((c.game_time as i64 + java_hash(c.pos) as i64).rem_euclid(11) as f32 + c.partial_tick) / 20.0;
    boxes("TeapotModel").draw(g, model(c), t, c.light, &|n| match n {
        "chain" if variant != 2 => None,
        "base" if variant != 1 => None,
        _ if boiling => Some(anim("TeapotAnimation.BOILING").at(n, secs)),
        _ => Some(Move::default()),
    });
}

/// TrashCanBlockEntityRender：放进去、拿出来、摔进去的动画；有人坐在里面时每 61 刻随机换一段探头（TrashCanBlockEntity.clientTick）。
fn trash_can(g: &mut dyn WorldGraphics, app: &Shared, t: WorldTexture, c: &BlockEntityRenderCtx) {
    let now = c.game_time as u16;
    let since = |start: u16| now.wrapping_sub(start) as f32 + c.partial_tick;
    let mut playing: Vec<(&str, f32)> =
        ["TrashCanAnimation.PUT", "TrashCanAnimation.WITHDRAW", "TrashCanAnimation.ENTER"].into_iter().zip(*c.numbers).filter(|x| x.1 != 0).map(|(n, start)| (n, since(start) / 20.0)).collect();
    if c.numbers[2] != 0 && app.lock().hidden.contains(&c.pos) {
        let off = c.game_time as i64 + java_hash(c.pos) as i64;
        let at = off.rem_euclid(61);
        if at <= now.wrapping_sub(c.numbers[2]) as i64 {
            let first = (off - at).wrapping_mul(0x9E37_79B9) >> 7 & 1 == 0;
            playing.push((if first { "TrashCanAnimation.PLAYER1" } else { "TrashCanAnimation.PLAYER2" }, (at as f32 + c.partial_tick) / 20.0));
        }
    }
    boxes("TrashCanModel").draw(g, model(c), t, c.light, &|n| {
        Some(playing.iter().fold(Move::default(), |[r, p], (name, secs)| {
            let [dr, dp] = anim(name).at(n, *secs);
            [r + dr, p + dp]
        }))
    });
}

/// TeaBannerBlockEntityRenderer：立着的、挂墙上的旗杆加底布，再画图案；布按位置错开慢慢飘。
fn banner(g: &mut dyn WorldGraphics, cloth: &[WorldTexture], art: &HashMap<&'static str, WorldTexture>, c: &BlockEntityRenderCtx) {
    let wall = reg().is(c.state, "face", "wall");
    let p = c.pos;
    let phase = (p.x as i64 * 7 + p.y as i64 * 9 + p.z as i64 * 13 + c.game_time as i64).rem_euclid(100) as f32 + c.partial_tick;
    let wave = (-0.0125 + 0.01 * (TAU * phase / 100.0).cos()) * FRAC_PI_2;
    let moved = |n: &str| Some(if matches!(n, "front" | "back") { [Vec3::new(0.0, 0.0, wave), Vec3::ZERO] } else { Move::default() });
    let mut at = model(c);
    if wall {
        at *= ry(-90.0);
    }
    boxes(if wall { "LeftBannerModel" } else { "NormalBannerModel" }).draw(g, at, cloth[trash::color(c.numbers[0])], c.light, &moved);
    if wall {
        at *= shift(-1.0, 3.0, 0.0);
    }
    if let Some(t) = art.get(trash::pattern(c.numbers[1])) {
        boxes("PatternModel").draw(g, at, *t, c.light, &moved);
    }
}

/// RecipeBlockEntityRender：贴着的菜谱上记的那道菜，半大，贴在纸面上。
fn recipe(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(dish) = c.items.first().cloned().flatten().and_then(|s| recipe_item::record(&s)).and_then(|r| r.output.0.first().cloned()) else { return };
    let face = reg().get(c.state, "face").unwrap_or("wall");
    let turns = match face {
        "floor" => 0.0,
        "wall" => 1.0,
        _ => 2.0,
    };
    let yaw = deg(c.state) + if face == "ceiling" { 180.0 } else { 0.0 };
    let flat = if face == "wall" { shift(1.0, 1.25, 0.0) } else { shift(1.0, 0.75, 2.0) };
    let at = c.pose * shift(0.5, 0.5, 0.5) * ry(-yaw) * rx(90.0 - turns * 90.0) * shift(-0.5, -0.5, -0.5) * scale(0.5) * flat;
    g.item(&dish, ItemDisplayContext::Fixed, at, c.light);
}

/// SteamerBlockEntityRender：没盖盖子时一格一个躺着的，2×2 一层。
fn steamer(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    if on(c.state, "has_lid") {
        return;
    }
    for (i, s) in c.items.iter().take(8).enumerate() {
        let Some(s) = s else { continue };
        let (x, y, z) = ((i % 2) as f32 * 0.3 + 0.35, (i / 4) as f32 * 0.5 + 0.25 + (i % 4) as f32 * 0.01, (i / 2 % 2) as f32 * 0.3 + 0.35);
        g.item(s, ItemDisplayContext::Fixed, c.pose * shift(x, y, z) * rx(-90.0) * scale(0.5), c.light);
    }
}

// ---------------- 身上的 ----------------

fn part(root: Mat4, p: &PartPose) -> Mat4 {
    root * Mat4::from_translation(Vec3::new(p.x, p.y, p.z) / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, p.z_rot, p.y_rot, p.x_rot))
}

/// 草帽（StrawHatModel，放大到 1.275）和农夫装（HumanoidArmorLayer：腿用里层那张图，往外胀 0.5，别的胀 1）。
fn worn(g: &mut dyn WorldGraphics, hats: [WorldTexture; 2], farmer: [WorldTexture; 2], c: &WornCtx) {
    let m: &HumanoidPose = c.model;
    let wears = |slot: usize| c.armor[slot].clone().and_then(|s| s.name().strip_prefix(NS));
    let hat = match wears(3) {
        Some("straw_hat") => Some(hats[0]),
        Some("straw_hat_flower") => Some(hats[1]),
        _ => None,
    };
    if let Some(t) = hat.filter(|_| c.head) {
        let sunk = |n: &str| Some(if n == "head" { [Vec3::ZERO, Vec3::new(0.0, -24.0, 0.0)] } else { Move::default() });
        boxes("StrawHatModel").draw(g, part(c.pose, &m.head) * scale(1.275), t, c.light, &sunk);
    }
    if !c.body {
        return;
    }
    let mut draw = |tex: WorldTexture, grow: f32, parts: &[(&PartPose, Limb)]| {
        for (p, limb) in parts {
            Boxes::limb(*limb, grow).draw(g, part(c.pose, p), tex, c.light, &|_| Some(Move::default()));
        }
    };
    if wears(2) == Some("farmer_chest_plate") {
        draw(farmer[0], 1.0, &[(&m.body, Limb::Body), (&m.right_arm, Limb::RightArm), (&m.left_arm, Limb::LeftArm)]);
    }
    if wears(1) == Some("farmer_leggings") {
        draw(farmer[1], 0.5, &[(&m.body, Limb::Body), (&m.right_leg, Limb::RightLeg), (&m.left_leg, Limb::LeftLeg)]);
    }
    if wears(0) == Some("farmer_boots") {
        draw(farmer[0], 1.0, &[(&m.right_leg, Limb::RightLeg), (&m.left_leg, Limb::LeftLeg)]);
    }
}

pub fn register(r: &mut Registrar, app: &Shared) {
    let tex = |r: &mut Registrar, n: &str| r.register_world_texture(&format!("{NS}{n}"));
    let alone = |r: &mut Registrar, n: &str| r.register_standalone_model(&format!("{NS}{n}"));
    let look = Swaps { honey: alone(r, "item/honey"), egg: alone(r, "item/egg"), oil: alone(r, "item/oil_in_millstone") };
    // 一个目录下自带的全部模型，按目录里的路径查
    let dir = |r: &mut Registrar, d: &str| -> HashMap<String, StandaloneModel> {
        let at = format!("assets/kaleidoscope_cookery/models/{d}/");
        crate::RESOURCES.iter().filter_map(|f| f.0.strip_prefix(&at)?.strip_suffix(".json")).map(|n| (n.to_owned(), alone(r, &format!("{d}/{n}")))).collect()
    };

    r.register_block_entity_renderer("kaleidoscope_cookery:pot", move |g, c| pot(g, &look, c));
    let faces = dir(r, "surface");
    r.register_block_entity_renderer("kaleidoscope_cookery:stockpot", move |g, c| stockpot(g, &look, &faces, c));
    let t = tex(r, "block/millstone");
    r.register_block_entity_renderer("kaleidoscope_cookery:millstone", move |g, c| mill(g, &look, t, c));
    let t = tex(r, "block/cold_cut_ham_slices");
    r.register_block_entity_renderer("kaleidoscope_cookery:cold_cut_ham_slices", move |g, c| {
        if reg().is(c.state, "part", "center") {
            let bites = num(c.state, "bites");
            boxes("ColdCutHamSlicesModel").draw(g, model(c), t, c.light, &|n| (!eaten(n, bites)).then(Move::default));
        }
    });
    let carpets = Arc::new(dir(r, "block/carpet"));
    let of = carpets.clone();
    r.register_block_entity_renderer("kaleidoscope_cookery:chair", move |g, c| {
        if let Some(color) = carpet_color(c, 0) {
            carpet(g, &of, format!("chair/{color}"), deg(c.state) + 180.0, c);
        }
    });
    r.register_block_entity_renderer("kaleidoscope_cookery:table", move |g, c| table(g, &carpets, c));
    let boards = app.boards.clone();
    add_boards(r, &boards, crate::MOD.id, crate::RESOURCES);
    r.register_block_entity_renderer("kaleidoscope_cookery:chopping_board", move |g, c| board(g, &boards, c));
    r.register_block_entity_renderer("kaleidoscope_cookery:bamboo_tray", tray);
    r.register_block_entity_renderer("kaleidoscope_cookery:fruit_basket", fruit);
    r.register_block_entity_renderer("kaleidoscope_cookery:kitchenware_racks", racks);
    r.register_block_entity_renderer("kaleidoscope_cookery:shawarma_spit", spit);
    let t = tex(r, "block/teapot");
    r.register_block_entity_renderer("kaleidoscope_cookery:teapot", move |g, c| teapot(g, t, c));
    let (t, me) = (tex(r, "block/trash_can"), app.clone());
    r.register_block_entity_renderer("kaleidoscope_cookery:trash_can", move |g, c| trash_can(g, &me, t, c));
    let cloth: Vec<WorldTexture> = DYES.iter().map(|d| tex(r, &format!("entity/banner/{d}"))).collect();
    let art = trash::PATTERNS.into_iter().chain(["tea"]).map(|n| (n, tex(r, &format!("entity/pattern/{n}")))).collect();
    r.register_block_entity_renderer("kaleidoscope_cookery:tea_banner", move |g, c| banner(g, &cloth, &art, c));
    r.register_block_entity_renderer("kaleidoscope_cookery:recipe_block", recipe);
    r.register_block_entity_renderer("kaleidoscope_cookery:steamer", steamer);

    let hats = ["straw_hat", "straw_hat_flower"].map(|n| tex(r, &format!("models/armor/{n}")));
    let farmer = [1, 2].map(|k| tex(r, &format!("models/armor/farmer_layer_{k}")));
    r.register_worn_layer(move |g, c| worn(g, hats, farmer, c));
}
