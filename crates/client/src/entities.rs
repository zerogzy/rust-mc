//! 掉落物和方块粒子（照原版 26.3）。
//!
//! 掉落物（ItemEntity）：
//! - Block.popResource：方块中心 ±0.25 随机，往下挪半个实体高（0.125）；初速 (±0.1, 0.2, ±0.1)；拾取冷却 10 刻；
//! - tick：重力 0.04；在地上且水平几乎不动时每 4 刻才动一次；摩擦 水平 0.98（着地 × 方块滑度 0.6）、竖直 0.98；
//!   着地往下的速度反弹 × −0.5；每 2 / 40 刻和附近同种掉落物合并；6000 刻消失；
//! - 玩家碰撞箱外扩 (1, 0.5, 1) 碰到、冷却结束、物品栏放得下 → 捡起（声音 entity.item.pickup，0.2，音调 ((r−r)×0.7+1)×2）；
//! - 画法（ItemEntityRenderer）：上下浮动 sin((刻+插值)/10 + 偏移)×0.1+0.1，绕 Y 转 (刻+插值)/20 + 偏移；
//!   方块按 display.ground（缩放 0.25、上移 3/16）；数量越多画越多份（1 / 2 / 3 / 4 / 5 份）。
//!
//! 方块粒子（TerrainParticle）：
//! - 破坏：形状里每 1/4 格一个，速度朝外 (相对位置 − 0.5) 加随机；挖掘中每刻在点中那一面敲出 1 个（power 0.2，大小 × 0.6）；
//! - 颜色 × 0.6（草方块不染色），贴图取方块粒子贴图里随机的 1/4 × 1/4 一块；大小 0.1×(0.5..1)×2 / 2；
//!   寿命 4/(r×0.9+0.1) 刻；重力 1（每刻 −0.04）；摩擦 0.98，着地水平再 × 0.7；有碰撞（0.2 格的盒子）。

use glam::{DVec3, IVec3, Vec3};
use sim::collide::{Aabb, Blocks, Ctx, collect, collide_with_shapes};
use world::BlockId;

use crate::blockitem::{self, Verts};
use crate::inventory::{Inventory, Stack};
use world::blocks::reg;
use world::visual::visuals;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }
    pub fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn d(&mut self) -> f64 {
        self.f() as f64
    }
    /// 正态分布。
    pub fn normal(&mut self) -> f64 {
        (-2.0 * self.d().max(1e-6).ln()).sqrt() * (std::f64::consts::TAU * self.d()).cos()
    }
}

/// Entity.move 的简化版（只和方块碰撞）：返回 (实际位移, 着地, 水平 x 撞了, 水平 z 撞了)。
fn move_box(w: &impl Blocks, bb: &Aabb, m: DVec3) -> (DVec3, bool, bool, bool) {
    let mut boxes = Vec::new();
    collect(w, &bb.expand_towards(m), Ctx::default(), &mut boxes);
    let r = collide_with_shapes(m, bb, &boxes);
    let on_ground = m.y != r.y && m.y < 0.0;
    (r, on_ground, m.x != r.x, m.z != r.z)
}

/// 碰箱压着传送带没有（Entity.checkInsideBlocks 的范围）。
pub fn on_belt(w: &impl Blocks, bb: &Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| sim::tech::conveyor::touches(w.block(x, y, z)))))
}

pub struct ItemEntity {
    pub pos: DVec3,
    pub old: DVec3,
    pub delta: DVec3,
    pub stack: Stack,
    pub age: u32,
    pub pickup_delay: u32,
    pub bob_offs: f32,
    pub on_ground: bool,
    pub id: u32,
    pub tick_count: u32,
    /// 正被捡起：飞向玩家的动画（ItemPickupParticle，3 刻）。
    pub picked: Option<u32>,
    crossed: bool,
    /// 这一刻挪完碰到了传送带：还没乘的摩擦（地面摩擦系数），等传送带改完速度再乘（Entity.move 里 checkInsideBlocks 在摩擦前）。
    pub on_belt: Option<f64>,
    /// 上一刻的 y。
    pub old_y: f64,
    pub fall: f32,
    /// PreventRemoteMovement：传送带上别被磁铁吸。
    pub no_magnet: bool,
    /// 分流带给它定的方向（persistentData conveyorDir）。
    pub split: Vec<(glam::IVec3, u8)>,
    /// 溜槽（chutePos / chuteTime / chuteGlitched）。
    pub chute: (Option<glam::IVec3>, u64, u64),
    /// 电磁铁（magnet_source = 哪个磁铁在吸、magnet_last_pulled = 吸到跟前那刻的 tickCount）。
    pub magnet: (Option<glam::IVec3>, u32),
}

const ITEM_W: f64 = 0.25;
const ITEM_H: f64 = 0.25;

impl ItemEntity {
    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, ITEM_W, ITEM_H)
    }

    pub fn pos_at(&self, pt: f64) -> DVec3 {
        self.old.lerp(self.pos, pt)
    }
}

#[derive(Clone)]
pub struct Particle {
    pub kind: Kind,
    pub pos: DVec3,
    pub old: DVec3,
    pub delta: DVec3,
    pub age: u32,
    pub lifetime: u32,
    pub size: f32,
    pub gravity: f32,
    pub color: [f32; 3],
    /// 贴图层（BIG 位 = 大图）和贴图里的 1/4 块偏移（0..3，可以是小数）。
    pub layer: u32,
    pub uo: f32,
    pub vo: f32,
    pub on_ground: bool,
    bb_half: f64,
    /// 转了多少（弧度）和每刻转多少。
    roll: f32,
    spin: f32,
    /// 落地（竖直速度被挡住）以后就再也不动（原版 stoppedByCollision）。
    stopped: bool,
    /// 烟花火花：要变成的颜色、拖尾 / 闪烁（fireworks.rs）。
    pub fade: [f32; 3],
    pub fx: u8,
}

/// 粒子是哪一种：方块碎屑，或者一串贴图（烟、音符、绿色闪光、打蜡的光点、爆炸）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Block,
    Smoke,
    Campfire,
    Note,
    Happy,
    Glow,
    Blast,
    Bubble,
    /// 食物碎渣（用物品的贴图）。
    Crumb,
    Flame,
    SmallFlame,
    CopperFlame,
    /// 岩浆蹦出来的火星。
    Lava,
    Dust,
    /// 沙子底下往下掉的灰。
    FallDust,
    /// 挂着的水滴 → 往下掉 → 落地；true = 岩浆。Drip 开头的是滴水石锥上的（落地有声音）。
    Hang(bool),
    DripHang(bool),
    Fall(bool),
    DripFall(bool),
    Land,
    Splash,
    EndRod,
    Firefly,
    Portal,
    /// 菌丝上的灰点。
    Mote,
    Spore,
    SporeAir,
    /// 水里的小点。
    Under,
    Heart,
    /// 暴击的星星。
    Crit,
    /// 烟花的火花、炸开那一下的闪光。
    Star,
    Flash,
    /// 蜂蜜滴：挂着 → 往下掉 → 落地；蜜蜂身上掉的花蜜。
    HoneyHang,
    HoneyFall,
    HoneyLand,
    Nectar,
    /// 锅里冒的热气；蹦床上的圈（平躺着），true = 大圈。
    Steam,
    Bounce(bool),
    /// 森罗汤锅冒的泡（StockpotParticle：5 帧、全亮、按汤底染色）。
    Stock,
    /// 森罗酒馆香薰：小的（IncenseParticle，几号香）、大的（0 松 1 银杏 2 猫薄荷 3 雪 4 蝴蝶 5 萤火 6 樱花）。
    Incense(u8),
    IncenseBig(u8),
    /// VibrationSignalParticle：从起点直线飞到终点（delta = 终点 - 起点），到了就没。
    Vibration,
    /// 沉浸原油 FluidSpill：整张液体静止贴图（layer = 贴图，uo/vo = U/V 范围），上升时穿方块。
    Spill,
    /// 沉浸原油 FlareFire：焚油烟囱的火（7 帧火 + 12 帧大烟），跟着全局的风飘；fade[0] = 起始竖直速度。
    Flare,
}

/// FlareFire 的贴图：flare_0..6，再 big_smoke_0..11。
static FLARE_ART: std::sync::LazyLock<Vec<Option<(u32, [f32; 2])>>> = std::sync::LazyLock::new(|| {
    let find = |n: String| SPRITES.get().and_then(|s| s.get(&n).copied());
    (0..7).map(|i| find(format!("ip/particle/flare_{i}"))).chain((0..12).map(|i| find(format!("particle/big_smoke_{i}")))).collect()
});

/// FlareFire.Wind：每 20 刻用 new Random(floor / ceil(游戏刻 / 20)) 取两个方向（0..360，当弧度用，照原样），中间插值。
pub fn flare_wind(time: u64) -> DVec3 {
    let java = |seed: i64| {
        let mut x = (seed as u64 ^ 0x5DEECE66D) & ((1 << 48) - 1);
        x = (x.wrapping_mul(0x5DEECE66D).wrapping_add(11)) & ((1 << 48) - 1);
        (x >> 24) as i32 as f32 * 5.960_464_5e-8
    };
    let g = time as f64 / 20.0;
    let (last, this) = (java(g.floor() as i64) * 360.0, java(g.ceil() as i64) * 360.0);
    let d = last as f64 + ((time % 20) as f32 / 20.0) as f64 * (this as f64 - last as f64);
    DVec3::new(d.sin() as f32 as f64 * 0.1, 0.0, d.cos() as f32 as f64 * 0.1)
}

