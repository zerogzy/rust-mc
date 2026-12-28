//! 画面：老鼠、麻雀、稻草人的模型，牛肚子下的奶桶，动物头顶的饥饿值，笼子里的鸡和鸡笼界面。
// 照抄 Farmers Dislikes（农夫琐事2）client/model/*.java、client/renderer/*.java、mixin/client/LivingEntityRendererMixin.java

mod clips;
mod model;

use crate::animals::{self, pail_of};
use crate::util::{facing, is, num, vec};
use crate::{bucket, cage};
use clips::*;
use model::{part, play};
use modapi::client::{ClientRegistrar, GuiGraphics};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::event::ClientEvents;
use modapi::client::geometry::{SubmitCustomGeometry, SubmitGeometry};
use modapi::client::menu::{MenuEntity, MenuScreen, MenuView};
use modapi::client::model::{ModelLayerLocation, ModelPart};
use modapi::client::render::WorldGraphics;
use modapi::{DVec3, EntityKey, IVec3, Identifier, Kind, Mat4, Mob, Prio, Registrar, Vec3, mob_flag as flag, reg};
use std::f32::consts::FRAC_PI_2;
use std::sync::{Mutex, MutexGuard, PoisonError};

const ID: &str = "farmers_dislikes";

fn id(path: &str) -> Identifier {
    Identifier::of(ID, path).expect("名字都合法")
}

/// 麻雀在干什么。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bird {
    /// 啄了几刻；None = 没在啄。
    peck: Option<f32>,
    fly: bool,
}

struct Model {
    name: &'static str,
    root: ModelPart,
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

impl EntityModel for Model {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }

    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let (pos, speed) = (s.walk_animation_pos, s.walk_animation_speed);
        let (yaw, pitch) = (s.y_rot.clamp(-45.0, 45.0).to_radians(), s.x_rot.clamp(-30.0, 30.0).to_radians());
        let r = &mut self.root;
        match self.name {
            "rat" => {
                if speed > 0.02 {
                    play(r, &RAT_RUN, pos * 0.05, (speed * 2.5).min(1.0));
                } else {
                    play(r, &RAT_IDLE, s.age_in_ticks / 20.0, 1.0);
                }
                if let Some(p) = part(r, "head") {
                    p.x_rot += pitch * 0.5;
                    p.y_rot += yaw;
                }
            }
            "sparrow" => {
                let bird = s.data.get::<Bird>().copied().unwrap_or_default();
                if let Some(t) = bird.peck {
                    play(r, &SPARROW_PECK, t / 20.0, 1.0);
                } else if bird.fly {
                    play(r, &SPARROW_FLY, s.age_in_ticks / 20.0, 1.0);
                } else if speed > 0.02 {
                    play(r, &SPARROW_WALK, pos * 0.05 * 1.5, speed.min(1.0));
                } else {
                    play(r, &SPARROW_IDLE, s.age_in_ticks / 20.0, 1.0);
                }
                let t = yaw / 45f32.to_radians();
                let curve = |n: f32, c: f32, q: f32| if t < 0.0 { mix(c, n, -t) } else { mix(c, q, t) };
                let mut add = |name: &str, x: f32, y: f32, roll: f32, z: f32| {
                    if let Some(p) = part(r, name) {
                        (p.x_rot, p.y_rot, p.z_rot, p.z) = (p.x_rot + x, p.y_rot + y, p.z_rot + roll, p.z + z);
                    }
                };
                add("bird", pitch * 0.08, yaw * 0.18, 0.0, 0.0);
                add("head", pitch * 0.27, yaw * 0.82, 0.0, 0.0);
                add("tail", 0.0, -yaw * 0.08, 0.0, 0.0);
                add("body", 0.0, 0.0, curve(-5.0, 2.375, 9.75).to_radians(), 0.0);
                add("left_wing", 0.0, 0.0, 0.0, -1.0);
                add("right_wing", 0.0, 0.0, 0.0, curve(-1.0, -0.5, 0.0));
                add("left_leg", 0.0, 0.0, 0.0, curve(-0.425, 0.0, 0.0));
                add("right_leg", 0.0, 0.0, 0.0, curve(0.0, 0.0, -0.3));
            }
            _ => {}
        }
    }
}

struct Renderer(Model);

impl Renderer {
    fn new(name: &'static str, ctx: &mut EntityRendererContext) -> Result<Self, String> {
        Ok(Self(Model { name, root: ctx.bake_layer(&layer(name))? }))
    }
}

impl EntityRenderer for Renderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![id(&format!("textures/entity/{}.png", self.0.name))]
    }

    fn extract_render_state(&mut self, m: &Mob, state: &mut LivingEntityRenderState, pt: f32) {
        if self.0.name == "sparrow" {
            let peck = (m.peck > 0).then(|| (60.0 - m.peck as f32 + pt).max(0.0));
            state.data.set(Bird { peck, fly: m.has(flag::FLY) });
        }
    }

    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        id(&format!("textures/entity/{}.png", self.0.name))
    }

    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.0
    }

    fn shadow_radius(&self) -> f32 {
        0.2
    }
}

