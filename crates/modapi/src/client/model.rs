//! 模型层定义和烘焙（openspec 变更 mod-entities，design.md D9）。纯逻辑，不碰显卡。
//!
//! | 这里 | 照的原件（26.3） |
//! |---|---|
//! | [`PartPose`] | `client/model/geom/PartPose` |
//! | [`CubeListBuilder`]、[`CubeDefinition`] | `geom/builders/CubeListBuilder`、`CubeDefinition` |
//! | [`PartDefinition`]、[`MeshDefinition`]、[`LayerDefinition`]、[`MeshTransformer`] | `geom/builders/*` |
//! | [`BabyModelTransform`] | `client/model/BabyModelTransform` |
//! | [`ModelPart`] | `geom/ModelPart`（烘焙结果，`ModelPart.Cube` 的面在 [`BakedLayer::faces`] 里） |
//! | [`ModelLayerLocation`] | `geom/ModelLayerLocation` |
//! | [`mth_sin`]、[`mth_cos`] | `util/Mth.sin`、`Mth.cos`（65536 项查表） |

use crate::Identifier;

/// 原版 `Mth.SIN`：`sin[i] = (float)Math.sin(i / 10430.378350470453)`，65536 项。
fn sin_table() -> &'static [f32] {
    static T: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    T.get_or_init(|| (0..65536).map(|i| (i as f64 / 10430.378350470453).sin() as f32).collect())
}

/// 原版 26.3 `Mth.sin(double)`：`SIN[(int)((long)(i * 10430.378350470453) & 65535L)]`（参数是 float 时先扩成 double）。
pub fn mth_sin(x: f32) -> f32 {
    sin_table()[((x as f64 * 10430.378350470453) as i64 & 65535) as usize]
}

/// 原版 26.3 `Mth.cos(double)`：`SIN[(int)((long)(i * 10430.378350470453 + 16384.0) & 65535L)]`。
pub fn mth_cos(x: f32) -> f32 {
    sin_table()[((x as f64 * 10430.378350470453 + 16384.0) as i64 & 65535) as usize]
}

/// 零件的姿势（`PartPose`）：位置（像素）、旋转（弧度）、缩放。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartPose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub x_rot: f32,
    pub y_rot: f32,
    pub z_rot: f32,
    pub x_scale: f32,
    pub y_scale: f32,
    pub z_scale: f32,
}

impl PartPose {
    pub const ZERO: PartPose = PartPose::offset_and_rotation(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);

    pub const fn offset(x: f32, y: f32, z: f32) -> Self {
        Self::offset_and_rotation(x, y, z, 0.0, 0.0, 0.0)
    }
    pub const fn rotation(x: f32, y: f32, z: f32) -> Self {
        Self::offset_and_rotation(0.0, 0.0, 0.0, x, y, z)
    }
    pub const fn offset_and_rotation(x: f32, y: f32, z: f32, x_rot: f32, y_rot: f32, z_rot: f32) -> Self {
        Self { x, y, z, x_rot, y_rot, z_rot, x_scale: 1.0, y_scale: 1.0, z_scale: 1.0 }
    }
    /// `translated(x, y, z)`：位置加上这些。
    pub fn translated(self, x: f32, y: f32, z: f32) -> Self {
        Self { x: self.x + x, y: self.y + y, z: self.z + z, ..self }
    }
    /// `withScale(scale)`：三个缩放都设成它。
    pub fn with_scale(self, s: f32) -> Self {
        Self { x_scale: s, y_scale: s, z_scale: s, ..self }
    }
    /// `scaled(factor)`：照原版，`factor == 1` 时原样返回，否则 `scaled(factor, factor, factor)`。
    pub fn scaled(self, f: f32) -> Self {
        if f == 1.0 { self } else { self.scaled3(f, f, f) }
    }
    /// `scaled(sx, sy, sz)`：位置和缩放都乘上去。
    pub fn scaled3(self, sx: f32, sy: f32, sz: f32) -> Self {
        Self { x: self.x * sx, y: self.y * sy, z: self.z * sz, x_scale: self.x_scale * sx, y_scale: self.y_scale * sy, z_scale: self.z_scale * sz, ..self }
    }
}