impl World {
    /// FlareFire 构造：60 刻、半格大、随机初始转角和转速。
    pub fn flare_fire(&mut self, pos: DVec3, vy: f64) {
        let r = &mut self.rng;
        let spin = 0.25 * (r.f() - 0.5);
        let roll = 360.0 * r.f();
        let roll = roll + spin * r.f();
        let p = Particle {
            kind: Kind::Flare, pos, old: pos, delta: DVec3::ZERO, age: 0, lifetime: 60, size: 0.5, gravity: 0.0, color: [1.0; 3], layer: 0,
            uo: 0.0, vo: 0.0, on_ground: false, bb_half: 0.25, roll, spin, stopped: false, fade: [vy as f32, 0.0, 0.0], fx: 0,
        };
        self.pending.push(p);
    }
}

/// 香薰粒子的贴图（ParticleDescriptionGenerator 的顺序）：0..8 小的，8.. 大的。
const INCENSE: [&str; 19] = [
    "sakura", "pine", "ginkgo", "spore", "catnip", "snow_incense", "butterfly", "firefly",
    "pine_large/1", "pine_large/2", "pine_large/3", "ginkgo_large", "catnip_large", "snow_incense_large/1", "snow_incense_large/2",
    "butterfly_large/1", "butterfly_large/2", "butterfly_large/3", "firefly_large",
];
static INCENSE_ART: std::sync::LazyLock<Vec<Option<(u32, [f32; 2])>>> = std::sync::LazyLock::new(|| {
    let find = |n: String| SPRITES.get().and_then(|s| s.get(&n).copied());
    INCENSE.iter().map(|n| find(format!("tavern/particle/{n}"))).chain((0..12).map(|i| find(format!("particle/cherry_{i}")))).collect()
});

/// 粒子贴图在哪一层、占多大（烘焙完设置一次）。
pub static SPRITES: std::sync::OnceLock<std::collections::HashMap<String, (u32, [f32; 2])>> = std::sync::OnceLock::new();

/// 要烘焙进贴图数组的粒子贴图。
pub fn sprite_names() -> Vec<String> {
    let seq = |n: &str, k: u32| (0..k).map(|i| format!("{}/{n}_{i}", folder(n))).collect::<Vec<_>>();
    let one = ["note", "glint", "glow", "bubble", "flame", "copper_fire_flame", "lava", "drip_hang", "drip_fall", "drip_land", "firefly", "heart", "critical_hit", "flash", "vibration"].map(|n| format!("particle/{n}"));
    let poplar = ["red", "orange", "yellow"].iter().flat_map(|c| (1..5).map(move |i| format!("particle/{c}_poplar_{i}"))).collect();
    let leaves = [seq("leaf", 12), seq("cherry", 12), seq("pale_oak", 12), poplar].concat();
    let incense = INCENSE.iter().map(|n| format!("tavern/particle/{n}")).collect();
    [seq("generic", 8), seq("big_smoke", 12), seq("explosion", 16), one.into(), seq("splash", 4), seq("glitter", 8), leaves, seq("spark", 8), seq("steam", 5), seq("bounce", 3), seq("super_bounce", 6), seq("stockpot", 5), incense, (0..7).map(|i| format!("ip/particle/flare_{i}")).collect()].concat()
}

/// 这一串粒子贴图放在哪（后三种是家具模组的）。
fn folder(n: &str) -> &'static str {
    match n {
        "steam" | "bounce" | "super_bounce" => "furniture/particle",
        "stockpot" => "cookery/particle",
        _ => "particle",
    }
}

/// 一串粒子贴图（ART 里每串占 16 格）。
#[derive(Clone, Copy)]
enum Art {
    Generic,
    Campfire,
    Explosion,
    Splash,
    Glitter,
    Bubble,
    Note,
    Glint,
    Glow,
    Flame,
    CopperFlame,
    Lava,
    DripHang,
    DripFall,
    DripLand,
    Firefly,
    Heart,
    Crit,
    Spark,
    Flash,
    Steam,
    Bounce,
    SuperBounce,
    Stock,
    Vibration,
}

/// 按编号查贴图：下雨时一帧上万颗粒子，不能每颗都拼名字。
static ART: std::sync::LazyLock<Vec<Option<(u32, [f32; 2])>>> = std::sync::LazyLock::new(|| {
    #[rustfmt::skip]
    let names = ["generic", "big_smoke", "explosion", "splash", "glitter", "bubble", "note", "glint", "glow", "flame", "copper_fire_flame", "lava", "drip_hang", "drip_fall", "drip_land", "firefly", "heart", "critical_hit", "spark", "flash", "steam", "bounce", "super_bounce", "stockpot", "vibration"];
    let find = |n: String| SPRITES.get().and_then(|s| s.get(&n).copied());
    names.iter().flat_map(|n| (0..16).map(move |k| if k == 0 { find(format!("particle/{n}")).or_else(|| find(format!("{}/{n}_0", folder(n)))) } else { find(format!("{}/{n}_{k}", folder(n))) })).collect()
});

impl Kind {
    fn friction(self) -> f64 {
        match self {
            Kind::Smoke | Kind::Glow | Kind::Flame | Kind::SmallFlame | Kind::CopperFlame | Kind::Dust | Kind::Firefly | Kind::Stock => 0.96,
            Kind::Lava => 0.999,
            Kind::Mote => 0.99,
            Kind::EndRod | Kind::Star => 0.91,
            Kind::FallDust | Kind::SporeAir | Kind::Under | Kind::IncenseBig(2 | 4) => 1.0,
            Kind::Note => 0.66,
            Kind::Happy | Kind::Heart => 0.86,
            Kind::Crit => 0.7,
            Kind::Bubble => 0.85,
            Kind::Campfire => 1.0,
            _ => 0.98,
        }
    }
    /// 每刻往上飘多少。
    fn lift(self) -> f64 {
        match self {
            Kind::Smoke => 0.004,
            Kind::Bubble => 0.002,
            _ => 0.0,
        }
    }
    fn glows(self) -> bool {
        matches!(self, Kind::Vibration | Kind::Note | Kind::Happy | Kind::Glow | Kind::Blast | Kind::EndRod | Kind::Firefly | Kind::Star | Kind::Flash | Kind::Stock | Kind::IncenseBig(5))
            || matches!(self, Kind::Flame | Kind::SmallFlame | Kind::CopperFlame | Kind::Lava | Kind::Fall(true) | Kind::Hang(true) | Kind::DripHang(true) | Kind::DripFall(true))
    }
    /// 不管碰撞（火苗贴着火把头，不能被挡住）。
    fn ghost(self) -> bool {
        matches!(self, Kind::Vibration | Kind::Flame | Kind::SmallFlame | Kind::CopperFlame | Kind::EndRod | Kind::Mote | Kind::SporeAir | Kind::Under | Kind::Bounce(_) | Kind::Stock | Kind::Incense(_) | Kind::IncenseBig(2 | 4 | 5))
    }
}

impl Particle {
    fn sprite(&self) -> Option<(u32, [f32; 2])> {
        let at = |n: usize| (self.age as usize * n / self.lifetime.max(1) as usize).min(n - 1);
        let (name, k) = match self.kind {
            Kind::Block | Kind::Crumb => return None,
            Kind::Spill => return Some((self.layer, [self.uo, self.vo])),
            Kind::Flare => return FLARE_ART.get((self.age as usize * 18 / self.lifetime.max(1) as usize).min(18)).copied().flatten(),
            Kind::Smoke | Kind::Dust | Kind::FallDust => (Art::Generic, 7 - at(8)),
            Kind::Portal => (Art::Generic, self.uo as usize % 8),
            Kind::Mote | Kind::SporeAir | Kind::Under => (Art::Generic, 0),
            Kind::Campfire => (Art::Campfire, self.uo as usize % 12),
            Kind::Blast => (Art::Explosion, at(16)),
            Kind::Splash => (Art::Splash, self.uo as usize % 4),
            Kind::EndRod => (Art::Glitter, 7 - at(8)),
            Kind::Bubble => (Art::Bubble, 0),
            Kind::Note => (Art::Note, 0),
            Kind::Happy => (Art::Glint, 0),
            Kind::Glow => (Art::Glow, 0),
            Kind::Flame | Kind::SmallFlame => (Art::Flame, 0),
            Kind::CopperFlame => (Art::CopperFlame, 0),
            Kind::Lava => (Art::Lava, 0),
            Kind::Hang(_) | Kind::DripHang(_) => (Art::DripHang, 0),
            Kind::Fall(_) | Kind::DripFall(_) | Kind::Spore => (Art::DripFall, 0),
            Kind::Land => (Art::DripLand, 0),
            Kind::Firefly => (Art::Firefly, 0),
            Kind::Heart => (Art::Heart, 0),
            Kind::Crit => (Art::Crit, 0),
            Kind::Star if self.fx & crate::fireworks::TWINKLE != 0 && self.age >= self.lifetime / 3 && (self.age + self.lifetime) / 3 % 2 != 0 => return None,
            Kind::Star => (Art::Spark, 7 - at(8)),
            Kind::Flash => (Art::Flash, 0),
            Kind::HoneyHang => (Art::DripHang, 0),
            Kind::HoneyFall | Kind::Nectar => (Art::DripFall, 0),
            Kind::HoneyLand => (Art::DripLand, 0),
            Kind::Steam => (Art::Steam, 4 - at(5)),
            Kind::Bounce(false) => (Art::Bounce, 2 - at(3)),
            Kind::Bounce(true) => (Art::SuperBounce, 5 - at(6)),
            Kind::Stock => (Art::Stock, at(5)),
            Kind::Vibration => (Art::Vibration, 0),
            // 蝴蝶：每 5 刻换一帧翅膀
            Kind::IncenseBig(4) => return INCENSE_ART.get(15 + (self.age as usize / 5) % 3).copied().flatten(),
            Kind::Incense(_) | Kind::IncenseBig(_) => return INCENSE_ART.get(self.uo as usize).copied().flatten(),
        };
        ART.get(name as usize * 16 + k).copied().flatten()
    }