fn layer(name: &str) -> ModelLayerLocation {
    ModelLayerLocation::new(id(name), "main")
}

// ---------------------------------------------------------------- 奶桶、头顶的字

/// 踢翻的桶洒一地奶（MilkingBucketRenderer），100 刻干掉。
fn pail(g: &mut dyn WorldGraphics, m: &Mob, at: Vec3, pt: f32, light: [f32; 2]) {
    let p = pail_of(m);
    let base = Mat4::from_translation(at);
    let mut tip = Mat4::IDENTITY;
    if p.spilt > 0 {
        let alpha = (1.0 - (p.spilt as f32 + pt) / 100.0).clamp(0.0, 1.0) * 0.85;
        // 单色的面不看光照，自己按这一格的亮度压暗
        let c = light[0].max(light[1]).max(0.1);
        const SPILL: [[f32; 4]; 6] =
            [[-0.3, -0.6, 0.25, -0.42], [-0.56, -0.42, 0.4, -0.24], [-0.7, -0.24, 0.57, 0.05], [-0.6, 0.05, 0.63, 0.25], [-0.42, 0.25, 0.49, 0.44], [-0.2, 0.44, 0.26, 0.6]];
        if alpha > 0.0 {
            for [x0, z0, x1, z1] in SPILL {
                g.quad([(x0, z0), (x0, z1), (x1, z1), (x1, z0)].map(|(x, z)| at + Vec3::new(x, 0.012, z)), [c, c, c * 0.97, alpha]);
            }
        }
        let y = |v| Mat4::from_translation(Vec3::Y * v);
        tip = y(0.25) * Mat4::from_rotation_z(FRAC_PI_2) * y(-0.25);
    }
    g.block(bucket::placed_id("milk", p.milk as u32), base * tip * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5)), light);
}

/// 多饿：空腹、有点饿、正常、饱。
fn band(food: u32, full: u32) -> usize {
    (food * 5 > full) as usize + (food * 2 > full) as usize + (food * 5 > full * 4) as usize
}

const COLORS: [u32; 4] = [0xFFFF_5555, 0xFFFF_FF55, 0xFFFF_FFFF, 0xFF55_FF55];

/// 头顶的饥饿值：拿着它爱吃的，或者准星指着它，12 格内才有（LivingEntityRendererMixin）。
fn hunger(ev: &mut SubmitGeometry, m: &Mob, at: Vec3) {
    let likes = || ev.held.iter().flatten().any(|h| m.kind.spec().food.contains(&h.name()));
    if m.pos.distance_squared(ev.player.pos) > 144.0 || m.id != ev.aimed && !likes() {
        return;
    }
    let c = animals::seen(m);
    let (food, full, left) = (c.food as u32, animals::full(m.kind) as u32, animals::milk_left(m));
    let key = match m.kind {
        Kind::Cow if left > 0 => "hunger_milk_ready_numeric",
        Kind::Cow if c.milk > 0 => "hunger_milk_cooldown_numeric",
        Kind::Cow => "hunger_milk_needs_feeding_numeric",
        _ => "hunger_numeric",
    };
    let g = &mut *ev.graphics;
    let mut s = g.translate(&format!("farmers_dislikes.gui.{key}"), &[&food.to_string(), &full.to_string(), &left.to_string()]);
    let body = if animals::robust(m) {
        Some("robust")
    } else if animals::thin(m) {
        Some("underweight")
    } else {
        None
    };
    if let Some(k) = body {
        s += " · ";
        s += &g.translate(&format!("farmers_dislikes.gui.body_condition.{k}"), &[]);
    }
    let w = g.text_width(&s) as f32;
    let x = -(w / 2.0).floor();
    // 正对镜头：像素坐标，y 朝下
    let back = -ev.look.normalize_or(Vec3::Z);
    let right = Vec3::Y.cross(back).normalize_or(Vec3::X);
    let k = 0.025;
    let at = at + Vec3::Y * (m.height() as f32 + 0.5);
    let pose = Mat4::from_cols((right * k).extend(0.0), (-back.cross(right) * k).extend(0.0), (back * k).extend(0.0), at.extend(1.0));
    let q = [(x - 1.0, -1.0), (x - 1.0, 9.0), (x + w + 1.0, 9.0), (x + w + 1.0, -1.0)];
    g.quad(q.map(|(x, y)| pose.transform_point3(Vec3::new(x, y, 0.0))), [0.0, 0.0, 0.0, 0.25]);
    g.text(&s, pose * Mat4::from_translation(Vec3::Z * 0.3), COLORS[band(food, full)]);
}

/// 准星指着的蜂箱（在哪、几格蜜）。
static HIVE: Mutex<Option<(IVec3, u32)>> = Mutex::new(None);

fn hive() -> MutexGuard<'static, Option<(IVec3, u32)>> {
    HIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// 指着蜂箱时准星下面的三行（BeeHiveTargetHudMixin）。
