//! 方块外观：每个状态画什么。由 assets 的烘焙器（bake.rs）从玩家的 jar 生成一次，之后只读。
//!
//! - `Look::Cube`：六面整格的方块，走贪心合并（材质编号相同的相邻面合成一个大面）。
//! - `Look::Parts`：其他形状，由一块块四边形组成；四边形全局去重，地形网格里每个面只存 8 字节（位置 + 四边形编号）。

use crate::blocks::{self, Lcg, flag, pos_seed, reg};
use crate::*;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// 贴图层号的最高位：在 64×64 的大图数组里（箱子、告示牌、旗帜……）。
pub const BIG: u32 = 1 << 31;
/// 不剔除 / 没有朝向。
pub const NONE: u8 = 6;
/// 桶：花草、树叶片、圆枝，远了就不画。
pub const DETAIL: u8 = 7;
/// 桶：远处代替圆枝的方枝。
pub const PLAIN: u8 = 8;

pub mod qflag {
    /// bit 0..3 = 朝向（光照取样用）。
    /// 不做环境光遮蔽。
    pub const FLAT: u32 = 1 << 3;
    /// 按实体打光（箱子、旗帜、头颅）。
    pub const ENTITY: u32 = 1 << 4;
    pub const CUTOUT: u32 = 1 << 5;
    pub const TRANSLUCENT: u32 = 1 << 6;
    /// 里外翻过来的元素（物品描边）：只画朝着看的人的那面（原版画物品时剔除背面）。
    pub const INSIDE_OUT: u32 = 1 << 7;
    /// 贴在格子边上：光照取隔壁那一格。
    pub const CUBIC: u32 = 1 << 8;
    /// bit 12..16 = 自发光等级。
    pub const EMIT: u32 = 12;
    /// bit 16..19 = 明暗用的朝向，7 = 用真实法线。
    pub const SHADE: u32 = 16;
    /// bit 20..22 = 颜色跟着当地气候变：1 草 2 树叶 3 水（tint 是平原的颜色）。
    pub const CLIMATE: u32 = 20;
    /// bit 22..24 = 会随风动：1 矮的、两格高的下半截 2 上半截 3 树叶片（贴图坐标以中心为 0，边缘磨成毛边）。
    pub const SWAY: u32 = 22;
}

pub mod mflag {
    pub const TINT_BASE: u32 = 1;
    pub const TINT_OVER: u32 = 2;
    /// 顶底面按位置随机转 90°。
    pub const RAND_ROT: u32 = 4;
    /// 随机镜像 + 顶底面转 180°（石头）。
    pub const RAND_MIRROR: u32 = 8;
    /// bit 4..6 = 固定转几个 90°。
    pub const ROT: u32 = 4;
    pub const MIRROR: u32 = 1 << 6;
    pub const FLAT: u32 = 1 << 7;
    pub const CUTOUT: u32 = 1 << 8;
    pub const TRANSLUCENT: u32 = 1 << 9;
    pub const EMIT: u32 = 12;
    /// bit 16..18，同 qflag::CLIMATE。
    pub const CLIMATE: u32 = 16;
    /// 远景的水面：水的贴图盖在暗底上，当不透明的画。
    pub const FAR_WATER: u32 = 1 << 18;
    /// 树叶：贴图有洞，但当实心的画（洞里是深色）；只有最近一级阴影照着洞漏光。
    pub const LEAF: u32 = 1 << 19;
    /// 只用在模组流体的近景材质里（[`super::FluidLook`]）：流动贴图不分四块。
    pub const WHOLE: u32 = 1 << 30;
}

/// 显卡上的四边形表项（96 字节，和 terrain.wgsl 的 Quad 一致）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub pos: [[f32; 3]; 4],
    pub uv: [[f32; 2]; 4],
    pub layer: u32,
    pub flags: u32,
    /// sRGB 0xBBGGRR。
    pub tint: u32,
    pub pad: u32,
}

impl Quad {
    pub fn dir(&self) -> usize {
        (self.flags & 7) as usize
    }

    pub fn normal(&self) -> [f32; 3] {
        let s = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let (a, b) = (s(self.pos[1], self.pos[0]), s(self.pos[2], self.pos[0]));
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        n.map(|v| v / l)
    }

    /// 明暗用的法线。
    pub fn shade_normal(&self) -> [f32; 3] {
        match (self.flags >> qflag::SHADE & 7) as usize {
            d @ 0..=5 => blocks::DIR_VEC[d].map(|v| v as f32),
            _ => self.normal(),
        }
    }