    /// 半透明的香薰粒子这一刻多不透明（IncenseParticle 最后 1/4 变淡，萤火一闪一闪）；None = 不透明。
    fn alpha(&self) -> Option<f32> {
        let s = self.age as f32 / self.lifetime.max(1) as f32;
        match self.kind {
            Kind::Incense(_) => Some(if s > 0.75 { 0.8 * (1.0 - (s - 0.75) * 4.0) } else { 0.8 }),
            Kind::IncenseBig(5) => {
                let flicker = (self.age as f32 * self.vo).sin() * 0.4 + 0.6;
                Some(if s > 0.8 { 0.9 * (1.0 - (s - 0.8) * 5.0) } else { 0.9 } * flicker)
            }
            _ => None,
        }
    }

    /// 这一刻画多大（各粒子的 getQuadSize；萤火虫、末地烛原版是变透明，这里变小）。
    fn size_at(&self, pt: f32) -> f32 {
        let s = ((self.age as f32 + pt) / self.lifetime.max(1) as f32).min(1.0);
        self.size
            * match self.kind {
                Kind::Flame | Kind::SmallFlame | Kind::CopperFlame => 1.0 - s * s * 0.5,
                Kind::Lava => 1.0 - s * s,
                Kind::Dust | Kind::FallDust => (s * 32.0).min(1.0),
                Kind::Portal => 1.0 - (1.0 - s) * (1.0 - s),
                Kind::EndRod => (1.5 - s).min(1.0),
                Kind::Flash => ((self.age as f32 + pt - 1.0) * 0.25 * std::f32::consts::PI).sin().max(0.0),
                Kind::Firefly => (s / 0.5).min((1.0 - s) / 0.3).min(1.0),
                _ => 1.0,
            }
    }
}

pub struct World {
    pub items: Vec<ItemEntity>,
    pub particles: Vec<Particle>,
    /// 新粒子先排队，这一刻末尾才加进去（加进去的那一刻不 tick）。
    pending: Vec<Particle>,
    pub rng: Rng,
    next_id: u32,
    /// 滴水石锥的水滴落地了：(在哪, 岩浆)。
    pub drips: Vec<(DVec3, bool)>,
    /// 蜂蜜滴落地了。
    pub honey: Vec<DVec3>,
    /// 正在放的烟花。
    pub shows: Vec<crate::fireworks::Show>,
    /// 几刻没响雨声了。
    pub rain_sound: u32,
    pub leaves: crate::foliage::Leaves,
    /// (秒, 风力)
    pub wind: [f32; 2],
    pub climate: Option<std::sync::Arc<gfx::ClimateMap>>,
    /// 命令和状态效果放的粒子（mod-effects-particles）。
    pub fx: crate::particles::Particles,
}

impl World {
    pub fn new() -> Self {
        Self { items: Vec::new(), particles: Vec::new(), pending: Vec::new(), rng: Rng::new(0x9E37_79B9_7F4A_7C15), next_id: 1, drips: Vec::new(), honey: Vec::new(), shows: Vec::new(), rain_sound: 0, leaves: Default::default(), wind: [0.0; 2], climate: None, fx: Default::default() }
    }

    /// Block.popResource（生存破坏方块掉落）。
    pub fn pop_resource(&mut self, pos: IVec3, stack: Stack) {
        let r = &mut self.rng;
        let mut nd = |a: f64, b: f64| a + r.d() * (b - a);
        let p = DVec3::new(pos.x as f64 + 0.5 + nd(-0.25, 0.25), pos.y as f64 + 0.5 + nd(-0.25, 0.25) - ITEM_H / 2.0, pos.z as f64 + 0.5 + nd(-0.25, 0.25));
        let delta = DVec3::new(self.rng.d() * 0.2 - 0.1, 0.2, self.rng.d() * 0.2 - 0.1);
        self.spawn_item(p, delta, stack, 10);
    }

    pub fn spawn_item(&mut self, pos: DVec3, delta: DVec3, stack: Stack, pickup_delay: u32) {
        let bob_offs = self.rng.f() * std::f32::consts::PI * 2.0;
        self.items.push(ItemEntity { pos, old: pos, delta, stack, age: 0, pickup_delay, bob_offs, on_ground: false, id: self.next_id, tick_count: 0, picked: None, crossed: false, on_belt: None, old_y: pos.y, fall: 0.0, no_magnet: false, split: Vec::new(), chute: (None, 0, 0), magnet: (None, 0) });
        self.next_id += 1;
    }

    fn terrain_particle(&mut self, pos: DVec3, xa: f64, ya: f64, za: f64, id: BlockId) -> Particle {
        let r = &mut self.rng;
        let lifetime = (4.0 / (r.f() * 0.9 + 0.1)) as u32;
        // Particle(level, x, y, z, xa, ya, za)
        let mut d = DVec3::new(xa + (r.d() * 2.0 - 1.0) * 0.4, ya + (r.d() * 2.0 - 1.0) * 0.4, za + (r.d() * 2.0 - 1.0) * 0.4);
        let speed = (r.d() + r.d() + 1.0) * 0.15;
        let len = d.length();
        if len > 1e-9 {
            d = d / len * speed * 0.4;
        }
        d.y += 0.1;
        let size = 0.1 * (r.f() * 0.5 + 0.5) * 2.0 / 2.0;
        let uo = r.f() * 3.0;
        let vo = r.f() * 3.0;
        let (layer, tint) = visuals().particle[id as usize];
        let color = [0, 8, 16].map(|k| (tint >> k & 255) as f32 / 255.0 * 0.6);
        Particle { kind: Kind::Block, pos, old: pos, delta: d, age: 0, lifetime, size, gravity: 1.0, color, layer, uo, vo, on_ground: false, bb_half: 0.1, roll: 0.0, spin: 0.0, stopped: false, fade: [0.0; 3], fx: 0 }
    }

    /// 方块碎屑（BlockParticleOption 的 TerrainParticle），跑酷动作踩起来的灰。
    pub fn dust(&mut self, pos: DVec3, v: DVec3, id: BlockId) {
        let q = self.terrain_particle(pos, v.x, v.y, v.z, id);
        self.pending.push(q);
    }

    /// 一颗粒子（各粒子类的构造函数）。v = 传进去的速度。
    pub fn spark(&mut self, kind: Kind, pos: DVec3, v: DVec3, color: [f32; 3]) {
        let p = new_spark(&mut self.rng, kind, pos, v, color);
        self.pending.push(p);
    }

    /// 先造出来，改一改再 add。
    pub fn make(&mut self, kind: Kind, pos: DVec3, v: DVec3, color: [f32; 3]) -> Particle {
        new_spark(&mut self.rng, kind, pos, v, color)
    }

    pub fn add(&mut self, p: Particle) {
        self.pending.push(p);
    }

    /// 模拟里冒出来的粒子（Level::puff）。spread = 散开多大，音符的 x 是音高 0..1。
    /// VibrationParticleOption：从 from 飞到 to，ticks 刻到（尺寸 0.3、全亮）。
    pub fn vibration(&mut self, from: DVec3, to: DVec3, ticks: u32) {
        let mut q = new_spark(&mut self.rng, Kind::Vibration, from, to - from, [1.0; 3]);
        q.lifetime = ticks;
        q.delta = to - from;
        q.size = 0.3;
        q.gravity = 0.0;
        self.pending.push(q);
    }

    /// addParticle(SMOKE / LARGE_SMOKE, pos, v)：一颗烟，带初速度。
    pub fn smoke_at(&mut self, large: bool, pos: DVec3, v: DVec3) {
        self.puff(if large { "large_smoke" } else { "smoke" }, pos, DVec3::ZERO, 1);
        if let Some(q) = self.pending.last_mut() {
            q.delta = q.delta * 0.1 + v;
        }
    }