fn hive_care(g: &mut dyn GuiGraphics) {
    let Some((p, honey)) = *hive() else { return };
    let [bees, ration] = animals::care_of(p);
    let y = g.gui_height() / 2 + 14;
    let hunger = COLORS[band(ration, animals::RATION as u32)];
    for (k, (key, n, c)) in [("bee_count", bees, COLORS[2]), ("bee_honey", honey, COLORS[2]), ("bee_colony_hunger", ration, hunger)].into_iter().enumerate() {
        let s = g.translate(&format!("farmers_dislikes.gui.{key}"), &[&n.to_string()]);
        let x = (g.gui_width() - g.text_width(&s)) / 2;
        g.text(&s, x, y + k as i32 * 12, c, true);
    }
}

fn draw(ev: &mut SubmitGeometry) {
    *hive() = ev.hit.filter(|(p, id)| animals::managed(*id) && (p.as_dvec3() + 0.5).distance_squared(ev.player.pos) <= 144.0).map(|(p, id)| (p, num(id, "honey_level")));
    for m in ev.mobs {
        if m.kind != animals::pail() && !animals::farm(m.kind) || m.pos.distance_squared(ev.camera) > 64.0 * 64.0 {
            continue;
        }
        let p = m.at(ev.partial_tick as f64);
        let at = (p - ev.camera).as_vec3();
        if m.kind == animals::pail() {
            let light = (ev.light)((p + DVec3::Y * 0.3).floor().as_ivec3());
            pail(ev.graphics, m, at, ev.partial_tick, light);
        } else if animals::kept(m) && m.alive() {
            hunger(ev, m, at);
        }
    }
}

// ---------------------------------------------------------------- 鸡笼

/// 笼子里的鸡：站着不动的一只。
fn caged(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    if !is(c.state, cage::CAGE) || !reg().is(c.state, "occupied", "true") {
        return;
    }
    let d = vec(facing(c.state));
    let yaw = (-d.x as f32).atan2(d.z as f32).to_degrees();
    let mut m = Mob::default();
    (m.kind, m.id, m.on_ground, m.peck, m.health) = (Kind::Chicken, c.pos.x as u32 ^ c.pos.z as u32, true, 200, 4.0);
    m.stand = 1.0; // 鸡不会立起来，借来表示在笼里：Better Animal Models 的比原版的高，要缩小一点
    (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
    g.entity(&m, c.pose * Mat4::from_translation(Vec3::new(0.5, 0.125, 0.5)));
}

fn occupied(v: &MenuView) -> bool {
    v.data::<cage::Hen>().is_some_and(|h| h.health > 0)
}

/// 鸡笼界面（ChickenCageScreen）：盖掉背景图里的旧格子，自己画三个格子和名字；跟着鼠标转的鸡、饿不饿。
fn labels(g: &mut dyn GuiGraphics, v: &MenuView) {
    g.fill(v.left + 15, v.top + 17, v.left + 115, v.top + 50, 0xFFC6_C6C6);
    for k in 0..3 {
        // drawSlot
        let (x, y) = (v.left + 24 + k * 36, v.top + 31);
        g.fill(x - 1, y - 1, x + 17, y + 17, 0xFF37_3737);
        g.fill(x, y, x + 17, y + 17, 0xFFFF_FFFF);
        g.fill(x, y, x + 16, y + 16, 0xFF8B_8B8B);
    }
    for (k, key) in ["feed", "egg", "dung"].into_iter().enumerate() {
        let s = g.translate(&format!("farmers_dislikes.gui.cage_{key}_slot"), &[]);
        let w = g.text_width(&s);
        g.text(&s, v.left + 32 + k as i32 * 36 - w / 2, v.top + 20, 0xFFFF_FFFF, true);
    }
    if let Some(h) = v.data::<cage::Hen>().filter(|h| h.health > 0) {
        let b = band(h.food as u32, cage::FULL as u32);
        let s = g.translate(&format!("farmers_dislikes.gui.hunger_{}", ["empty", "hungry", "normal", "full"][b]), &[]);
        g.text(&s, v.left + 8, v.top + 50, COLORS[b], true);
    }
}

pub fn cage_screen(s: MenuScreen) -> MenuScreen {
    s.extract_labels(labels).entity(MenuEntity { kind: Kind::Chicken, at: [108, 0, 66, 62], size: 29, show: occupied })
}

pub fn register(r: &mut Registrar, mobs: [(&'static str, EntityKey); 3]) {
    for (name, key) in mobs {
        r.register_layer_definition(layer(name), move || model::layer(name));
        r.register_entity_renderer(key, move |ctx| Ok(Box::new(Renderer::new(name, ctx)?)));
    }
    r.on_client::<SubmitCustomGeometry>(Prio::Normal, draw);
    r.register_layer_above(modapi::client::FOOD_LEVEL, "farmers_dislikes:hive_care", |g, _| hive_care(g));
    r.register_block_entity_renderer(cage::CAGE, caged);
}