    pub fn tint_rgb(&self) -> [f32; 3] {
        [self.tint & 255, self.tint >> 8 & 255, self.tint >> 16 & 255].map(|v| v as f32 / 255.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// `u32::MAX` = 没有贴图，只用颜色。
    pub base: u32,
    pub overlay: u32,
    pub flags: u32,
    /// 线性颜色。
    pub tint: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    pub quad: u32,
    /// 按朝向剔除用的桶（NONE = 一直画，DETAIL = 只有近处画）。
    pub bucket: u8,
    /// 这一侧被盖住就不画（NONE = 不剔除）。
    pub cull: u8,
    pub translucent: bool,
}

/// 若干个带权重的候选，按位置随机选一个。
pub struct Choice<T> {
    pub total: u32,
    pub list: Vec<(u32, T)>,
}

impl<T> Choice<T> {
    pub fn pick(&self, r: &mut Lcg) -> &T {
        if self.list.len() == 1 {
            return &self.list[0].1;
        }
        let mut k = r.next_int(self.total as i32) as u32;
        for (w, t) in &self.list {
            if k < *w {
                return t;
            }
            k -= w;
        }
        &self.list[0].1
    }
}

pub enum Look {
    None,
    Cube(Choice<[u16; 6]>),
    /// `multi` = 原版 multipart（每一部分各自从同一个种子开始选）。值是 models 的下标。
    Parts { multi: bool, parts: Vec<Choice<u32>> },
    /// 圆枝干，按邻居现拼（branch.rs）。
    Branch,
}

/// 物品怎么摆：旋转（度）、平移（1/16 格）、缩放。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub rot: [f32; 3],
    pub trans: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Display {
    fn default() -> Self {
        Self { rot: [0.0; 3], trans: [0.0; 3], scale: [1.0; 3] }
    }
}

#[derive(Clone, Default)]
pub struct ItemLook {
    pub quads: Vec<u32>,
    /// 平面图标（火把、花、门……），界面里直接贴图。
    pub flat: Vec<(u32, u32)>,
    /// 界面里按侧光打（方块）还是正面光（平面物品）。
    pub side_light: bool,
    pub gui: Display,
    pub ground: Display,
    /// 展示框里。
    pub fixed: Display,
    /// 架子上（`on_shelf`）、头上。
    pub shelf: Display,
    pub head: Display,
    /// 第一人称、第三人称，各 [右手, 左手]。
    pub first: [Display; 2],
    pub third: [Display; 2],
}

pub struct Visuals {
    pub quads: Vec<Quad>,
    pub materials: Vec<Material>,
    pub models: Vec<Vec<Entry>>,
    pub looks: Vec<Look>,
    /// 状态 → looks 下标。
    pub of_state: Vec<u32>,
    /// 不进区块网格的状态原来的 looks 下标（见 [`Self::hide`]）。
    pub hidden: crate::fast::Map<BlockId, u32>,
    /// 状态 → 粒子贴图层（BIG 位同上）和染色。
    pub particle: Vec<(u32, u32)>,
    /// 和 registry().items 一一对应。
    pub items: Vec<ItemLook>,
    /// 同类相邻时剔除的规则：0 没有 1 同方块 2 铁栏杆 / 玻璃板 3 红树根（只竖直） 4 树叶（有蓬松壳时树冠里面不画）。
    pub skip: Vec<u8>,
    /// 平原的 (草, 树叶) 颜色，sRGB 0xBBGGRR。
    pub plains: [u32; 2],
    /// 草、树叶的颜色图，256×256，sRGB 0xRRGGBB（有群系的世界按气温和降水取）。
    pub colormaps: [Vec<u32>; 2],
    /// 远景水面的材质。
    pub far_water: u16,
    /// 半砖、楼梯、玻璃（[`crate::is_roof`] 的每个状态）在远景里当整格画的六面材质。后备外观里是空的。
    pub roofs: crate::fast::Map<BlockId, [u16; 6]>,
    /// 模组流体怎么画，下标是编号 − [`blocks::FIRST_MOD`]。
    pub fluids: Vec<FluidLook>,
    /// 圆枝干的四边形从哪开始。
    pub branches: u32,
    /// 每种方块的树叶片从哪开始（u32::MAX = 没有），排法见 leaf_cards。
    pub cards: Vec<u32>,
    /// 树叶画成实心芯加叶片（有模组打开了蓬松壳）；假 = 照原版，镂空的整格方块，树叶之间的面也画
    /// （openspec 变更 trees-mod，design.md D4）。
    pub shell: bool,
    /// 每种方块在远景里换用的六面材质：照原版画时镂空的树叶换成不镂空的。None = 和近处一样。
    pub far_cubes: Vec<Option<[u16; 6]>>,
    /// 每种树叶的颜色，格式同 [`Visuals::leaf_tint`]；不是树叶的是 0。
    pub leaf_tints: Vec<u32>,
    /// 同一样东西的别的样子：指南针 32 个方向、时钟 64 个时刻、坏了的鞘翅、四种展示框的框（ALT_MODELS 的顺序）。
    pub alts: Vec<ItemLook>,
    /// 每个物品拿在手上的样子：0 = 和界面里一样，否则 held_looks 的下标 + 1；最高位 = 扔在地上也用这个。
    pub held: Vec<u32>,
    pub held_looks: Vec<ItemLook>,
    /// 指南针、时钟是第几个物品。
    pub turning: [u16; 2],
}

/// 一种模组流体的贴图层和材质（mod-fluids design.md D6）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FluidLook {
    /// 静止贴图的层。
    pub still: u32,
    /// 流动贴图的第一层；32×32 的切成四块，占连着的四层。
    pub flowing: u32,
    /// 流动的只有一层，不分四块（缺失贴图）。
    pub whole: bool,
    /// 隔着玻璃、树叶看到的侧面；没有时用流动的。
    pub overlay: Option<u32>,
    /// 乘上去的颜色（线性），没有时是白的。
    pub tint: [f32; 3],
}

impl FluidLook {
    /// 近景的面查的材质：`base` 静止层，`overlay` 隔玻璃层，`flags` 流动第一层（[`mflag::WHOLE`] = 不分四块）。
    fn near(&self) -> Material {
        Material { base: self.still, overlay: self.overlay.unwrap_or(u32::MAX), flags: self.flowing | if self.whole { mflag::WHOLE } else { 0 }, tint: self.tint }
    }