    pub fn puff(&mut self, name: &str, pos: DVec3, spread: DVec3, count: u32) {
        // 森罗酒馆 TapDripParticle：龙头口挂一滴，18 刻后落下（照 DripParticle 的挂着 → 落下）
        if let Some(l) = match name { "tap_drip_water" => Some(false), "tap_drip_lava" => Some(true), _ => None } {
            for _ in 0..count {
                let mut q = new_spark(&mut self.rng, Kind::Hang(l), pos, DVec3::ZERO, [0.2, 0.3, 1.0]);
                q.lifetime = 18;
                self.pending.push(q);
            }
            return;
        }
        // 沉浸工程状态单元：DustParticleOptions(红, 0.5)，sendParticles 的偏移按正态分布
        if name == "ie_rs_dust" {
            for _ in 0..count {
                let r = &mut self.rng;
                let mut gauss = || (-2.0 * (1.0 - r.d()).ln()).sqrt() * (std::f64::consts::TAU * r.d()).cos();
                let off = DVec3::new(gauss(), gauss(), gauss()) * spread;
                self.spark(Kind::Dust, pos + off, DVec3::ZERO, [1.0, 0.0, 0.0]);
                if let Some(q) = self.pending.last_mut() {
                    q.size *= 0.5;
                }
            }
            return;
        }
        // 原版 rain（WaterDropParticle）：压榨桶溅的水
        if name == "splash" || name == "rain" {
            (0..count).for_each(|_| self.spark(Kind::Splash, pos, DVec3::ZERO, [1.0; 3]));
            return;
        }
        for _ in 0..count.min(64) {
            let r = &mut self.rng;
            let mut g = || r.f() as f64 * 2.0 - 1.0;
            let off = DVec3::new(g(), g(), g()) * spread;
            let v = DVec3::new(g(), g(), g());
            let k = self.rng.f();
            let life = 1.0 / (self.rng.f() * 0.8 + 0.2);
            let base = Particle {
                kind: Kind::Smoke, pos: pos + off, old: pos + off, delta: v * 0.02, age: 0, lifetime: (8.0 * life) as u32, size: 0.15 * (k * 0.5 + 0.5),
                gravity: 0.0, color: [k * 0.3; 3], layer: 0, uo: 0.0, vo: 0.0, on_ground: false, bb_half: 0.1, roll: 0.0, spin: 0.0, stopped: false, fade: [0.0; 3], fx: 0,
            };
            let p = match name {
                "smoke" => base,
                "large_smoke" => Particle { size: base.size * 2.5, ..base },
                // CloudParticle：白的、大一圈、活得久
                "cloud" => Particle { color: [1.0 - k * 0.3; 3], size: base.size * 1.875, delta: v * 0.1, lifetime: (8.0 / (k * 0.8 + 0.3) * 2.5) as u32, ..base },
                "campfire" => Particle {
                    kind: Kind::Campfire, delta: DVec3::new(v.x * 0.0025, 0.07 + k as f64 * 0.002, v.z * 0.0025), lifetime: 80 + (k * 50.0) as u32, size: 0.5, color: [0.9; 3],
                    uo: (k * 12.0).floor(), ..base
                },
                "note" => {
                    let t = spread.x as f32;
                    let c = |o: f32| (((t + o) * std::f32::consts::TAU).sin() * 0.65 + 0.35).max(0.0);
                    Particle { kind: Kind::Note, pos, old: pos, delta: DVec3::new(0.0, 0.2, 0.0), lifetime: 6, size: 0.15, color: [c(0.0), c(1.0 / 3.0), c(2.0 / 3.0)], ..base }
                }
                // 森罗物语 CookingParticle：白色的 generic 烟，慢、活 50 刻
                // 森罗汤锅的泡：按汤底 / 炖着 / 炖好染色（StockpotVisuals、ModSoupBases 的颜色）
                n if n.starts_with("stock_") => {
                    let c = match n {
                        "stock_lava" => 0xFF_9838,
                        "stock_milk" => 0xFF_F2D6,
                        "stock_cooking" => 0xFF_EBC3,
                        "stock_finished" => 0xF4_AA8B,
                        "stock_rice" => 0xE9_E3DB,
                        _ => 0x3F_76E4,
                    };
                    let rgb = [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0];
                    let g = DVec3::new(v.x * 0.05, 0.0, v.z * 0.05);
                    Particle { kind: Kind::Stock, pos: pos + g, old: pos + g, delta: DVec3::ZERO, color: rgb, lifetime: 6 + (k * 4.0) as u32, size: 0.1 * (0.9 + k * 0.2), ..base }
                }
                "cooking" => Particle { color: [1.0; 3], delta: v * 0.002, lifetime: 50, size: base.size * 0.75, ..base },
                "happy" | "composter" => Particle { kind: Kind::Happy, color: [1.0; 3], size: 0.1 * (k * 0.5 + 0.5), lifetime: (8.0 * life) as u32 + 8, ..base },
                "wax_on" => Particle { kind: Kind::Glow, color: [0.91, 0.55, 0.08], lifetime: 10 + (k * 10.0) as u32, ..base },
                "wax_off" => Particle { kind: Kind::Glow, color: [1.0, 0.9, 1.0], lifetime: 10 + (k * 10.0) as u32, ..base },
                "scrape" => Particle { kind: Kind::Glow, color: [0.29, 0.58, 0.51], lifetime: 10 + (k * 10.0) as u32, ..base },
                // HeartParticle / CritParticle
                "heart" => Particle { kind: Kind::Heart, delta: DVec3::new(0.0, 0.1, 0.0), color: [1.0; 3], size: 0.15, lifetime: 16, ..base },
                "crit" => Particle { kind: Kind::Crit, delta: v * 0.4, gravity: 0.5, color: [0.6 + k * 0.3; 3], size: 0.075 + k * 0.05, lifetime: (6.0 / (k * 0.8 + 0.6)) as u32, ..base },
                "bubble" => Particle { kind: Kind::Bubble, delta: v * 0.05, color: [1.0; 3], size: 0.02 + k * 0.06, ..base },
                "spark" => Particle { kind: Kind::Glow, color: [1.0, 0.9, 1.0], delta: v * 0.1, lifetime: 2 + (k * 3.0) as u32, ..base },
                // EndRodParticle（森罗烧烤无敌挡伤害时冒的，speed 0.03）
                "end_rod" => new_spark(&mut self.rng, Kind::EndRod, pos + off, v * 0.03, [1.0; 3]),
                // SpellParticle（effect）：没这套图，用白色的光点近似，往上飘
                "effect" => Particle { kind: Kind::Glow, color: [1.0; 3], delta: DVec3::new(v.x * 0.1, 0.1 + k as f64 * 0.05, v.z * 0.1), lifetime: (8.0 / (k * 0.8 + 0.2)) as u32, ..base },
                // BubblePopParticle：没这套图，用一闪就没的小泡近似
                // 屠宰工艺的血：FALLING_LAVA / FALLING_DRIPSTONE_LAVA（直接从落下那段开始）
                "falling_lava" => new_spark(&mut self.rng, Kind::Fall(true), pos + off, DVec3::ZERO, HOT),
                "falling_dripstone_lava" => new_spark(&mut self.rng, Kind::DripFall(true), pos + off, DVec3::ZERO, HOT),
                "bubble_pop" => Particle { kind: Kind::Bubble, delta: DVec3::ZERO, color: [1.0; 3], size: 0.05, lifetime: 4, ..base },
                // 监守者音爆（SonicBoomParticle）：没这张图，用爆炸的一帧近似
                "sonic_boom" => Particle { kind: Kind::Blast, delta: DVec3::ZERO, color: [0.55, 0.85, 0.9], lifetime: 16, size: 1.5, ..base },
                "blast" => Particle { kind: Kind::Blast, delta: DVec3::ZERO, color: [0.6 + k * 0.4; 3], lifetime: 6 + (k * 4.0) as u32, size: 2.0 * (1.0 - k * 0.5), ..base },
                _ => base,
            };
            self.pending.push(p);
        }
    }

    /// IncenseBlock.animateTick：三分之一的机会冒一颗小的；开着的话再在周围 32 格撒 5 颗大的。
    pub fn incense(&mut self, name: &str, mid: DVec3, open: bool) {
        let Some(n) = ["sakura", "pine", "ginkgo", "spore", "catnip", "snow", "butterfly", "firefly"].iter().position(|k| name.strip_suffix("_incense") == Some(k)) else { return };
        let r = &mut self.rng;
        if r.f() < 1.0 / 3.0 {
            let mut gauss = || (-2.0 * (1.0 - r.d()).ln()).sqrt() * (std::f64::consts::TAU * r.d()).cos();
            let (gx, gz) = (gauss(), gauss());
            let v = DVec3::new(gx * 0.01, 0.02 + r.d() * 0.01, gz * 0.01);
            let size = 0.15 + r.f() * 0.05;
            let lifetime = 40 + (r.f() * 20.0) as u32;
            let mut q = new_spark(r, Kind::Incense(n as u8), mid, DVec3::ZERO, [1.0; 3]);
            (q.delta, q.size, q.lifetime, q.uo) = (v, size, lifetime, n as f32);
            self.pending.push(q);
        }
        if !open {
            return;
        }
        // 萤火的大粒子只在 -0.67..+4.67 高，别的 -2..+14
        let (y0, yr) = if n == 7 { (-0.67, 5.33) } else { (-2.0, 16.0) };
        for _ in 0..5 {
            let r = &mut self.rng;
            let at = mid + DVec3::new((r.d() - 0.5) * 32.0, y0 + r.d() * yr, (r.d() - 0.5) * 32.0);
            let q = match n {
                // 孢子：原版的孢子花粒子
                3 => new_spark(r, Kind::SporeAir, at - DVec3::Y * 0.125, DVec3::new(0.0, -0.8, 0.0), [0.32, 0.5, 0.22]),
                // 猫薄荷、蝴蝶：IncenseSuspendedParticle（和孢子花一样慢慢往下沉）
                4 | 6 => {
                    let mut q = new_spark(r, Kind::SporeAir, at - DVec3::Y * 0.125, DVec3::new(0.0, -0.8, 0.0), [1.0; 3]);
                    q.kind = Kind::IncenseBig(if n == 4 { 2 } else { 4 });
                    q.uo = 12.0;
                    q
                }
                7 => {
                    let mut q = new_spark(r, Kind::IncenseBig(5), at, DVec3::ZERO, [1.0; 3]);
                    (q.delta, q.lifetime, q.size, q.uo, q.vo) = (DVec3::ZERO, 60 + (r.f() * 40.0) as u32, 0.08 + r.f() * 0.04, 18.0, 0.3 + r.f() * 0.4);
                    q
                }
                // 樱花（原版樱花叶）、松针、银杏（大 1.5 倍）、雪：CherryParticle
                _ => {
                    let (big, frames, first) = match n {
                        0 => (6, 12, 19),
                        1 => (0, 3, 8),
                        2 => (1, 1, 11),
                        _ => (3, 2, 13),
                    };
                    let mut q = new_spark(r, Kind::IncenseBig(big), at, DVec3::ZERO, [1.0; 3]);
                    let size = if r.f() < 0.5 { 0.05 } else { 0.075 } * if n == 2 { 1.5 } else { 1.0 };
                    (q.delta, q.lifetime, q.size, q.bb_half) = (DVec3::ZERO, 300, size, size as f64 / 2.0);
                    q.uo = (first + (r.f() * frames as f32) as usize) as f32;
                    q.fade = [(r.f() - 0.5) * 0.002, r.f(), (r.f() - 0.5) * 0.1];
                    q
                }
            };
            self.pending.push(q);
        }
    }

