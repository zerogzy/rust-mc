//! 模组生物的模型、贴图和每帧姿势（openspec 变更 mod-entities，design.md D10）。
//!
//! `Herd::load` 在内置模型和图集读完以后调 [`ModMobs::load`]：烘焙登记的层（面接在顶点数组后面）、造渲染器、把声明的贴图
//! 从模组 jar 读进图集下面。`Herd::frame` 遇到模组种类时交给 [`ModMobs::push`] 填渲染状态、摆姿势、写零件矩阵，
//! 循环完了 [`ModMobs::flush`] 把这一帧的实例和绘制接进 `MobFrame`。
//!
//! | 这里 | 照的原件（26.3） |
//! |---|---|
//! | [`render_state`] | `LivingEntityRenderer.extractRenderState`、`EntityRenderer.extractRenderState`（试点用到的字段） |
//! | [`root_matrix`] | `LivingEntityRenderer.submit`、`setupRotations` |
//! | [`part_matrices`] | `ModelPart.translateAndRotate`（深度优先，子零件接在父零件后面） |
//! | [`ModMobs::load`] | `EntityRenderers.createEntityRenderers`、NeoForge `ClientHooks.registerLayerDefinition` |

use gfx::{MobDraw, MobFrame, MobInstance};
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::Identifier;
use modapi::client::entity::{EntityModel, EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::{ModelLayerLocation, ModelPart};
use sim::mob::{Kind, Mob, flag};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

// 场景测试（mod-entities design.md D14）。声明放在这里不放 main.rs：main.rs 是几个会话都改的文件，帮手会话不碰（D16）。
#[cfg(test)]
#[path = "scenario_entity_rendering.rs"]
mod scenario_entity_rendering;
#[cfg(test)]
#[path = "scenario_entity_pose.rs"]
mod scenario_entity_pose;

#[cfg(test)]
#[path = "scenario_vanilla_animal_models.rs"]
mod scenario_vanilla_animal_models;
#[cfg(test)]
#[path = "scenario_better_animal_models.rs"]
mod scenario_better_animal_models;
#[cfg(test)]
#[path = "scenario_better_animals_plus.rs"]
mod scenario_better_animals_plus;
#[cfg(test)]
#[path = "scenario_vanilla_extra.rs"]
mod scenario_vanilla_extra;
#[cfg(test)]
#[path = "scenario_vanilla_extra_banners.rs"]
mod scenario_vanilla_extra_banners;

/// 一个层最多多少个零件（含根）：顶点里骨头号只占一个字节。
pub const MAX_JOINTS: usize = 256;

/// 加载好的模组生物：渲染器、层的面范围、贴图在图集里的位置。
pub struct ModMobs {
    layers: Vec<Layer>,
    entries: Vec<Entry>,
    /// 种类编号 → 第几个渲染器。
    by_kind: Vec<Option<usize>>,
    /// 声明过的贴图在图集里的位置（读不到的指向紫黑格子）。
    textures: HashMap<Identifier, [f32; 2]>,
    /// 图集里每块（紫黑格子也算）的位置和大小。
    sizes: Vec<([f32; 2], [u32; 2])>,
    /// 紫黑格子的位置（有读不到的贴图、渲染器一张贴图都没声明时才有）。
    missing: Option<[f32; 2]>,
    /// 只警告一次的事（回答了没声明的贴图、模型对不上层）。
    warned: HashSet<String>,
    mats: Vec<Mat4>,
}

/// [`ModMobs::still`] 摆好的一只：面的范围、贴图在图集里的位置和大小、整只的摆放（不含位置和朝向）、骨头。
pub struct Still {
    pub quads: std::ops::Range<u32>,
    pub uv: [f32; 2],
    pub size: [u32; 2],
    pub root: Mat4,
    pub bones: Vec<Mat4>,
}

/// 一个登记的层：烘焙结果和它的面在顶点数组里的范围、这一帧的实例。
struct Layer {
    at: ModelLayerLocation,
    root: ModelPart,
    first_quad: u32,
    quads: u32,
    /// 第几个下标 = 是那一只的第几层（身体是 0）；每份是 [近的（也投影子）, 远的]。
    buckets: Vec<[Vec<MobInstance>; 2]>,
}

/// 一个渲染器和它声明的贴图、见过的模型（根零件的地址 → 第几个层）。
struct Entry {
    entity: Identifier,
    renderer: Box<dyn EntityRenderer>,
    textures: Vec<Identifier>,
    models: Vec<(usize, Option<usize>)>,
}

impl ModMobs {
    /// 烘焙、造渲染器、读贴图。`vertices` 是内置模型的面（往后接），`skin` 是内置图集（宽不变、往下长）。
    /// 要的层没登记、层里的零件多于 255 个时返回错误（带层名和类型全名）。注册了类型却没有渲染器的，写一条含类型全名的警告。
    /// 读不到的贴图写一条含贴图名的警告，用 16×16 的紫黑格子代替。
    /// `jar` 是原版的 jar（带着资源包），`minecraft` 命名空间的贴图从那里读。
    pub fn load(content: &EntityRenderContent, vertices: &mut Vec<u8>, skin: &mut gfx::Skin, mut jar: Option<&mut assets::Jar>) -> Result<Self, String> {
        // 1. 每个登记的层（同名取最后登记的）烘焙一次，面接在后面
        let mut layers: Vec<Layer> = Vec::new();
        let mut parts = Vec::new();
        for (at, _) in &content.layers {
            if layers.iter().any(|l| l.at == *at) {
                continue;
            }
            let def = content.layer(at).expect("刚从表里取的层名")();
            let baked = def.bake();
            let first_quad = (vertices.len() / 96) as u32;
            vertices.extend_from_slice(&baked.faces);
            parts.push(baked.parts);
            layers.push(Layer { at: *at, root: baked.root, first_quad, quads: (baked.faces.len() / 96) as u32, buckets: Vec::new() });
        }
        // 2. 每个类型（同类型取最后登记的）造渲染器（EntityRenderers.createEntityRenderers）
        let mut entries: Vec<Entry> = Vec::new();
        let mut by_kind = vec![None; Kind::count()];
        for (ty, _) in &content.renderers {
            let Some(slot) = by_kind.get_mut(ty.kind.index()) else { continue }; // 注册失败的 EntityKey::NONE
            if slot.is_some() {
                continue;
            }
            let factory = content.renderer(*ty).expect("刚从表里取的类型");
            let used = RefCell::new(Vec::new());
            let lookup = |at: &ModelLayerLocation| {
                used.borrow_mut().push(*at);
                content.layer(at).map(|f| f())
            };
            let mut ctx = EntityRendererContext::new(&lookup, ty.id);
            let renderer = factory(&mut ctx).map_err(|e| format!("造类型 {} 的渲染器失败：{e}", ty.id))?;
            for at in used.borrow().iter() {
                if let Some(i) = layers.iter().position(|l| l.at == *at)
                    && parts[i] > MAX_JOINTS
                {
                    return Err(format!("模型层 {at} 有 {} 个零件，多于 {} 个（类型 {} 的渲染器要用它）", parts[i] - 1, MAX_JOINTS - 1, ty.id));
                }
            }
            *slot = Some(entries.len());
            let textures = renderer.textures();
            entries.push(Entry { entity: ty.id, renderer, textures, models: Vec::new() });
        }
        for t in sim::mob::types::all() {
            if by_kind.get(t.kind.index()).is_none_or(|e| e.is_none()) {
                world::log::warn(format!("实体类型 {} 没有登记渲染器，这种生物画不出来", t.id));
            }
        }
        // 3. 声明的贴图从模组 jar 读进图集下面；读不到的共用一块紫黑格子
        let mut images: Vec<(Identifier, Option<assets::Rgba>)> = Vec::new();
        for id in entries.iter().flat_map(|e| e.textures.iter()) {
            if images.iter().any(|i| i.0 == *id) {
                continue;
            }
            let img = read_texture(*id, skin.width, jar.as_deref_mut());
            if img.is_none() {
                world::log::warn(format!("模组生物的贴图 {id} 读不到（jar 不在、文件不在或解不开），用紫黑格子代替"));
            }
            images.push((*id, img));
        }
        let need_missing = images.iter().any(|i| i.1.is_none()) || entries.iter().any(|e| e.textures.is_empty());
        let mut atlas = Shelf { width: skin.width, top: skin.height, x: 0, y: skin.height, row: 0, blits: Vec::new() };
        let missing = need_missing.then(|| atlas.place(missing_texture()));
        let mut textures = HashMap::new();
        for (id, img) in images {
            let at = match img {
                Some(img) => atlas.place(img),
                None => missing.expect("有读不到的就放了格子"),
            };
            textures.insert(id, at);
        }
        let sizes = atlas.blits.iter().map(|(x, y, img)| ([*x as f32, *y as f32], [img.width, img.height])).collect();
        atlas.apply(skin);
        Ok(Self { layers, entries, by_kind, textures, sizes, missing, warned: HashSet::new(), mats: Vec::new() })
    }

    /// 单独摆一只（界面里的小像），只要身体那一层。两帧之间调：借用桶，用完清空。没有渲染器时是 None。
    pub fn still(&mut self, m: &Mob, clock: f32) -> Option<Still> {
        let mut bones = Vec::new();
        // 界面里的只要模型
        let mut verts = Default::default();
        let mut world = crate::modworld::ModWorld { verts: &mut verts, mode: crate::modworld::Mode::Layer, cam_pos: glam::DVec3::ZERO };
        self.push(m, Vec3::ZERO, Some(Mat4::IDENTITY), 0.0, clock, false, [1.0; 2], &mut bones, &mut world);
        let mat = |r: &gfx::mobs::Rows| Mat4::from_cols_array_2d(&[r[0], r[1], r[2], [0.0, 0.0, 0.0, 1.0]]).transpose();
        let mut out = None;
        for l in &mut self.layers {
            // 身体最先画，骨头从 0 开始
            if let Some(i) = l.buckets.first().and_then(|b| b[1].iter().find(|i| i.info[0] == 0)) {
                let size = self.sizes.iter().find(|s| s.0 == i.uv).map_or([16; 2], |s| s.1);
                out = Some(Still { quads: l.first_quad..l.first_quad + l.quads, uv: i.uv, size, root: mat(&i.root), bones: bones.iter().map(mat).collect() });
            }
            l.buckets.iter_mut().flatten().for_each(Vec::clear);
        }
        out
    }

    /// 加载出来的层的面数（每个面 4 个顶点）；没有这个层时是 None。
    #[allow(dead_code)] // 场景测试用
    pub fn layer_quads(&self, at: &ModelLayerLocation) -> Option<u32> {
        self.layers.iter().find(|l| l.at == *at).map(|l| l.quads)
    }

    /// 贴图在图集里的左上角（像素）；没声明过的是 None。读不到的贴图指向紫黑格子那块。
    #[allow(dead_code)] // 场景测试用
    pub fn texture_at(&self, id: Identifier) -> Option<[f32; 2]> {
        self.textures.get(&id).copied()
    }

    /// 图集里每块的位置和大小，紫黑格子也算。
    #[cfg(test)]
    pub fn sizes(&self) -> &[([f32; 2], [u32; 2])] {
        &self.sizes
    }

    /// 这个种类有没有渲染器。
    pub fn has_renderer(&self, kind: sim::mob::Kind) -> bool {
        self.by_kind.get(kind.index()).is_some_and(|e| e.is_some())
    }

    /// 画一只模组生物：填渲染状态 → 选模型 → 还原 → `setup_anim` → 零件矩阵写进 `bones` → 实例进这个层的桶。
    /// `rel` 是它相对相机的位置，`place` 是被抱着时的摆放矩阵（代替挪到位置、转身体），`near` 是要不要投影子，
    /// `light` 是天空光、方块光（0..1）；不是整张模型的层（手里的东西）画进 `verts`。返回放了几个实例（没有渲染器、模型对不上层时是 0）。
    #[allow(clippy::too_many_arguments)]
    pub fn push(&mut self, m: &Mob, rel: glam::Vec3, place: Option<Mat4>, pt: f32, clock: f32, near: bool, light: [f32; 2], bones: &mut Vec<gfx::mobs::Rows>, verts: &mut crate::modworld::ModWorld) -> usize {
        let Some(&Some(ei)) = self.by_kind.get(m.kind.index()) else { return 0 };
        let Self { layers, entries, textures, missing, warned, mats, .. } = self;
        let e = &mut entries[ei];
        let mut state = render_state(m, pt, clock);
        // 子类的 extractRenderState（mod-entity-ai design.md D10）
        e.renderer.extract_render_state(m, &mut state, pt);
        // getTextureLocation：回答了没声明的贴图时用声明的第一张，同一个名字只警告一次
        let tex = e.renderer.get_texture_location(&state);
        let tex = if e.textures.contains(&tex) {
            tex
        } else {
            if warned.insert(format!("贴图 {tex}")) {
                world::log::warn(format!("类型 {} 的渲染器回答了没声明过的贴图 {tex}，改用它声明的第一张", e.entity));
            }
            e.textures.first().copied().unwrap_or(tex)
        };
        // OverlayTexture：红的那半张不管白的；白分 15 级，最多盖住四分之三。负的是变白
        let white = (e.renderer.white_overlay_progress(&state).clamp(0.0, 1.0) * 15.0).floor() / 15.0 * 0.75;
        let red = if state.has_red_overlay { 0.3 } else { -white };
        let base = setup_matrix(m, &state, rel, place) * e.renderer.setup_rotations(&state) * flip_matrix();
        let whole = rows(&base);
        let light = [light[0], e.renderer.block_light_level(&state, light[1] * 15.0) / 15.0];
        let Entry { entity, renderer, models, .. } = e;
        let mut count = 0;
        // 画一遍：摆姿势、写骨头、实例进这个层的桶。身体和外加的层（羊毛、项圈）都走这里
        let mut put = |model: &mut dyn EntityModel, tex: Identifier, color: [f32; 3], glow: bool| {
            let Some(uv) = textures.get(&tex).copied().or(*missing) else { return };
            // EntityModel.setupAnim 开头的 resetPose：所有零件回到初始姿势
            model.root_mut().reset_all();
            model.setup_anim(&state);
            let root = model.root();
            let addr = root as *const ModelPart as usize;
            let li = match models.iter().find(|x| x.0 == addr) {
                Some(x) => x.1,
                None => {
                    let li = layers.iter().position(|l| same_shape(&l.root, root));
                    models.push((addr, li));
                    li
                }
            };
            let Some(li) = li else {
                if warned.insert(format!("模型 {entity}")) {
                    world::log::warn(format!("类型 {entity} 的渲染器给的模型对不上任何登记的模型层，画不出来"));
                }
                return;
            };
            mats.clear();
            part_matrices(root, mats);
            if bones.len() + mats.len() > gfx::MAX_BONES {
                return;
            }
            let first_bone = bones.len() as u32;
            bones.extend(mats.iter().map(rows));
            // 盔甲层贴图宽 64，幼体高 64，成体高 32。
            let effect = if model.armor_foil() { 2 + state.is_baby as u32 } else { glow as u32 };
            let inst = MobInstance { root: whole, uv, light, tint: [color[0], color[1], color[2], red], info: [first_bone, effect, 0, 0] };
            let buckets = &mut layers[li].buckets;
            if buckets.len() <= count {
                buckets.resize_with(count + 1, Default::default);
            }
            buckets[count][!near as usize].push(inst);
            count += 1;
        };
        let tint = renderer.model_tint(&state);
        put(renderer.model(&state), tex, tint, false);
        renderer.submit_layers(&state, &mut |model, tex, color| put(model, tex, color, false));
        if let Some(eyes) = renderer.eyes_layer(&state) {
            put(renderer.model(&state), eyes, [1.0; 3], true);
        }
        crate::gui::held_by(m.using_item(), || renderer.submit_custom(&state, verts, base, light));
        count
    }

    /// 把这一帧放进桶里的实例接进 `out`（近的也进阴影），然后清空桶。先画所有的身体，再画第一层、第二层：贴在一起的几层是后画的
    /// 盖住先画的，结果和原版 `renderColoredCutoutModel` 写 `order` 一样。同是第几层、又是同一个模型的合成一次绘制。
    pub fn flush(&mut self, out: &mut MobFrame) {
        let deepest = self.layers.iter().map(|l| l.buckets.len()).max().unwrap_or(0);
        for order in 0..deepest {
            for l in &mut self.layers {
                let Some([near, far]) = l.buckets.get_mut(order).filter(|b| !b.iter().all(Vec::is_empty)) else { continue };
                let first = out.mobs.len() as u32;
                out.mobs.extend_from_slice(near);
                out.mobs.extend_from_slice(far);
                let draw = MobDraw { name: "", first_quad: l.first_quad, quads: l.quads, first, count: (near.len() + far.len()) as u32 };
                out.draws.push(draw);
                if !near.is_empty() {
                    out.casters.push(MobDraw { count: near.len() as u32, ..draw });
                }
                near.clear();
                far.clear();
            }
        }
    }
}

/// 两棵零件树是不是同一个层烘焙出来的：初始姿势、方块、子零件（名字和顺序）都一样。骨头号按树的形状编，形状一样面就能共用。
fn same_shape(a: &ModelPart, b: &ModelPart) -> bool {
    a.initial_pose() == b.initial_pose()
        && a.cubes == b.cubes
        && a.children().len() == b.children().len()
        && a.children().iter().zip(b.children()).all(|(x, y)| x.0 == y.0 && same_shape(&x.1, &y.1))
}

/// 从这个命名空间的模组 jar（`minecraft` 的从原版 jar）读 `assets/<ns>/<路径>` 并解码；读不到、解不开、比图集还宽时是 None。
fn read_texture(id: Identifier, max_width: u32, jar: Option<&mut assets::Jar>) -> Option<assets::Rgba> {
    let name = format!("assets/{}/{}", id.namespace(), id.path());
    let bytes = if id.namespace() == "minecraft" { jar?.read(&name).ok()? } else { modjar::get().read(id.namespace(), &name)? };
    assets::decode_png(&bytes).ok().filter(|img| img.width <= max_width && img.width > 0 && img.height > 0)
}

/// 原版的缺失贴图：16×16，8×8 的紫（#F800F8）黑格子。
fn missing_texture() -> assets::Rgba {
    let mut pixels = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            pixels.extend(if (x < 8) != (y < 8) { [0, 0, 0, 255] } else { [0xF8, 0, 0xF8, 255] });
        }
    }
    assets::Rgba { width: 16, height: 16, pixels }
}