    /// 远景的面：和远处的水一样当不透明的整块画。
    fn far(&self) -> Material {
        Material { base: self.still, overlay: u32::MAX, flags: mflag::TINT_BASE | mflag::FAR_WATER, tint: self.tint }
    }
}

/// 材质表最前面放模组流体：先每种一项近景的（着色器按编号直接查），再每种一项远景的（[`Visuals::far_fluid`]）。
pub fn fluid_materials(fluids: &[FluidLook]) -> Vec<Material> {
    fluids.iter().map(FluidLook::near).chain(fluids.iter().map(FluidLook::far)).collect()
}

/// alts 里从哪开始。
pub const COMPASS: usize = 0;
pub const CLOCK: usize = 32;
pub const BROKEN_ELYTRA: usize = 96;
/// 框：普通、普通放地图、荧光、荧光放地图。
pub const FRAMES: usize = 97;
/// 模组的模型在 alts 里从哪开始。
pub const MODDED_START: usize = 101;

/// 模组要多烘的模型（规格 mod-item-models）。
static MODDED: crate::swap::Swap<Vec<String>> = crate::swap::Swap::new();

/// 烘焙之前设一次；先到的算数。
pub fn set_modded(models: Vec<String>) {
    MODDED.first(models);
}

pub fn modded() -> &'static [String] {
    MODDED.get().map_or(&[], |v| v)
}

/// 烘焙时 `tintindex` 0、1 用的记号色（烘好的四边形里存成 0xBBGGRR，这两个左右对称），画的时候换成那件物品自己的颜色。
pub const MAIN_MARK: u32 = 0x01FE01;
pub const ACCENT_MARK: u32 = 0x02FE02;
/// 第三种往后的记号色：`tintindex` i 是 `TINT_MARK + i × 0x010001`（0xBBGGRR，i 加在红、蓝上，左右对称），到 15 为止。
pub const TINT_MARK: u32 = 0x10FE10;

/// alts 用的模型，按顺序。
pub fn alt_models() -> Vec<String> {
    let frames = ["item_frame", "item_frame_map", "glow_item_frame", "glow_item_frame_map"].map(|n| format!("block/{n}"));
    (0..32).map(|i| format!("item/compass_{i:02}")).chain((0..64).map(|i| format!("item/clock_{i:02}"))).chain(["item/elytra_broken".into()]).chain(frames).chain(modded().iter().cloned()).chain(crate::tech::models().map(String::from)).collect()
}