    /// Level.addDestroyBlockEffect：形状的每个盒子里每 1/4 格一个粒子（每个方向至少 2 个）。
    pub fn destroy_particles(&mut self, pos: IVec3, id: BlockId) {
        for b in reg().outline(id) {
            let size: [f64; 3] = std::array::from_fn(|a| ((b[a + 3] - b[a]) as f64).min(1.0));
            let n = size.map(|s| ((s / 0.25).ceil() as i32).max(2));
            for xx in 0..n[0] {
                for yy in 0..n[1] {
                    for zz in 0..n[2] {
                        let rel = DVec3::new((xx as f64 + 0.5) / n[0] as f64, (yy as f64 + 0.5) / n[1] as f64, (zz as f64 + 0.5) / n[2] as f64);
                        let p = pos.as_dvec3() + rel * DVec3::from(size) + DVec3::new(b[0] as f64, b[1] as f64, b[2] as f64);
                        let part = self.terrain_particle(p, rel.x - 0.5, rel.y - 0.5, rel.z - 0.5, id);
                        self.pending.push(part);
                    }
                }
            }
        }
    }

    /// 树砸到地上：木屑、碎叶，再扬起一片叶子。太多就隔几格取一格。
    pub fn crash(&mut self, wood: &[(DVec3, BlockId)], leaves: &[(DVec3, BlockId)]) {
        for (list, most, each) in [(wood, 40, 10), (leaves, 60, 8)] {
            for &(p, id) in list.iter().step_by(list.len() / most + 1) {
                for _ in 0..each {
                    let o = DVec3::new(self.rng.d(), self.rng.d(), self.rng.d()) - 0.5;
                    let q = self.terrain_particle(p + o, o.x, o.y, o.z, id);
                    self.pending.push(q);
                }
            }
        }
        for &(p, id) in leaves.iter().step_by(leaves.len() / 90 + 1) {
            self.shed(p, id);
        }
    }

    /// 掉一片这种树的叶子。
    pub fn shed(&mut self, p: DVec3, id: BlockId) {
        let n = reg().block(id).name;
        let kind = match n {
            "cherry_leaves" => 1,
            "pale_oak_leaves" => 2,
            "red_poplar_leaves" => 3,
            "orange_poplar_leaves" => 4,
            "yellow_poplar_leaves" => 5,
            _ => 0,
        };
        let c = match kind {
            0 if n.contains("azalea") => [0.439, 0.573, 0.176],
            0 => crate::foliage::leaf_color(&self.climate, id, p),
            _ => [1.0; 3],
        };
        self.leaves.shed(&mut self.rng, p, kind, c);
    }

    /// Level.addBreakingBlockEffect：挖掘时在点中那一面敲出一个（setPower(0.2).scale(0.6)）。
    pub fn crack_particle(&mut self, pos: IVec3, face: IVec3, id: BlockId) {
        let boxes = reg().outline(id);
        if boxes.is_empty() {
            return;
        }
        let r = &mut self.rng;
        let lo = DVec3::from_array(std::array::from_fn(|a| boxes.iter().map(|b| b[a] as f64).fold(f64::MAX, f64::min)));
        let hi = DVec3::from_array(std::array::from_fn(|a| boxes.iter().map(|b| b[a + 3] as f64).fold(f64::MIN, f64::max)));
        // 原版：x = pos.x + random × (宽 − 0.2) + 0.1 + minX；点中的那个轴贴到面外 0.1。
        let mut p = pos.as_dvec3() + DVec3::new(r.d(), r.d(), r.d()) * (hi - lo - 0.2) + 0.1 + lo;
        for a in 0..3 {
            match face[a] {
                -1 => p[a] = pos[a] as f64 + lo[a] - 0.1,
                1 => p[a] = pos[a] as f64 + hi[a] + 0.1,
                _ => {}
            }
        }
        let mut part = self.terrain_particle(p, 0.0, 0.0, 0.0, id);
        // setPower(0.2)
        part.delta.x *= 0.2;
        part.delta.y = (part.delta.y - 0.1) * 0.2 + 0.1;
        part.delta.z *= 0.2;
        // scale(0.6)
        part.size *= 0.6;
        part.bb_half = 0.1 * 0.6;
        self.pending.push(part);
    }

    /// LivingEntity.spawnItemParticles：吃东西时嘴边掉的渣。
    pub fn crumbs(&mut self, p: &sim::player::Player, id: BlockId, count: u32) {
        let Some(layer) = visuals().item(id).and_then(|l| blockitem::quads(l).next()).map(|q| (q.layer, q.tint_rgb())) else { return };
        let turn = glam::DQuat::from_rotation_y(-(p.y_rot as f64).to_radians()) * glam::DQuat::from_rotation_x((p.x_rot as f64).to_radians());
        let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
        for _ in 0..count {
            let r = &mut self.rng;
            let v = turn * DVec3::new((r.d() - 0.5) * 0.1, r.d() * 0.1 + 0.1, 0.0) + DVec3::Y * 0.05;
            let at = eye + turn * DVec3::new((r.d() - 0.5) * 0.3, -r.d() * 0.6 - 0.3, 0.6);
            let mut q = self.terrain_particle(at, 0.0, 0.0, 0.0, world::STONE);
            (q.kind, q.layer, q.color, q.delta) = (Kind::Crumb, layer.0, layer.1, v);
            q.size *= 0.5;
            self.pending.push(q);
        }
    }

    /// ClientProxy.spawnSpillParticles：喷出来的液体（FluidSpill：活 50 刻、0.25 大、每刻缩到 0.97）。
    pub fn spill(&mut self, pos: IVec3, f: u16, n: u32, y_off: f32, flow: i32) {
        if f == 0 {
            return;
        }
        let (tex, c) = crate::home::ie::fluid_tex(f);
        let Some(&(layer, k)) = SPRITES.get().and_then(|s| s.get(&tex)) else { return };
        let color = [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0];
        for _ in 0..n {
            let r = &mut self.rng;
            let xa = (r.f() - 0.5) / 2.0;
            let ya = 0.25 + (0.5 + r.f() * 0.25) * flow as f32 / 800.0;
            let za = (r.f() - 0.5) / 2.0;
            let rx = (r.f() - 0.5) * 0.5;
            let rz = (r.f() - 0.5) * 0.5;
            let at = DVec3::new(pos.x as f64 + 0.5 + rx as f64, pos.y as f64 + y_off as f64, pos.z as f64 + 0.5 + rz as f64);
            let v = DVec3::new(xa as f64, ya as f64, za as f64);
            let mut q = self.terrain_particle(at, 0.0, 0.0, 0.0, world::STONE);
            // Particle 构造时的随机速度被 FluidSpill 的 yd = motionY 盖掉 y；x、z 照 Particle(…, xa, ya, za) 叠上
            q.delta = DVec3::new(q.delta.x + v.x, v.y, q.delta.z + v.z);
            (q.kind, q.layer, q.uo, q.vo, q.color, q.lifetime, q.size, q.gravity, q.bb_half) = (Kind::Spill, layer, k[0], k[1], color, 50, 0.25, 1.0, 0.25);
            self.pending.push(q);
        }
    }

    /// 沉浸工程 SparksParticle：照给的速度飞 16 刻，全亮（颜色取中间那段的橙黄）。
    pub fn ie_spark(&mut self, pos: DVec3, v: DVec3) {
        let mut q = new_spark(&mut self.rng, Kind::Glow, pos, v, [1.0, 0.7, 0.1]);
        (q.delta, q.lifetime) = (v, 16);
        self.pending.push(q);
    }

    /// CAMPFIRE_COSY_SMOKE：照给的速度（y 多一点 0..1/500）。
    pub fn cosy_smoke(&mut self, pos: DVec3, v: DVec3) {
        self.puff("campfire", pos, DVec3::ZERO, 1);
        let k = self.rng.f() as f64 / 500.0;
        if let Some(q) = self.pending.last_mut() {
            (q.pos, q.old, q.delta) = (pos, pos, v + DVec3::new(0.0, k, 0.0));
        }
    }

    /// ItemParticleOption：东西的碎渣，照给的速度。
    pub fn item_crack(&mut self, pos: DVec3, v: DVec3, id: BlockId) {
        let Some((layer, color)) = visuals().item(id).and_then(|l| blockitem::quads(l).next()).map(|q| (q.layer, q.tint_rgb())) else { return };
        // BreakingItemParticle(…, xa, ya, za)：Particle 自带的随机速度 × 0.1 再加上给的
        let mut q = self.terrain_particle(pos, 0.0, 0.0, 0.0, world::STONE);
        (q.kind, q.layer, q.color, q.delta) = (Kind::Crumb, layer, color, q.delta * 0.1 + v);
        q.size *= 0.5;
        self.pending.push(q);
    }

    /// 东西摔碎了（蛋、土块）：往四周蹦渣。
    pub fn bits(&mut self, pos: DVec3, id: BlockId, count: u32) {
        let Some((layer, color)) = visuals().item(id).and_then(|l| blockitem::quads(l).next()).map(|q| (q.layer, q.tint_rgb())) else { return };
        for _ in 0..count {
            let mut q = self.terrain_particle(pos, 0.0, 0.0, 0.0, world::STONE);
            (q.kind, q.layer, q.color) = (Kind::Crumb, layer, color);
            q.size *= 0.5;
            self.pending.push(q);
        }
    }

    /// Player.die → Inventory.dropAll：往四周随便撒。
    /// 起点 `pos` 是死的那一刻玩家眼睛下 0.3 处（`sim::level::Event::Scatter` 带着，处理时玩家可能已经重生了）。
    pub fn scatter_from(&mut self, pos: DVec3, stack: Stack) {
        let (k, a) = (self.rng.d() * 0.5, self.rng.d() * std::f64::consts::TAU);
        self.spawn_item(pos, DVec3::new(-a.sin() * k, 0.2, a.cos() * k), stack, 40);
    }