/// 往图集下面一行一行摆贴图（宽不变，往下长）。
struct Shelf {
    width: u32,
    top: u32,
    x: u32,
    y: u32,
    row: u32,
    blits: Vec<(u32, u32, assets::Rgba)>,
}

impl Shelf {
    fn place(&mut self, img: assets::Rgba) -> [f32; 2] {
        if self.x + img.width > self.width {
            (self.x, self.y, self.row) = (0, self.y + self.row, 0);
        }
        let at = [self.x as f32, self.y as f32];
        self.x += img.width;
        self.row = self.row.max(img.height);
        self.blits.push((at[0] as u32, at[1] as u32, img));
        at
    }

    /// 图集加高到放得下，贴上去。
    fn apply(self, skin: &mut gfx::Skin) {
        let height = self.y + self.row;
        if height <= self.top {
            return;
        }
        skin.pixels.resize((skin.width * height * 4) as usize, 0);
        skin.height = height;
        for (x, y, img) in self.blits {
            for r in 0..img.height {
                let src = (r * img.width * 4) as usize;
                let dst = (((y + r) * skin.width + x) * 4) as usize;
                skin.pixels[dst..dst + (img.width * 4) as usize].copy_from_slice(&img.pixels[src..src + (img.width * 4) as usize]);
            }
        }
    }
}