/// 玩家看到的指南针、时钟现在是第几帧（客户端每刻更新）。
static FRAME: [AtomicU32; 2] = [AtomicU32::new(16), AtomicU32::new(0)];

pub fn set_frames(compass: u32, clock: u32) {
    FRAME[0].store(compass % 32, Relaxed);
    FRAME[1].store(clock % 64, Relaxed);
}

static VIS: crate::swap::Swap<Visuals> = crate::swap::Swap::new();
static VERSION: AtomicU32 = AtomicU32::new(0);

/// 程序启动时设置一次（先到的算数）；没设置过就用纯色的后备（没有 jar、单元测试）。
pub fn set(v: Visuals) {
    VIS.first(v);
}

/// 换资源包：换成新的一份。编号全变了，照旧的一份做的网格要重做；换之前先让后台的网格任务停下来。
/// 别的表（精灵、粒子）要先换，最后换这个，照它们算的缓存（[`crate::swap::PerLook`]）才会一起作废。
pub fn replace(v: Visuals) {
    VIS.replace(v);
    VERSION.fetch_add(1, std::sync::atomic::Ordering::Release);
}

/// 外观换过几次。
#[inline]
pub fn version() -> u32 {
    VERSION.load(std::sync::atomic::Ordering::Acquire)
}

#[inline]
pub fn visuals() -> &'static Visuals {
    match VIS.get() {
        Some(v) => v,
        None => VIS.first(fallback()),
    }
}

/// 每个露在外面的面铺一片树叶（两面）：朝向 6 × 样子 4 × 2 个四边形。
pub const CARD: u32 = 2;