    /// Player.drop（Q / Ctrl+Q / 界面里丢出）：从眼睛下 0.3 处朝视线扔出，拾取冷却 40。
    pub fn throw(&mut self, p: &sim::player::Player, stack: Stack) {
        let eye_y = p.pos.y + p.eye_height_target() as f64;
        let pos = DVec3::new(p.pos.x, eye_y - 0.3, p.pos.z);
        let (yaw, pitch) = ((p.y_rot as f64).to_radians(), (p.x_rot as f64).to_radians());
        let dir = self.rng.d() * std::f64::consts::PI * 2.0;
        let p2 = 0.02 * self.rng.d();
        let (r1, r2) = (self.rng.d(), self.rng.d());
        let delta = DVec3::new(
            -yaw.sin() * pitch.cos() * 0.3 + dir.cos() * p2,
            -pitch.sin() * 0.3 + 0.1 + (r1 - r2) * 0.1,
            yaw.cos() * pitch.cos() * 0.3 + dir.sin() * p2,
        );
        self.spawn_item(pos, delta, stack, 40);
    }

    /// 每游戏刻。返回这一刻捡起来的东西（播声音用）。
    /// `p` 是玩家（碰撞箱、捡起事件里的玩家，mod-interaction-events design.md D7）。
    pub fn tick(&mut self, w: &impl crate::interact::EditWorld, p: &sim::player::Player, player_alive: bool, inv: &mut Inventory, lv: &mut sim::level::Level, infinite: bool) -> Vec<DVec3> {
        let player_box = &p.bbox();
        let mut picked = Vec::new();
        let feet = DVec3::new((player_box.min.x + player_box.max.x) / 2.0, player_box.min.y, (player_box.min.z + player_box.max.z) / 2.0);
        self.leaves.tick(w, &mut self.rng, feet, self.wind);
        self.fx.tick(w, (p.pos, p.delta), p.pos + DVec3::Y * p.eye_height_target() as f64);
        // 粒子
        let (pending, rng, drips, honey) = (&mut self.pending, &mut self.rng, &mut self.drips, &mut self.honey);
        let wind = flare_wind(lv.time);
        self.particles.retain_mut(|p| {
            p.old = p.pos;
            let a = p.age;
            p.age += 1;
            if a >= p.lifetime {
                match p.kind {
                    Kind::Hang(l) => pending.push(new_spark(rng, Kind::Fall(l), p.pos, p.delta, if l { HOT } else { p.color })),
                    Kind::DripHang(l) => pending.push(new_spark(rng, Kind::DripFall(l), p.pos, p.delta, if l { HOT } else { p.color })),
                    Kind::HoneyHang => pending.push(new_spark(rng, Kind::HoneyFall, p.pos, p.delta, HONEY_FALL)),
                    _ => {}
                }
                return false;
            }
            p.roll += p.spin;
            let cell = p.pos.floor().as_ivec3();
            match p.kind {
                // FlareFire.tick：快没的时候变成灰的烟；按年龄朝风吹的方向挪、往上的速度越来越小（会撞方块）
                Kind::Flare => {
                    if p.age + 36 == p.lifetime {
                        p.color = [0.4 * rng.f(); 3];
                    }
                    let f = a as f64 / p.lifetime as f64;
                    let want = DVec3::new(wind.x * f, p.fade[0] as f64 * (1.0 - f), wind.z * f);
                    let bb = Aabb::new(p.pos - DVec3::new(p.bb_half, 0.0, p.bb_half), p.pos + DVec3::new(p.bb_half, p.bb_half * 2.0, p.bb_half));
                    let (m, ground, _, _) = move_box(w, &bb, want);
                    p.pos += m;
                    p.on_ground = ground;
                    return true;
                }
                Kind::Vibration => {
                    p.pos += p.delta / p.lifetime.max(1) as f64;
                    return true;
                }
                // PortalParticle：从外面飞回起点，路线只看年龄（delta 是最远的偏移）
                Kind::Portal => {
                    let off = |t: f64| p.delta * (1.0 + t - t * t * 2.0) + DVec3::Y * (1.0 - t);
                    let t = p.age as f64 / p.lifetime as f64;
                    p.pos += off(t) - if a == 0 { DVec3::ZERO } else { off(t - 1.0 / p.lifetime as f64) };
                    if a == 0 {
                        p.old = p.pos;
                    }
                    return true;
                }
                // IncenseParticle.tick：不碰撞，横着随便晃一点、阻力 0.95，往上慢慢飘
                Kind::Incense(_) => {
                    p.delta.x += (rng.d() - 0.5) * 0.001;
                    p.delta.z += (rng.d() - 0.5) * 0.001;
                    p.delta.y += 0.04 * 0.002;
                    p.pos += p.delta;
                    p.delta.x *= 0.95;
                    p.delta.z *= 0.95;
                    return true;
                }
                // FireflyIncenseLargeParticle.tick
                Kind::IncenseBig(5) => {
                    p.delta.x += (rng.d() - 0.5) * 0.002;
                    p.delta.z += (rng.d() - 0.5) * 0.002;
                    p.delta.y += (rng.d() - 0.5) * 0.0005 + 0.04 * 0.001;
                    p.pos += p.delta;
                    p.delta.x *= 0.96;
                    p.delta.z *= 0.96;
                    return true;
                }
                // CherryParticle.tick：越落越往一边飘，转着落，落地或撞墙就没
                Kind::IncenseBig(0 | 1 | 3 | 6) => {
                    let f = (a as f32 / 300.0).min(1.0).powf(1.25) as f64 * 2.0;
                    let ang = (p.fade[1] as f64 * 60.0).to_radians();
                    p.delta.x += ang.cos() * f * 0.0025;
                    p.delta.z += ang.sin() * f * 0.0025;
                    p.delta.y -= 7.5e-4;
                    // fade：转速的加速度、往哪边飘、转速；roll 每刻转 转速/20
                    p.fade[2] += p.fade[0] / 20.0;
                    p.spin = p.fade[2] / 20.0;
                    let bb = Aabb::new(p.pos - DVec3::new(p.bb_half, 0.0, p.bb_half), p.pos + DVec3::new(p.bb_half, p.bb_half * 2.0, p.bb_half));
                    let (m, ground, hx, hz) = move_box(w, &bb, p.delta);
                    p.pos += m;
                    return !(ground || a > 0 && (hx || hz));
                }
                Kind::Hang(true) | Kind::DripHang(true) => {
                    let n = a as f32;
                    p.color = [1.0, 16.0 / (n + 16.0), 4.0 / (n + 8.0)];
                }
                Kind::Firefly => {
                    if w.block(cell.x, cell.y, cell.z) != world::AIR {
                        return false;
                    }
                    if a == 0 || rng.f() > 0.95 {
                        p.delta = DVec3::new(rng.d(), rng.d(), rng.d()) * 0.1 - 0.05;
                    }
                }
                Kind::Lava if rng.f() > p.age as f32 / p.lifetime as f32 => {
                    let k = rng.f() * 0.3;
                    let mut s = new_spark(rng, Kind::Smoke, p.pos, DVec3::ZERO, [k; 3]);
                    (s.delta, s.lifetime) = (p.delta, (8.0 / (rng.f() * 0.8 + 0.2)) as u32);
                    pending.push(s);
                }
                Kind::Under if sim::fluid::fluid_of(w.block(cell.x, cell.y, cell.z)).is_none() => return false,
                _ => {}
            }
            p.delta.y -= 0.04 * p.gravity as f64;
            if p.kind == Kind::FallDust {
                p.delta.y = p.delta.y.max(-0.14);
            }
            if p.kind.ghost() || (p.kind == Kind::Spill && p.delta.y > 0.0) {
                p.pos += p.delta;
            } else if !p.stopped {
                let bb = Aabb::new(p.pos - DVec3::new(p.bb_half, 0.0, p.bb_half), p.pos + DVec3::new(p.bb_half, p.bb_half * 2.0, p.bb_half));
                let (m, ground, hx, hz) = move_box(w, &bb, p.delta);
                if p.delta.y.abs() >= 1e-5 && m.y.abs() < 1e-5 {
                    p.stopped = true;
                }
                p.pos += m;
                p.on_ground = ground;
                if hx {
                    p.delta.x = 0.0;
                }
                if hz {
                    p.delta.z = 0.0;
                }
            }
            match p.kind {
                Kind::Hang(_) | Kind::DripHang(_) | Kind::HoneyHang => p.delta *= 0.02,
                Kind::Spill => p.size *= 0.97,
                Kind::Star => pending.extend(crate::fireworks::age(p)),
                Kind::Nectar if p.on_ground => return false,
                Kind::HoneyFall if p.on_ground => {
                    pending.push(new_spark(rng, Kind::HoneyLand, p.pos, DVec3::ZERO, HONEY_LAND));
                    honey.push(p.pos);
                    return false;
                }
                Kind::Splash if p.on_ground && rng.f() < 0.5 => return false,
                Kind::Fall(l) | Kind::DripFall(l) => {
                    let c = p.pos.floor().as_ivec3();
                    let get = |q: IVec3| w.block(q.x, q.y, q.z);
                    if p.on_ground {
                        pending.push(new_spark(rng, if l { Kind::Land } else { Kind::Splash }, p.pos, DVec3::ZERO, if l { HOT } else { [1.0; 3] }));
                        if matches!(p.kind, Kind::DripFall(_)) {
                            drips.push((p.pos, l));
                        }
                        return false;
                    }
                    if sim::fluid::fluid_of(get(c)).is_some_and(|_| p.pos.y < c.y as f64 + sim::fluid::height(&get, c) as f64) {
                        return false;
                    }
                }
                Kind::FallDust if p.on_ground => (p.roll, p.spin) = (0.0, 0.0),
                Kind::EndRod if p.age > p.lifetime / 2 => {
                    for (c, to) in p.color.iter_mut().zip([0.949, 0.871, 0.788]) {
                        *c += (to - *c) * 0.2;
                    }
                }
                _ => {}
            }
            p.delta *= p.kind.friction();
            p.delta.y += p.kind.lift();
            if p.on_ground {
                p.delta.x *= 0.7;
                p.delta.z *= 0.7;
            }
            true
        });
        // 每组最多 16384 个（≥ 12288 时按概率接受）。
        for p in std::mem::take(&mut self.pending) {
            let n = self.particles.len();
            if n >= 16384 {
                break;
            }
            if n >= 12288 {
                let k = (16384 - n) as f32 / 4096.0;
                if self.rng.f() >= k * k {
                    continue;
                }
            }
            self.particles.push(p);
        }

        // 掉落物
        for it in &mut self.items {
            // 所在的列还没加载：原地等着（不然读档时会掉进虚空）
            if !w.column_loaded(it.pos.x.floor() as i32, it.pos.z.floor() as i32) {
                it.old = it.pos;
                continue;
            }
            it.old = it.pos;
            it.old_y = it.pos.y;
            it.tick_count += 1;
            it.crossed = false;
            it.on_belt = None;
            if let Some(t) = &mut it.picked {
                *t += 1;
                continue;
            }
            if it.pickup_delay > 0 && it.pickup_delay != 32767 {
                it.pickup_delay -= 1;
            }
            // 水、岩浆里漂着（ItemEntity.setUnderwaterMovement / setUnderLavaMovement），顺着水流走
            let cell = it.pos.floor().as_ivec3();
            let get = |p: IVec3| w.block(p.x, p.y, p.z);
            let wet = sim::fluid::fluid_of(get(cell)).filter(|_| cell.y as f64 + sim::fluid::height(&get, cell) as f64 - it.pos.y > 0.1);
            if let Some(f) = wet {
                let k = if f.lava() { 0.95 } else { 0.99 };
                it.delta.x *= k;
                it.delta.z *= k;
                if it.delta.y < 0.06 {
                    it.delta.y += 5.0e-4;
                }
                it.delta += sim::fluid::flow(&get, cell) * if f.lava() { 0.007 / 3.0 } else { 0.014 };
            } else {
                it.delta.y -= 0.04;
            }
            let hd = it.delta.x * it.delta.x + it.delta.z * it.delta.z;
            if !it.on_ground || hd > 1e-5 || (it.tick_count + it.id) % 4 == 0 {
                let (m, ground, hx, hz) = move_box(w, &it.bbox(), it.delta);
                let before = it.pos.floor();
                it.pos += m;
                it.crossed = it.pos.floor() != before;
                if hx {
                    it.delta.x = 0.0;
                }
                if hz {
                    it.delta.z = 0.0;
                }
                if m.y != it.delta.y {
                    // Block.updateEntityMovementAfterFallOn：竖直速度清零
                    it.delta.y = 0.0;
                }
                it.on_ground = ground;
                if it.on_ground {
                    it.fall = 0.0;
                } else if m.y < 0.0 {
                    it.fall -= m.y as f32;
                }
                let below = (it.pos - DVec3::new(0.0, 0.999_999, 0.0)).floor().as_ivec3();
                let f = if it.on_ground { reg().block(w.block(below.x, below.y, below.z)).friction as f64 * 0.98 } else { 0.98 };
                // 压着传送带：先让传送带改速度（camera 的 belt_items），摩擦那时候再乘
                if on_belt(w, &it.bbox()) {
                    it.on_belt = Some(f);
                    it.age += 1;
                    continue;
                }
                it.delta.x *= f;
                it.delta.y *= 0.98;
                it.delta.z *= f;
                if it.on_ground && it.delta.y < 0.0 {
                    it.delta.y *= -0.5;
                }
            }
            it.age += 1;
        }
        // 合并（ItemEntity.mergeWithNeighbours：周围 0.5 格，同种、合起来不超过 64）
        let n = self.items.len();
        for i in 0..n {
            let period = if self.items[i].crossed { 2 } else { 40 };
            if self.items[i].picked.is_some() || self.items[i].stack.count >= self.items[i].stack.max() || (self.items[i].tick_count % period) != 0 {
                continue;
            }
            for j in 0..n {
                if i == j || self.items[j].picked.is_some() || self.items[j].stack.count == 0 || self.items[i].stack.count == 0 {
                    continue;
                }
                let (a, b) = (self.items[i].bbox().inflate(DVec3::new(0.5, 0.0, 0.5)), self.items[j].bbox());
                if !a.intersects(&b) || !self.items[i].stack.same(&self.items[j].stack) {
                    continue;
                }
                let total = self.items[i].stack.count as u32 + self.items[j].stack.count as u32;
                if total > self.items[i].stack.max() as u32 {
                    continue;
                }
                // 少的并进多的里。
                let (keep, gone) = if self.items[i].stack.count >= self.items[j].stack.count { (i, j) } else { (j, i) };
                self.items[keep].stack.count = total as u8;
                self.items[keep].pickup_delay = self.items[keep].pickup_delay.max(self.items[gone].pickup_delay);
                self.items[keep].age = self.items[keep].age.min(self.items[gone].age);
                self.items[gone].stack.count = 0;
            }
        }
        // 玩家拾取（Player.aiStep → touch → ItemEntity.playerTouch）
        if player_alive {
            let reach = player_box.inflate(DVec3::new(1.0, 0.5, 1.0));
            // 捡起事件（mod-interaction-events D7，照 NeoForge ItemEntity.playerTouch）：碰到了就先问 Pre，延迟没到也问
            let ask = lv.hooks.has::<sim::hooks::ItemEntityPickupPre>();
            for it in &mut self.items {
                if it.picked.is_some() || it.stack.count == 0 || !ask && it.pickup_delay > 0 || !reach.intersects(&it.bbox()) {
                    continue;
                }
                if ask {
                    match crate::hooks::pickup_pre(lv, w, p, inv, it.stack) {
                        sim::hooks::TriState::False => continue,
                        sim::hooks::TriState::Default if it.pickup_delay > 0 => continue,
                        _ => {}
                    }
                }
                let (before, original) = (it.stack.count, it.stack);
                // 精妙背包：拾取 / 磁铁升级先收
                let kept = crate::backpack::work::pickup(inv, lv, it.stack);
                let left = match it.stack.with(kept) {
                    Some(rest) => inv.add(rest, infinite),
                    None => 0,
                };
                if left < before {
                    picked.push(it.pos);
                    if left == 0 {
                        it.picked = Some(0);
                    } else {
                        it.stack.count = left;
                    }
                    crate::hooks::pickup_post(lv, w, p, inv, original, crate::inventory::Stack { count: left, ..original });
                }
            }
        }
        // 精妙背包的永恒升级：背包掉在地上不消失
        self.items.retain(|it| it.stack.count > 0 && (it.age < 6000 || sim::backpack::is_backpack(it.stack.id) && sim::backpack::look(it.stack.tag).forever) && it.picked.is_none_or(|t| t < 3));
        picked
    }
}