/// 一个方块（`CubeDefinition`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubeDefinition {
    /// `texOffs`（像素）。
    pub tex: [i32; 2],
    /// 起点（像素）。
    pub origin: [f32; 3],
    /// 宽、高、深（像素）。
    pub size: [f32; 3],
    /// `CubeDeformation(growX, growY, growZ)`：各方向往外长多少。
    pub grow: [f32; 3],
    pub mirror: bool,
}

/// `CubeListBuilder`。
#[derive(Clone, Debug, Default)]
pub struct CubeListBuilder {
    cubes: Vec<CubeDefinition>,
    tex: [i32; 2],
    mirror: bool,
}

impl CubeListBuilder {
    pub fn create() -> Self {
        Self::default()
    }
    pub fn tex_offs(mut self, x: i32, y: i32) -> Self {
        self.tex = [x, y];
        self
    }
    pub fn mirror(self) -> Self {
        self.mirror_if(true)
    }
    /// `mirror(boolean)`。
    pub fn mirror_if(mut self, on: bool) -> Self {
        self.mirror = on;
        self
    }
    /// `addBox(x0, y0, z0, w, h, d)`。
    pub fn add_box(self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32) -> Self {
        self.add_box_grown(x, y, z, w, h, d, 0.0)
    }
    /// `addBox(x0, y0, z0, w, h, d, new CubeDeformation(grow))`。
    #[allow(clippy::too_many_arguments)]
    pub fn add_box_grown(self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, grow: f32) -> Self {
        self.add_box_deformed(x, y, z, w, h, d, [grow; 3])
    }
    /// `addBox(x0, y0, z0, w, h, d, new CubeDeformation(growX, growY, growZ))`。
    #[allow(clippy::too_many_arguments)]
    pub fn add_box_deformed(mut self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, grow: [f32; 3]) -> Self {
        self.cubes.push(CubeDefinition { tex: self.tex, origin: [x, y, z], size: [w, h, d], grow, mirror: self.mirror });
        self
    }
    pub fn get_cubes(&self) -> &[CubeDefinition] {
        &self.cubes
    }
}

/// `PartDefinition`：方块、初始姿势、子零件（按加的先后；同名的替换在原来的位置）。
#[derive(Clone, Debug)]
pub struct PartDefinition {
    pub cubes: Vec<CubeDefinition>,
    pub pose: PartPose,
    children: Vec<(String, PartDefinition)>,
}

impl PartDefinition {
    pub fn new(cubes: Vec<CubeDefinition>, pose: PartPose) -> Self {
        Self { cubes, pose, children: Vec::new() }
    }
    /// `addOrReplaceChild(name, cubes, pose)`：返回加进去的子零件。
    pub fn add_or_replace_child(&mut self, name: &str, cubes: CubeListBuilder, pose: PartPose) -> &mut PartDefinition {
        self.add_or_replace(name, PartDefinition::new(cubes.cubes, pose))
    }
    /// `addOrReplaceChild(name, child)`。替换时照原版把旧零件的子零件 `putAll` 进新的（同名的用旧的）。
    pub fn add_or_replace(&mut self, name: &str, mut child: PartDefinition) -> &mut PartDefinition {
        let i = match self.children.iter().position(|c| c.0 == name) {
            Some(i) => {
                let old = std::mem::take(&mut self.children[i].1.children);
                for (n, c) in old {
                    match child.children.iter_mut().find(|x| x.0 == n) {
                        Some(x) => x.1 = c,
                        None => child.children.push((n, c)),
                    }
                }
                self.children[i].1 = child;
                i
            }
            None => {
                self.children.push((name.to_owned(), child));
                self.children.len() - 1
            }
        };
        &mut self.children[i].1
    }
    pub fn get_child(&self, name: &str) -> Option<&PartDefinition> {
        self.children.iter().find(|c| c.0 == name).map(|c| &c.1)
    }
    pub fn get_child_mut(&mut self, name: &str) -> Option<&mut PartDefinition> {
        self.children.iter_mut().find(|c| c.0 == name).map(|c| &mut c.1)
    }
    pub fn children(&self) -> &[(String, PartDefinition)] {
        &self.children
    }
    /// `transformed(function)`：这一层的姿势换成 `f(pose)`，方块和子零件原样（照原版只变换这一层）。
    pub fn transformed(&self, f: impl Fn(PartPose) -> PartPose) -> PartDefinition {
        PartDefinition { cubes: self.cubes.clone(), pose: f(self.pose), children: self.children.clone() }
    }
}