fn rows(m: &Mat4) -> gfx::mobs::Rows {
    let t = m.transpose();
    [t.x_axis.to_array(), t.y_axis.to_array(), t.z_axis.to_array()]
}

/// `Mth.wrapDegrees`：折到 [-180, 180)。
fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 照 `LivingEntityRenderer.extractRenderState` 填渲染状态。`clock` 是 `Herd.clock`（存在了多少刻），`entity_type` 是种类的全名。
pub fn render_state(m: &Mob, pt: f32, clock: f32) -> LivingEntityRenderState {
    let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
    // 角度的插值照抄 mobs.rs 的 animate 开头（Mth.rotLerp）；头的左右角不夹到 ±85（design.md D10）
    let body = m.yaw_o + wrap(m.yaw - m.yaw_o) * pt;
    let head = m.head_o + wrap(m.head - m.head_o) * pt;
    let mut y_rot = wrap(head - body);
    let mut x_rot = mix(m.pitch_o, m.pitch, pt);
    // isUpsideDown（叫 Grumm 的）：俯仰和头的左右角反过来
    if m.flags & flag::GRUMM != 0 {
        x_rot = -x_rot;
        y_rot = -y_rot;
    }
    // 死了（!isAlive）走路的位置和幅度是 0
    let (walk_pos, walk_speed) = if m.death == 0 { (m.walk - m.stride * (1.0 - pt), mix(m.stride_o, m.stride, pt)) } else { (0.0, 0.0) };
    let baby = m.baby();
    LivingEntityRenderState {
        entity_type: sim::mob::types::get(m.kind).map_or(Identifier::AIR, |t| t.id),
        age_in_ticks: clock,
        body_rot: body,
        y_rot,
        x_rot,
        walk_animation_pos: walk_pos,
        walk_animation_speed: walk_speed,
        is_baby: baby,
        scale: 1.0,
        age_scale: if baby { 0.5 } else { 1.0 },
        death_time: if m.death > 0 { m.death as f32 + pt } else { 0.0 },
        has_red_overlay: m.hurt > 0 || m.death > 0,
        is_in_water: m.wet,
        custom_name: None,
        data: Default::default(),
    }
}