/// 树叶是“实心芯 + 蓬松壳”：芯是不挖洞的整格方块，这里是壳。叶片斜着贴在面上，像鳞片一样盖住方块面和棱角。
pub fn leaf_cards(layer: u32, tint: u32) -> Vec<Quad> {
    use glam::{Quat, Vec3};
    const HALF: f32 = 0.86;
    let mut v = Vec::with_capacity(48);
    for dir in 0..6u32 {
        let n = Vec3::from(blocks::DIR_VEC[dir as usize].map(|v| v as f32));
        for k in 0..4 {
            let roll = (k as f32 * 97.0 + dir as f32 * 31.0 + 17.0).to_radians();
            let tilt = [0.42f32, 0.6, 0.34, 0.52][k];
            let q = Quat::from_rotation_arc(Vec3::Z, n) * Quat::from_rotation_z(roll) * Quat::from_rotation_x(tilt);
            let c = Vec3::splat(0.5) + n * [0.6, 0.54, 0.63, 0.57][k];
            let pos = [(-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (1.0, 1.0)].map(|(x, y)| (c + q * Vec3::new(x * HALF, y * HALF, 0.0)).to_array());
            let uv = [[-HALF, -HALF], [-HALF, HALF], [HALF, HALF], [HALF, -HALF]];
            let flags = dir | qflag::FLAT | qflag::CUTOUT | dir << qflag::SHADE | (tint >> 24) << qflag::CLIMATE | 3 << qflag::SWAY;
            let front = Quad { pos, uv, layer, flags, tint: tint & 0xffffff, pad: 0 };
            let mut back = Quad { pad: 1, ..front };
            back.pos.reverse();
            back.uv.reverse();
            v.extend([front, back]);
        }
    }
    v
}

/// 剔除规则表（烘焙器也用它）。
pub fn skip_table() -> Vec<u8> {
    let r = reg();
    let per: Vec<u8> = r
        .blocks
        .iter()
        .map(|b| {
            if b.is("IronBarsBlock") {
                2
            } else if b.is("MangroveRootsBlock") {
                3
            } else if b.is("LeavesBlock") {
                4
            } else if b.is("HalfTransparentBlock") || b.is("PowderSnowBlock") {
                1
            } else {
                0
            }
        })
        .collect();
    r.states.iter().map(|s| per[s.block as usize]).collect()
}

/// 纯色的后备样子：方块是单色立方体，物品没有模型。测试拿它做底，再补上要用的物品模型。
pub fn fallback() -> Visuals {
    let r = reg();
    let fluids = vec![FluidLook { still: 0, flowing: 0, whole: true, overlay: None, tint: [0.5, 0.3, 0.1] }; r.fluids.len() - blocks::FIRST_MOD as usize];
    let mut materials = fluid_materials(&fluids);
    let mut looks = vec![Look::None];
    let mut of_state = vec![0u32; r.states.len()];
    let color = |n: &str| match n {
        "grass_block" => [0.30, 0.55, 0.18],
        "dirt" => [0.40, 0.27, 0.16],
        "bedrock" => [0.15, 0.15, 0.15],
        "sand" => [0.82, 0.76, 0.52],
        _ => [0.42, 0.42, 0.44],
    };
    for b in &r.blocks {
        if !r.state(b.base).flag(flag::SOLID_RENDER) {
            continue;
        }
        let m = materials.len() as u16;
        materials.push(Material { base: u32::MAX, overlay: u32::MAX, flags: 0, tint: color(b.name) });
        looks.push(Look::Cube(Choice { total: 1, list: vec![(1, [m; 6])] }));
        for s in b.base..b.base + b.count {
            of_state[s as usize] = looks.len() as u32 - 1;
        }
    }
    let far_water = materials.len() as u16;
    materials.push(Material { base: u32::MAX, overlay: u32::MAX, flags: 0, tint: [0.05, 0.18, 0.5] });
    Visuals {
        quads: Vec::new(),
        materials,
        models: Vec::new(),
        looks,
        of_state,
        hidden: Default::default(),
        particle: vec![(0, 0xffffff); r.states.len()],
        items: vec![ItemLook::default(); r.items.len()],
        skip: skip_table(),
        plains: [0x57bd91, 0x2fab77],
        colormaps: Default::default(),
        far_water,
        roofs: Default::default(),
        fluids,
        branches: 0,
        cards: vec![u32::MAX; r.blocks.len()],
        shell: false,
        far_cubes: vec![None; r.blocks.len()],
        leaf_tints: vec![0; r.blocks.len()],
        alts: Vec::new(),
        held: vec![0; r.items.len()],
        held_looks: Vec::new(),
        turning: [u16::MAX; 2],
    }
}

impl Visuals {
    /// 流体在远景里的材质（岩浆一直是照水画的）。
    pub fn far_fluid(&self, kind: u8) -> u16 {
        match kind.checked_sub(blocks::FIRST_MOD) {
            Some(k) => self.fluids.len() as u16 + k as u16,
            None => self.far_water,
        }
    }

    /// 树叶的颜色（高 8 位：跟着哪种气候颜色变）。
    pub fn leaf_tint(&self, id: BlockId) -> u32 {
        self.leaf_tints[crate::reg().state(id).block as usize]
    }

    /// 这些状态不画模型（`RenderShape.INVISIBLE`）；破坏粒子、物品的样子不变。原来的样子记在 `hidden` 里。
    pub fn hide(&mut self, states: impl Iterator<Item = BlockId>) {
        let none = self.looks.iter().position(|l| matches!(l, Look::None)).unwrap_or_else(|| {
            self.looks.push(Look::None);
            self.looks.len() - 1
        });
        for id in states {
            let was = std::mem::replace(&mut self.of_state[id as usize], none as u32);
            self.hidden.entry(id).or_insert(was);
        }
    }

    #[inline]
    pub fn look(&self, id: BlockId) -> &Look {
        &self.looks[self.of_state[id as usize] as usize]
    }

    /// 烘好的样子，藏起来的也给。
    pub fn baked_look(&self, id: BlockId) -> &Look {
        self.hidden.get(&id).map_or_else(|| self.look(id), |&i| &self.looks[i as usize])
    }

    /// 原版 Block.shouldRenderFace：朝 `dir` 的面要不要画。
    #[inline]
    pub fn face_visible(&self, id: BlockId, nb: BlockId, dir: usize) -> bool {
        let r = reg();
        let o = r.states[nb as usize].occ[dir ^ 1];
        if o == 1 {
            return false;
        }
        match self.skip[id as usize] {
            0 => {}
            1 => {
                if r.same_block(id, nb) {
                    return false;
                }
            }
            2 => {
                let bars = r.same_block(id, nb) || (self.skip[nb as usize] == 2 && r.tag(id, "bars") && r.tag(nb, "bars"));
                if bars && (dir == 2 || dir == 3 || (r.is(id, blocks::DIR_NAMES[dir], "true") && r.is(nb, blocks::DIR_NAMES[dir ^ 1], "true"))) {
                    return false;
                }
            }
            // 照原版画时树叶之间的面也画（LeavesBlock.skipRendering，cutoutLeaves 开着）
            4 => {
                if self.shell && self.skip[nb as usize] == 4 {
                    return false;
                }
            }
            _ => {
                if r.same_block(id, nb) && (dir == 2 || dir == 3) {
                    return false;
                }
            }
        }
        if o == 0 {
            return true;
        }
        let own = r.states[id as usize].occ[dir];
        own == 0 || r.sticks_out(own, o)
    }

    /// 这个位置上用哪几个模型。门、高草这类两格高的方块用下半格的种子（两半选同一个）。
    pub fn pick_models(&self, id: BlockId, x: i32, y: i32, z: i32, f: impl FnMut(u32)) {
        self.pick_models_of(self.look(id), id, x, y, z, f);
    }

    /// 同 [`Self::pick_models`]，样子由外面给：单独画一个 [`Self::hide`] 过的方块时用 [`Self::baked_look`]。
    pub fn pick_models_of(&self, look: &Look, id: BlockId, x: i32, y: i32, z: i32, mut f: impl FnMut(u32)) {
        let Look::Parts { multi, parts } = look else { return };
        if parts.iter().all(|p| p.list.len() == 1) {
            parts.iter().for_each(|p| f(p.list[0].1));
            return;
        }
        let r = reg();
        let y = if r.is(id, "half", "upper") { y - 1 } else { y };
        let seed = pos_seed(x, y, z);
        let mut rnd = Lcg::new(seed);
        if *multi {
            let s = rnd.next_long();
            parts.iter().for_each(|p| f(*p.pick(&mut Lcg::new(s))));
        } else {
            parts.iter().for_each(|p| f(*p.pick(&mut rnd)));
        }
    }

    pub fn item(&self, id: BlockId) -> Option<&ItemLook> {
        let r = reg();
        let it = r.item_of(id)?;
        let i = (it as *const _ as usize - r.items.as_ptr() as usize) / std::mem::size_of::<blocks::Item>();
        match self.alt(i) {
            0 => self.items.get(i),
            k => self.alts.get(k as usize - 1),
        }
    }

    /// 拿在手上（ground = 扔在地上）时的样子：物品定义按显示位置分了的用手上那份，其余同 item。
    pub fn item_at(&self, id: BlockId, ground: bool) -> Option<&ItemLook> {
        let r = reg();
        let it = r.item_of(id)?;
        let i = (it as *const _ as usize - r.items.as_ptr() as usize) / std::mem::size_of::<blocks::Item>();
        match self.held.get(i).copied().unwrap_or(0) {
            h if h & !(1 << 31) != 0 && (!ground || h >> 31 != 0) && self.alt(i) == 0 => self.held_looks.get((h & !(1 << 31)) as usize - 1),
            _ => self.item(id),
        }
    }

    /// 会变样子的物品现在用 alts 里第几个（+1），0 = 不变。
    fn alt(&self, i: usize) -> u32 {
        let n = match self.turning.iter().position(|&t| t as usize == i) {
            Some(0) => COMPASS as u32 + FRAME[0].load(Relaxed),
            Some(_) => CLOCK as u32 + FRAME[1].load(Relaxed),
            None => return 0,
        };
        n + 1
    }

    /// 同上，按物品编号。
    pub fn frame(&self, id: BlockId) -> u32 {
        let r = reg();
        r.item_of(id).map_or(0, |it| self.alt((it as *const _ as usize - r.items.as_ptr() as usize) / std::mem::size_of::<blocks::Item>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 藏起来的方块在区块里没有模型；单独画它（展示实体）时拿得到烘好的那几份。
    #[test]
    fn hidden_block_keeps_its_baked_models() {
        let mut v = fallback();
        let id = reg().parse("white_banner").expect("方块表里有旗帜");
        v.of_state[id as usize] = v.looks.len() as u32;
        v.looks.push(Look::Parts { multi: false, parts: vec![Choice { total: 1, list: vec![(1, 7)] }] });
        let picked = |v: &Visuals, look: &Look| {
            let mut out = Vec::new();
            v.pick_models_of(look, id, 0, 0, 0, |m| out.push(m));
            out
        };
        assert_eq!(picked(&v, v.baked_look(id)), [7], "没藏时就是它自己的");

        v.hide([id].into_iter());
        let mut in_chunk: Vec<u32> = Vec::new();
        v.pick_models(id, 0, 0, 0, |m| in_chunk.push(m));
        assert!(in_chunk.is_empty(), "{in_chunk:?}");
        assert_eq!(picked(&v, v.baked_look(id)), [7]);
    }
}