/// `MeshDefinition`：根零件在原点。
#[derive(Clone, Debug)]
pub struct MeshDefinition {
    root: PartDefinition,
}

impl Default for MeshDefinition {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshDefinition {
    pub fn new() -> Self {
        Self { root: PartDefinition::new(Vec::new(), PartPose::ZERO) }
    }
    /// `getRoot()`。
    pub fn get_root(&mut self) -> &mut PartDefinition {
        &mut self.root
    }
    pub fn root(&self) -> &PartDefinition {
        &self.root
    }
    /// `apply(transformer)`。
    pub fn apply(self, t: &dyn MeshTransformer) -> MeshDefinition {
        t.apply(self)
    }
}

/// `MeshTransformer`。
pub trait MeshTransformer: Send + Sync {
    fn apply(&self, mesh: MeshDefinition) -> MeshDefinition;
}

/// `MeshTransformer.scaling(factor)`：整个模型缩放，脚还踩在原来的高度。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshScaling(pub f32);

impl MeshTransformer for MeshScaling {
    fn apply(&self, mesh: MeshDefinition) -> MeshDefinition {
        let y = 24.016 * (1.0 - self.0);
        MeshDefinition { root: mesh.root.transformed(|p| p.scaled(self.0).translated(0.0, y, 0.0)) }
    }
}

/// `BabyModelTransform`：头部零件平移 (0, 头 y 偏移, 头 z 偏移) 再按头的倍数缩放，其余零件平移 (0, 身体 y 偏移, 0) 再缩放 1/身体倍数。
#[derive(Clone, Debug, PartialEq)]
pub struct BabyModelTransform {
    pub scale_head: bool,
    pub baby_y_head_offset: f32,
    pub baby_z_head_offset: f32,
    pub baby_head_scale: f32,
    pub baby_body_scale: f32,
    pub body_y_offset: f32,
    pub head_parts: Vec<String>,
}

impl BabyModelTransform {
    /// `new BabyModelTransform(Set<String> headParts)`：`(false, 5, 2, 2, 2, 24, headParts)`。
    pub fn new(head_parts: &[&str]) -> Self {
        Self::with_head(false, 5.0, 2.0, head_parts)
    }
    /// `new BabyModelTransform(scaleHead, babyYHeadOffset, babyZHeadOffset, headParts)`：头、身体倍数 2，身体 y 偏移 24。
    pub fn with_head(scale_head: bool, baby_y_head_offset: f32, baby_z_head_offset: f32, head_parts: &[&str]) -> Self {
        Self { scale_head, baby_y_head_offset, baby_z_head_offset, baby_head_scale: 2.0, baby_body_scale: 2.0, body_y_offset: 24.0, head_parts: head_parts.iter().map(|s| s.to_string()).collect() }
    }
}

impl MeshTransformer for BabyModelTransform {
    /// 照 `BabyModelTransform.apply`：只变换根下第一层零件的姿势，方块和更深的子零件原样。
    fn apply(&self, mesh: MeshDefinition) -> MeshDefinition {
        let head_scale = if self.scale_head { 1.5 / self.baby_head_scale } else { 1.0 };
        let body_scale = 1.0 / self.baby_body_scale;
        let head = |p: PartPose| p.translated(0.0, self.baby_y_head_offset, self.baby_z_head_offset).scaled(head_scale);
        let body = |p: PartPose| p.translated(0.0, self.body_y_offset, 0.0).scaled(body_scale);
        let mut baby = MeshDefinition::new();
        for (name, part) in mesh.root().children() {
            let t = if self.head_parts.iter().any(|h| h == name) { part.transformed(head) } else { part.transformed(body) };
            baby.get_root().add_or_replace(name, t);
        }
        baby
    }
}

/// `LayerDefinition`：网格和贴图尺寸。
#[derive(Clone, Debug)]
pub struct LayerDefinition {
    pub mesh: MeshDefinition,
    pub tex_width: u32,
    pub tex_height: u32,
}

/// 烘焙好的一个层：零件树和面。
#[derive(Clone, Debug)]
pub struct BakedLayer {
    pub root: ModelPart,
    /// 面：一个 96 字节，格式是（4 个顶点，各 24 字节：坐标 3×f32（像素）、
    /// UV 2×f32（像素）、法线 3×i8、骨头 u8）；骨头号是零件的深度优先序号，根是 0。
    pub faces: Vec<u8>,
    /// 零件数（含根）。
    pub parts: usize,
}

impl LayerDefinition {
    /// `LayerDefinition.create(mesh, xTexSize, yTexSize)`。
    pub fn create(mesh: MeshDefinition, tex_width: u32, tex_height: u32) -> Self {
        Self { mesh, tex_width, tex_height }
    }
    /// `apply(transformer)`：网格套上变换，贴图尺寸不变。
    pub fn apply(self, t: &dyn MeshTransformer) -> Self {
        Self { mesh: self.mesh.apply(t), ..self }
    }
    /// `bakeRoot()`：只要零件树。
    pub fn bake_root(&self) -> ModelPart {
        self.bake().root
    }
    /// 烘焙：零件树和面（方块转面照 `ModelPart.Cube`）。面的坐标是零件自己坐标系里的像素（还没做这个零件的
    /// `translateAndRotate`），骨头号按深度优先、先父后子、子零件按加的先后编。
    pub fn bake(&self) -> BakedLayer {
        let mut faces = Vec::new();
        let mut parts = 0;
        let root = bake_part(self.mesh.root(), &mut faces, &mut parts);
        BakedLayer { root, faces, parts }
    }
}

/// `PartDefinition.bake`：方块转成面写进 `faces`（骨头号是 `*next`），再烘焙子零件。
fn bake_part(def: &PartDefinition, faces: &mut Vec<u8>, next: &mut usize) -> ModelPart {
    let bone = *next;
    *next += 1;
    for c in &def.cubes {
        cube_faces(c, bone, faces);
    }
    let children = def.children().iter().map(|(n, c)| (n.clone(), bake_part(c, faces, next))).collect();
    ModelPart::new(def.pose, def.cubes.clone(), children)
}

/// 一个方块的六个面：四个顶点的坐标和 UV（都是像素，零件自己的坐标系），照 [`cube_faces`] 的顺序。
pub fn cube_polygons(c: &CubeDefinition) -> [([[f32; 3]; 4], [[f32; 2]; 4]); 6] {
    polygons(c).map(|(v, _)| (v.map(|p| p.0), v.map(|p| p.1)))
}

/// 六个面：四个顶点（坐标、UV）和法线。
type Polygon = ([([f32; 3], [f32; 2]); 4], [i8; 3]);

/// `ModelPart.Cube` 的构造（6 个面都要，`visibleFaces` 是全部方向）。
fn polygons(c: &CubeDefinition) -> [Polygon; 6] {
    let [x, y, z] = c.origin;
    let [w, h, d] = c.size;
    let [gx, gy, gz] = c.grow;
    let (mut x0, y0, z0) = (x - gx, y - gy, z - gz);
    let (mut x1, y1, z1) = (x + w + gx, y + h + gy, z + d + gz);
    if c.mirror {
        std::mem::swap(&mut x0, &mut x1);
    }
    let t0 = [x0, y0, z0];
    let t1 = [x1, y0, z0];
    let t2 = [x1, y1, z0];
    let t3 = [x0, y1, z0];
    let l0 = [x0, y0, z1];
    let l1 = [x1, y0, z1];
    let l2 = [x1, y1, z1];
    let l3 = [x0, y1, z1];
    // `(int) texCoord`：texOffs 存成 float 再截成 int，这里本来就是整数。
    let (u, v) = (c.tex[0] as f32, c.tex[1] as f32);
    let u0 = u;
    let u1 = u + d;
    let u2 = u + d + w;
    let u22 = u + d + w + w;
    let u3 = u + d + w + d;
    let u4 = u + d + w + d + w;
    let v0 = v;
    let v1 = v + d;
    let v2 = v + d + h;
    // (顶点, u0, v0, u1, v1, 朝向) 照原版的顺序：DOWN、UP、WEST、NORTH、EAST、SOUTH。
    let polys: [([[f32; 3]; 4], f32, f32, f32, f32, [i8; 3]); 6] = [
        ([l1, l0, t0, t1], u1, v0, u2, v1, [0, -1, 0]),
        ([t2, t3, l3, l2], u2, v1, u22, v0, [0, 1, 0]),
        ([t0, l0, l3, t3], u0, v1, u1, v2, [-1, 0, 0]),
        ([t1, t0, t3, t2], u1, v1, u2, v2, [0, 0, -1]),
        ([l1, t1, t2, l2], u2, v1, u3, v2, [1, 0, 0]),
        ([l0, l1, l2, l3], u3, v1, u4, v2, [0, 0, 1]),
    ];
    polys.map(|(p, pu0, pv0, pu1, pv1, n)| {
        // `Polygon`：镜像时 X 轴的朝向反过来，四个顶点倒序（UV 跟着顶点走）。
        let n = if c.mirror { [-n[0], n[1], n[2]] } else { n };
        let mut verts = [(p[0], [pu1, pv0]), (p[1], [pu0, pv0]), (p[2], [pu0, pv1]), (p[3], [pu1, pv1])];
        if c.mirror {
            verts.reverse();
        }
        (verts, n)
    })
}

/// 一个面 4 个顶点，各写坐标、UV（像素，不除贴图尺寸）、法线（×127 取整）、骨头号。
fn cube_faces(c: &CubeDefinition, bone: usize, out: &mut Vec<u8>) {
    for (verts, n) in polygons(c) {
        for (pos, uv) in verts {
            for k in pos.into_iter().chain(uv) {
                out.extend_from_slice(&k.to_le_bytes());
            }
            out.extend([(n[0] * 127) as u8, (n[1] * 127) as u8, (n[2] * 127) as u8, bone as u8]);
        }
    }
}

/// 层的名字（`ModelLayerLocation`）：`模型 id#层名`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModelLayerLocation {
    pub model: Identifier,
    pub layer: &'static str,
}