/// 照 `ModelPart.translateAndRotate` 深度优先算每个零件在模型空间里的矩阵（平移按格，就是像素 ÷16），根是第 0 个；
/// 顺序和 [`modapi::client::model::LayerDefinition::bake`] 给面编的骨头号一样。不可见的零件和它的子孙缩成 0。
pub fn part_matrices(root: &ModelPart, out: &mut Vec<Mat4>) {
    fn walk(p: &ModelPart, parent: Mat4, hidden: bool, out: &mut Vec<Mat4>) {
        let hidden = hidden || !p.visible;
        let own = if hidden {
            Mat4::from_scale(Vec3::ZERO)
        } else {
            Mat4::from_translation(Vec3::new(p.x, p.y, p.z) / 16.0)
                * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, p.z_rot, p.y_rot, p.x_rot))
                * Mat4::from_scale(Vec3::new(p.x_scale, p.y_scale, p.z_scale))
        };
        let m = parent * own;
        out.push(m);
        for (_, c) in p.children() {
            walk(c, m, hidden, out);
        }
    }
    walk(root, Mat4::IDENTITY, false, out);
}

/// 整只的摆放（`LivingEntityRenderer.submit`、`setupRotations`）：挪到相对相机的位置 `rel`、缩放 `state.scale`、转到身体朝向、
/// 死亡时侧倒、上下翻转、左右上下镜像、下移 1.501 格。`place` 是被抱着时的摆放矩阵，代替挪到位置和转身体。
#[allow(dead_code)] // 场景测试用；画的时候中间还要插 `EntityRenderer::setup_rotations`
pub fn root_matrix(m: &Mob, state: &LivingEntityRenderState, rel: glam::Vec3, place: Option<Mat4>) -> Mat4 {
    setup_matrix(m, state, rel, place) * flip_matrix()
}