/// 蜂蜜滴挂着、往下掉、落地的颜色；花蜜。
pub const HONEY_HANG: [f32; 3] = [0.622, 0.508, 0.082];
pub const HONEY_FALL: [f32; 3] = [0.582, 0.448, 0.082];
const HONEY_LAND: [f32; 3] = [0.522, 0.408, 0.082];
pub const NECTAR: [f32; 3] = [0.92, 0.782, 0.72];

/// 岩浆滴的颜色。
const HOT: [f32; 3] = [1.0, 0.285_714_3, 0.083_333_336];

/// SingleQuadParticle 的构造：默认大小、寿命、随机初速，再按种类改。
fn new_spark(r: &mut Rng, kind: Kind, pos: DVec3, v: DVec3, color: [f32; 3]) -> Particle {
    let mut d = v + (DVec3::new(r.d(), r.d(), r.d()) * 2.0 - 1.0) * 0.4;
    d = d.normalize_or_zero() * ((r.d() + r.d() + 1.0) * 0.15 * 0.4);
    d.y += 0.1;
    let quad = 0.1 * (r.f() * 0.5 + 0.5) * 2.0;
    let life = |r: &mut Rng, n: f32| (n / (r.f() * 0.8 + 0.2)) as u32;
    let mut p = Particle {
        kind, pos, old: pos, delta: d, age: 0, lifetime: (4.0 / (r.f() * 0.9 + 0.1)) as u32, size: quad, gravity: 0.0, color, layer: 0,
        uo: r.f() * 12.0, vo: r.f(), on_ground: false, bb_half: 0.1, roll: 0.0, spin: 0.0, stopped: false, fade: [0.0; 3], fx: 0,
    };
    match kind {
        Kind::Flame | Kind::SmallFlame | Kind::CopperFlame => {
            (p.delta, p.lifetime) = (d * 0.01 + v, life(r, 8.0) + 4);
            p.pos += DVec3::new(r.d() - r.d(), r.d() - r.d(), r.d() - r.d()) * 0.05;
            if kind == Kind::SmallFlame {
                p.size *= 0.5;
            }
        }
        Kind::Lava => {
            p.delta = (d * 0.8).with_y(r.d() * 0.4 + 0.05);
            (p.gravity, p.size, p.lifetime) = (0.75, quad * (r.f() * 2.0 + 0.2), life(r, 16.0));
        }
        Kind::Dust => {
            let base = r.f() * 0.4 + 0.6;
            p.color = color.map(|c| (r.f() * 0.2 + 0.8) * c * base);
            (p.delta, p.size, p.lifetime) = (d * 0.1, quad * 0.75, life(r, 8.0).max(1));
        }
        Kind::FallDust => {
            (p.delta, p.size, p.lifetime, p.gravity) = (DVec3::ZERO, quad * 0.675, (life(r, 32.0) as f32 * 0.9) as u32, 0.075);
            (p.roll, p.spin) = (r.f() * std::f32::consts::TAU, std::f32::consts::PI * (r.f() - 0.5) * 0.2);
        }
        // 原版这几种直接每刻减 gravity（不乘 0.04）
        Kind::Hang(_) | Kind::DripHang(_) => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 0.03, 40, 0.005),
        Kind::Fall(_) | Kind::DripFall(_) => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 1.5, life(r, 64.0), 0.005),
        Kind::Spore => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 0.125, life(r, 64.0), 0.005),
        Kind::Land => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 1.5, life(r, 16.0), 0.005),
        Kind::Splash => {
            p.delta = (d * 0.3).with_y(r.d() * 0.2 + 0.1);
            if v.y == 0.0 && (v.x != 0.0 || v.z != 0.0) {
                p.delta = v.with_y(0.1);
            }
            (p.gravity, p.lifetime, p.bb_half) = (1.0, life(r, 8.0), 0.005);
        }
        Kind::EndRod => (p.delta, p.size, p.lifetime, p.gravity) = (v, quad * 0.75, 60 + (r.f() * 12.0) as u32, 0.0125),
        Kind::Firefly => (p.delta, p.size, p.lifetime) = (d * 0.8, quad * 0.75 * 1.5, 200 + (r.f() * 100.0) as u32),
        Kind::Portal => {
            let b = r.f() * 0.6 + 0.4;
            (p.delta, p.size, p.color, p.lifetime) = (v, 0.1 * (r.f() * 0.2 + 0.5), [b * 0.9, b * 0.3, b], 40 + (r.f() * 10.0) as u32);
        }
        Kind::Mote => {
            let b = r.f() * 0.1 + 0.2;
            (p.delta, p.size, p.color, p.lifetime) = (d * 0.02, quad * (r.f() * 0.6 + 0.5), [b; 3], life(r, 20.0));
        }
        Kind::SporeAir => (p.delta, p.size, p.lifetime) = (DVec3::new(d.x * 0.1, -0.04, d.z * 0.1), quad * (r.f() * 0.6 + 0.6), 500 + (r.f() * 500.0) as u32),
        Kind::Under => (p.delta, p.size, p.lifetime) = (DVec3::ZERO, quad * (r.f() * 0.6 + 0.2), life(r, 16.0)),
        Kind::Steam => (p.delta, p.lifetime, p.bb_half) = (d.with_y(v.y), 30, 0.03),
        Kind::Bounce(big) => (p.delta, p.size, p.lifetime) = (DVec3::ZERO, if big { 0.75 } else { 0.55 }, if big { 6 } else { 3 }),
        Kind::Smoke => p.size = quad * 0.75,
        Kind::Star => (p.delta, p.size, p.lifetime, p.gravity, p.fade) = (v, quad * 0.75, 48 + (r.f() * 12.0) as u32, 0.1, color),
        Kind::Flash => (p.delta, p.size, p.lifetime) = (DVec3::ZERO, 7.1 * 0.5, 4),
        Kind::HoneyHang => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 0.015, 100, 0.005),
        Kind::HoneyFall => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 0.25, life(r, 64.0), 0.005),
        Kind::HoneyLand => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 1.5, life(r, 128.0), 0.005),
        Kind::Nectar => (p.delta, p.gravity, p.lifetime, p.bb_half) = (DVec3::ZERO, 0.175, life(r, 16.0), 0.005),
        _ => {}
    }
    p.old = p.pos;
    p
}