impl ModelLayerLocation {
    pub const fn new(model: Identifier, layer: &'static str) -> Self {
        Self { model, layer }
    }
}

impl std::fmt::Display for ModelLayerLocation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}#{}", self.model, self.layer)
    }
}

/// 烘焙好的零件（`ModelPart`）：这一帧的姿势、初始姿势、方块、子零件。
#[derive(Clone, Debug)]
pub struct ModelPart {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub x_rot: f32,
    pub y_rot: f32,
    pub z_rot: f32,
    pub x_scale: f32,
    pub y_scale: f32,
    pub z_scale: f32,
    pub visible: bool,
    pub cubes: Vec<CubeDefinition>,
    initial: PartPose,
    children: Vec<(String, ModelPart)>,
}

impl ModelPart {
    /// 照姿势建一个零件（初始姿势就是它）。
    pub fn new(pose: PartPose, cubes: Vec<CubeDefinition>, children: Vec<(String, ModelPart)>) -> Self {
        let mut p = Self { x: 0.0, y: 0.0, z: 0.0, x_rot: 0.0, y_rot: 0.0, z_rot: 0.0, x_scale: 1.0, y_scale: 1.0, z_scale: 1.0, visible: true, cubes, initial: pose, children };
        p.load_pose(pose);
        p
    }
    /// `getChild(name)`：没有时报错，报错里有零件的名字。
    pub fn get_child(&self, name: &str) -> Result<&ModelPart, String> {
        self.children.iter().find(|c| c.0 == name).map(|c| &c.1).ok_or_else(|| format!("没有子零件 {name}"))
    }
    pub fn get_child_mut(&mut self, name: &str) -> Result<&mut ModelPart, String> {
        self.children.iter_mut().find(|c| c.0 == name).map(|c| &mut c.1).ok_or_else(|| format!("没有子零件 {name}"))
    }
    pub fn children(&self) -> &[(String, ModelPart)] {
        &self.children
    }
    pub fn children_mut(&mut self) -> &mut [(String, ModelPart)] {
        &mut self.children
    }
    /// `storePose()`。
    pub fn store_pose(&self) -> PartPose {
        PartPose { x: self.x, y: self.y, z: self.z, x_rot: self.x_rot, y_rot: self.y_rot, z_rot: self.z_rot, x_scale: self.x_scale, y_scale: self.y_scale, z_scale: self.z_scale }
    }
    /// `loadPose(pose)`。
    pub fn load_pose(&mut self, p: PartPose) {
        (self.x, self.y, self.z, self.x_rot, self.y_rot, self.z_rot, self.x_scale, self.y_scale, self.z_scale) = (p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot, p.x_scale, p.y_scale, p.z_scale);
    }
    pub fn initial_pose(&self) -> PartPose {
        self.initial
    }
    /// `resetPose()`：这个零件回到初始姿势（不管子零件）。
    pub fn reset_pose(&mut self) {
        self.load_pose(self.initial);
    }
    /// 这个零件和所有子孙都回到初始姿势（`EntityModel.resetPose` 对 `getAllParts` 逐个 `resetPose`）。
    pub fn reset_all(&mut self) {
        self.reset_pose();
        for c in &mut self.children {
            c.1.reset_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f32_at(f: &[u8], i: usize) -> f32 {
        f32::from_le_bytes(f[i..i + 4].try_into().unwrap())
    }

    #[test]
    fn mth_matches_table_lookup() {
        assert_eq!(mth_sin(0.0), 0.0);
        assert_eq!(mth_cos(0.0), 1.0);
        // π/2 落在第 16384 项（10430.378 × 1.5707964 = 16384.0002）
        assert_eq!(mth_sin(std::f32::consts::FRAC_PI_2), sin_table()[16384]);
        assert!((mth_cos(std::f32::consts::PI) + 1.0).abs() < 1e-6);
        // 负数先截成 long 再与 65535：-1 项是 65535 项
        assert_eq!(mth_sin(-0.5 / 10430.378), sin_table()[0]);
        assert_eq!(mth_sin(-1.5 / 10430.378), sin_table()[65535]);
    }

    #[test]
    fn bones_are_depth_first() {
        let mut m = MeshDefinition::new();
        let a = m.get_root().add_or_replace_child("a", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::ZERO);
        a.add_or_replace_child("a1", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::ZERO);
        m.get_root().add_or_replace_child("b", CubeListBuilder::create().add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0), PartPose::ZERO);
        let b = LayerDefinition::create(m, 16, 16).bake();
        assert_eq!(b.parts, 4);
        assert_eq!(b.faces.len(), 3 * 6 * 96);
        let bones: Vec<u8> = b.faces.chunks_exact(96).map(|f| f[23]).collect();
        assert_eq!(&bones[..6], &[1; 6]);
        assert_eq!(&bones[6..12], &[2; 6]);
        assert_eq!(&bones[12..], &[3; 6]);
    }

    #[test]
    fn grow_and_mirror_positions() {
        let mut m = MeshDefinition::new();
        m.get_root().add_or_replace_child("p", CubeListBuilder::create().mirror().add_box_grown(0.0, 0.0, 0.0, 2.0, 2.0, 2.0, 0.5), PartPose::ZERO);
        let b = LayerDefinition::create(m, 16, 16).bake();
        let xs: Vec<f32> = b.faces.chunks_exact(24).map(|v| f32_at(v, 0)).collect();
        assert!(xs.iter().all(|&x| x == -0.5 || x == 2.5));
        // 镜像的 DOWN 面：顶点倒序，第一个顶点是 t1；x 两头对调过，t1 在 x = -0.5
        let first = &b.faces[..24];
        assert_eq!((f32_at(first, 0), f32_at(first, 4), f32_at(first, 8)), (-0.5, -0.5, -0.5));
    }

    #[test]
    fn baby_transform_keeps_grandchildren() {
        let mut m = MeshDefinition::new();
        let body = m.get_root().add_or_replace_child("body", CubeListBuilder::create(), PartPose::offset(0.0, 12.0, 0.0));
        body.add_or_replace_child("tail", CubeListBuilder::create(), PartPose::offset(0.0, 1.0, 2.0));
        let baby = m.apply(&BabyModelTransform::with_head(true, 5.0, 2.0, &["head"]));
        let body = baby.root().get_child("body").unwrap();
        assert_eq!((body.pose.y, body.pose.x_scale), (18.0, 0.5));
        assert_eq!(body.get_child("tail").unwrap().pose, PartPose::offset(0.0, 1.0, 2.0));
    }
}