/// 左右上下镜像、下移 1.501 格。
fn flip_matrix() -> Mat4 {
    Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0)) * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0))
}

/// [`root_matrix`] 里到 `setupRotations` 为止的部分。
fn setup_matrix(m: &Mob, state: &LivingEntityRenderState, rel: glam::Vec3, place: Option<Mat4>) -> Mat4 {
    let s = state.scale;
    let fall = if state.death_time > 0.0 { ((state.death_time - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0) } else { 0.0 };
    // 和 mobs.rs 一样：叫 Grumm 的不在死的时候头朝下（setupRotations 里死亡优先）
    let flip = if state.death_time == 0.0 && m.flags & flag::GRUMM != 0 {
        Mat4::from_translation(Vec3::Y * (m.height() as f32 + 0.1) / s) * Mat4::from_rotation_z(std::f32::consts::PI)
    } else {
        Mat4::IDENTITY
    };
    place.unwrap_or_else(|| Mat4::from_translation(rel) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_rotation_y((180.0 - state.body_rot).to_radians()))
        * flip
        * Mat4::from_rotation_z((fall * 90.0).to_radians())
}

#[cfg(test)]
mod tests {
    use super::*;
    use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, PartPose};

    fn solid(w: u32, h: u32, v: u8) -> assets::Rgba {
        assets::Rgba { width: w, height: h, pixels: vec![v; (w * h * 4) as usize] }
    }

    #[test]
    fn shelf_grows_atlas_downwards() {
        let mut skin = gfx::Skin { width: 64, height: 8, pixels: vec![7; 64 * 8 * 4] };
        let mut s = Shelf { width: 64, top: 8, x: 0, y: 8, row: 0, blits: Vec::new() };
        assert_eq!(s.place(solid(32, 16, 1)), [0.0, 8.0]);
        assert_eq!(s.place(solid(32, 8, 2)), [32.0, 8.0]);
        // 这一行放不下了，换到下一行（行高是这一行最高的 16）
        assert_eq!(s.place(solid(16, 16, 3)), [0.0, 24.0]);
        s.apply(&mut skin);
        assert_eq!((skin.width, skin.height), (64, 40));
        let px = |x: u32, y: u32| skin.pixels[((y * 64 + x) * 4) as usize];
        assert_eq!((px(0, 0), px(0, 8), px(40, 8), px(40, 20), px(15, 39), px(20, 39)), (7, 1, 2, 0, 3, 0));
    }

    #[test]
    fn missing_texture_is_checker() {
        let m = missing_texture();
        let px = |x: usize, y: usize| &m.pixels[(y * 16 + x) * 4..(y * 16 + x) * 4 + 4];
        assert_eq!(px(0, 0), [0xF8, 0, 0xF8, 255]);
        assert_eq!(px(8, 0), [0, 0, 0, 255]);
        assert_eq!(px(0, 8), [0, 0, 0, 255]);
        assert_eq!(px(15, 15), [0xF8, 0, 0xF8, 255]);
    }

    #[test]
    fn same_shape_ignores_current_pose() {
        let def = |y: f32| {
            let mut m = MeshDefinition::new();
            m.get_root().add_or_replace_child("a", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::offset(0.0, y, 0.0));
            LayerDefinition::create(m, 16, 16).bake_root()
        };
        let a = def(1.0);
        let mut b = def(1.0);
        b.get_child_mut("a").unwrap().x_rot = 1.0; // 这一帧摆的姿势不算
        assert!(same_shape(&a, &b));
        assert!(!same_shape(&a, &def(2.0)));
    }

    #[test]
    fn hidden_part_hides_children() {
        let mut m = MeshDefinition::new();
        let a = m.get_root().add_or_replace_child("a", CubeListBuilder::create(), PartPose::offset(0.0, 16.0, 0.0));
        a.add_or_replace_child("b", CubeListBuilder::create(), PartPose::offset(0.0, 16.0, 0.0));
        let mut root = LayerDefinition::create(m, 16, 16).bake_root();
        let mut out = Vec::new();
        part_matrices(&root, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[2].transform_point3(Vec3::ZERO), Vec3::new(0.0, 2.0, 0.0));
        root.get_child_mut("a").unwrap().visible = false;
        out.clear();
        part_matrices(&root, &mut out);
        assert_eq!(out[2].transform_point3(Vec3::ONE), Vec3::ZERO);
    }
}