/// 画掉落物时的份数（ItemEntityRenderer.getRenderedAmount）。
pub fn rendered_amount(count: u8) -> u32 {
    if count > 48 {
        5
    } else if count > 32 {
        4
    } else if count > 16 {
        3
    } else if count > 1 {
        2
    } else {
        1
    }
}

impl World {
    /// 生成掉落物和粒子的顶点（相对相机）。`light(x, y, z)` 返回那一格的 (天空, 方块) 等级；
    /// `cam_q` = 相机旋转（原版 Camera.rotation，粒子朝向用）；`pickup_target` = 玩家 (x, (y+眼高)/2, z)（插值后）。
    pub fn emit(&self, out: &mut Verts, cam_pos: DVec3, pt: f32, cam_q: glam::Quat, pickup_target: DVec3, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
        use glam::Mat4;
        let lv = |p: DVec3| {
            let (s, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
            [s as f32 / 15.0, b as f32 / 15.0]
        };
        self.leaves.emit(out, cam_pos, pt, cam_q, lv);
        self.fx.emit(out, cam_pos, pt, cam_q, lv);
        // 掉落物（ItemEntityRenderer）
        for it in &self.items {
            let mut pos = it.pos_at(pt as f64);
            if let Some(life) = it.picked {
                let t = ((life as f64 + pt as f64) / 3.0).powi(2);
                pos = pos.lerp(pickup_target, t.min(1.0));
            }
            let l = lv(pos + DVec3::new(0.0, 0.2125, 0.0));
            let age = it.age as f32 + pt;
            let bob = (age / 10.0 + it.bob_offs).sin() * 0.1 + 0.1;
            let spin = age / 20.0 + it.bob_offs;
            emit_item(out, it.stack, Mat4::from_translation((pos - cam_pos).as_vec3()), bob, spin, l);
        }
        // 粒子（SingleQuadParticle 公告板，TerrainParticle 的 UV 取 1/4 块，U 方向反着取）
        for p in &self.particles {
            let c = p.old.lerp(p.pos, pt as f64);
            let center = (c - cam_pos).as_vec3();
            let l = lv(p.pos);
            let (layer, [u0, u1, v0, v1], l) = match p.kind {
                Kind::Block | Kind::Crumb => (p.layer, [(p.uo + 1.0) / 4.0, p.uo / 4.0, p.vo / 4.0, (p.vo + 1.0) / 4.0], l),
                _ => {
                    let Some((layer, k)) = p.sprite() else { continue };
                    (layer, [k[0], 0.0, 0.0, k[1]], if p.kind.glows() { [1.0, 1.0] } else { l })
                }
            };
            let (sin, cos) = (p.roll + p.spin * pt).sin_cos();
            let size = p.size_at(pt);
            let face = if matches!(p.kind, Kind::Bounce(_)) { glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2) } else { cam_q };
            let corner = |nx: f32, ny: f32| center + face * Vec3::new(nx * cos - ny * sin, nx * sin + ny * cos, 0.0) * size;
            let n = (face * Vec3::Z).to_array();
            let flash = p.kind == Kind::Flash;
            let fade = if flash { Some((0.6 - (p.age as f32 + pt - 1.0) * 0.125).clamp(0.0, 1.0)) } else { p.alpha() };
            let col = [p.color[0], p.color[1], p.color[2], fade.unwrap_or(1.0)];
            let [tex, layer] = blockitem::tex_info(layer);
            let v = |pos: Vec3, u: f32, vv: f32| gfx::EntityVertex { pos: pos.to_array(), uv: [u, vv], normal: n, color: col, light: l, info: [tex, layer, if p.kind == Kind::Splash { 5 } else { 2 }, 0] };
            let q = [v(corner(1.0, -1.0), u1, v1), v(corner(1.0, 1.0), u1, v0), v(corner(-1.0, 1.0), u0, v0), v(corner(-1.0, -1.0), u0, v1)];
            let list = if fade.is_some() { &mut out.glass } else { &mut out.solid };
            for i in [0, 1, 2, 2, 3, 0] {
                list.push(q[i]);
            }
        }
    }
}

/// 一个掉落物的样子（ItemEntityRenderer.render）：origin = 实体所在位置（可以带缩放，物流管道里的东西按 0.75 画）。
pub fn emit_item(out: &mut Verts, stack: Stack, origin: glam::Mat4, bob: f32, spin: f32, l: [f32; 2]) {
    use glam::Mat4;
    if crate::guns::view::is_solid(stack.id) {
        let ground = crate::guns::view::display(stack.id, "ground", false);
        let at = origin * Mat4::from_translation(Vec3::Y * (bob + 0.25 * ground.y_axis.length())) * Mat4::from_rotation_y(spin);
        let mut r = Rng::new(stack.id as u64 * 2_654_435_761 + 1);
        for k in 0..rendered_amount(stack.count) {
            let o = if k > 0 { Vec3::new(r.f() * 2.0 - 1.0, r.f() * 2.0 - 1.0, r.f() * 2.0 - 1.0) * 0.15 } else { Vec3::ZERO };
            out.solids.push(blockitem::Solid { id: stack.id, tag: stack.tag, at: at * Mat4::from_translation(o) * ground, light: l });
        }
        return;
    }
    let Some(look) = blockitem::paint_at(stack.id, stack.tag, false, blockitem::At::Ground) else { return };
    let ground = blockitem::display(&look.ground, false);
    let (lo, hi) = blockitem::bounds(&look, &ground);
    let depth = hi.z - lo.z;
    let mut base = origin * Mat4::from_translation(Vec3::new(0.0, bob - lo.y + 0.0625, 0.0)) * Mat4::from_rotation_y(spin);
    // 多份副本：随机数用物品 id 当种子（每帧一样，位置稳定）
    let mut r = Rng::new(stack.id as u64 * 2_654_435_761 + 1);
    let n = rendered_amount(stack.count);
    let flat = depth <= 0.0625;
    if flat {
        base *= Mat4::from_translation(Vec3::new(0.0, 0.0, -(depth * 1.5 * (n - 1) as f32 / 2.0)));
    }
    for k in 0..n {
        let mut m = base;
        if k > 0 {
            let mut o = Vec3::new(r.f() * 2.0 - 1.0, r.f() * 2.0 - 1.0, if flat { 0.0 } else { r.f() * 2.0 - 1.0 }) * 0.15;
            if flat {
                o *= 0.5;
                o.z = depth * 1.5 * k as f32;
            }
            m *= Mat4::from_translation(o);
        }
        blockitem::emit_paint(out, &look, &(m * ground), &Mat4::IDENTITY, l, false);
    }
}
