//! 粒子在客户端的样子（openspec 变更 mod-effects-particles，design.md D9）。
//!
//! 照 26.3 `ParticleProvider`、`Particle`、`SingleQuadParticle` 和 NeoForge `RegisterParticleProvidersEvent.registerSpriteSet`：
//! 模组先用 [`Registrar::particle_type`] 注册类型，再用 [`ParticleRegistrar::register_particle_provider`] 给它注册样子。
//! 原版的每种粒子是一个类；这里状态都在 [`SpriteParticle`] 里，类里重写的方法（`tick`、`getQuadSize`、`getLightCoords`）
//! 写在 [`ParticleProvider`] 上。贴图用第几张由 [`SpriteParticle::sprite`] 记，真正的贴图客户端按定义文件找。

use crate::{Hooks, Identifier, Registrar};
use glam::{DVec3, IVec3};
use sim::Aabb;
use std::sync::Arc;

/// 粒子自己的随机数（`Particle.random`）。
#[derive(Clone, Debug)]
pub struct ParticleRandom(u64);

impl ParticleRandom {
    pub fn new(seed: u64) -> Self {
        // xorshift 的状态不能是 0
        Self(seed | 1)
    }
    /// 0..1。
    pub fn next_float(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn next_double(&mut self) -> f64 {
        self.next_float() as f64
    }
    /// 0..n。
    pub fn next_int(&mut self, n: i32) -> i32 {
        ((self.next_float() * n as f32) as i32).clamp(0, (n - 1).max(0))
    }
    pub fn next_boolean(&mut self) -> bool {
        self.next_float() < 0.5
    }
    /// 正态分布。
    pub fn next_gaussian(&mut self) -> f64 {
        (-2.0 * self.next_double().max(1e-7).ln()).sqrt() * (std::f64::consts::TAU * self.next_double()).cos()
    }
}

/// 造一个粒子时给的东西（`createParticle(options, level, x, y, z, xAux, yAux, zAux, random)`）。
pub struct ParticleCtx<'a> {
    pub pos: DVec3,
    /// 速度参数（`xAux`、`yAux`、`zAux`），怎么用由粒子自己定。
    pub vel: DVec3,
    /// 命令带的颜色（0xRRGGBB）；没带是白的。
    pub color: Option<u32>,
    /// 这种粒子有几张图。
    pub sprites: usize,
    pub random: &'a mut ParticleRandom,
}

/// 用哪张图。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sprite {
    /// 第几张（`setSprite`）。
    At(usize),
    /// 按年龄换（`setSpriteFromAge`）：第 `年龄 × (张数 − 1) / 寿命` 张。
    FromAge,
}

/// 一个粒子（`Particle` 和 `SingleQuadParticle` 的字段）。
#[derive(Clone, Debug)]
pub struct SpriteParticle {
    pub pos: DVec3,
    /// 上一刻的位置，画的时候插值。
    pub old: DVec3,
    pub vel: DVec3,
    pub age: i32,
    pub lifetime: i32,
    pub gravity: f32,
    pub friction: f32,
    /// 碰撞箱的宽和高。
    pub size: [f32; 2],
    pub has_physics: bool,
    /// 往上被挡住时横着散开（`speedUpWhenYMotionIsBlocked`）。
    pub speed_up_when_y_motion_is_blocked: bool,
    pub on_ground: bool,
    stopped_by_collision: bool,
    /// `pos` 比碰撞箱多挪了多少（[`SpriteParticle::shift`]）。
    shifted: DVec3,
    pub removed: bool,
    /// 方片边长的一半。
    pub quad_size: f32,
    pub color: [f32; 3],
    pub alpha: f32,
    /// 半透明地画（`Layer.TRANSLUCENT`）；否则透明度低于一半的像素不画。
    pub translucent: bool,
    /// 转了多少（弧度）和上一刻的。
    pub roll: f32,
    pub o_roll: f32,
    pub sprite: Sprite,
    /// 自己不画（`NoRenderParticle`）。
    pub hidden: bool,
    pub random: ParticleRandom,
    /// 子类自己的几个数，随便用。
    pub data: [f64; 3],
}

impl SpriteParticle {
    /// `SingleQuadParticle(level, x, y, z, sprite)`：不动，寿命 4～40 刻，用第一张图。
    pub fn new(c: &mut ParticleCtx) -> Self {
        let mut random = ParticleRandom::new((c.random.next_float().to_bits() as u64) << 32 | c.random.next_float().to_bits() as u64);
        let lifetime = (4.0 / (random.next_float() * 0.9 + 0.1)) as i32;
        let quad_size = 0.1 * (random.next_float() * 0.5 + 0.5) * 2.0;
        Self {
            pos: c.pos,
            old: c.pos,
            vel: DVec3::ZERO,
            age: 0,
            lifetime,
            gravity: 0.0,
            friction: 0.98,
            size: [0.2, 0.2],
            has_physics: true,
            speed_up_when_y_motion_is_blocked: false,
            on_ground: false,
            stopped_by_collision: false,
            shifted: DVec3::ZERO,
            removed: false,
            quad_size,
            color: [1.0; 3],
            alpha: 1.0,
            translucent: false,
            roll: 0.0,
            o_roll: 0.0,
            sprite: Sprite::At(0),
            hidden: false,
            random,
            data: [0.0; 3],
        }
    }

    /// `SingleQuadParticle(level, x, y, z, xa, ya, za, sprite)`：往 `vel` 附近的随机方向慢慢飞。
    pub fn with_speed(c: &mut ParticleCtx, vel: DVec3) -> Self {
        let mut p = Self::new(c);
        let r = &mut p.random;
        let mut v = vel + DVec3::from_array(std::array::from_fn(|_| ((r.next_float() * 2.0 - 1.0) * 0.4) as f64));
        let speed = ((r.next_float() + r.next_float() + 1.0) * 0.15) as f64;
        v = v / v.length().max(1e-9) * speed * 0.4_f32 as f64;
        v.y += 0.1_f32 as f64;
        p.vel = v;
        p
    }

    /// `setPower`。
    pub fn set_power(&mut self, power: f32) {
        let (k, up) = (power as f64, 0.1_f32 as f64);
        self.vel = DVec3::new(self.vel.x * k, (self.vel.y - up) * k + up, self.vel.z * k);
    }

    /// `scale`：方片乘上倍数，碰撞箱换成 0.2 × 倍数。
    pub fn scale(&mut self, k: f32) {
        self.quad_size *= k;
        self.size = [0.2 * k; 2];
    }

    /// 颜色 0xRRGGBB。
    pub fn set_rgb(&mut self, rgb: u32) {
        self.color = [16, 8, 0].map(|s| (rgb >> s & 0xFF) as f32 / 255.0);
    }

    /// 用随机一张图（`sprites.get(random)`）。
    pub fn pick_sprite(&mut self, sprites: usize) {
        self.sprite = Sprite::At(self.random.next_int(sprites as i32) as usize);
    }

    /// 现在用第几张图。
    pub fn sprite_index(&self, sprites: usize) -> usize {
        let last = sprites.saturating_sub(1);
        match self.sprite {
            Sprite::At(i) => i.min(last),
            // SpriteSet.get(age, lifetime)
            Sprite::FromAge => (self.age.max(0) as usize * last / self.lifetime.max(1) as usize).min(last),
        }
    }

    /// 只挪位置、不挪碰撞箱（构造函数里直接改 `x`、`y`、`z` 的写法）：下一次移动从碰撞箱取位置，挪的这点就没了。
    pub fn shift(&mut self, by: DVec3) {
        self.pos += by;
        self.shifted += by;
    }

    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos - self.shifted, self.size[0] as f64, self.size[1] as f64)
    }

    /// `Particle.move`：开了碰撞的撞到方块停下。
    pub fn move_by(&mut self, m: DVec3, level: &dyn ParticleLevel) {
        if self.stopped_by_collision {
            return;
        }
        let mut got = m;
        // MAXIMUM_COLLISION_VELOCITY_SQUARED = 100²
        if self.has_physics && m != DVec3::ZERO && m.length_squared() < 10_000.0 {
            got = level.collide(&self.bbox(), m);
        }
        if got != DVec3::ZERO {
            // setLocationFromBoundingbox
            self.pos += got - std::mem::take(&mut self.shifted);
        }
        if m.y.abs() >= 1.0e-5 && got.y.abs() < 1.0e-5 {
            self.stopped_by_collision = true;
        }
        self.on_ground = m.y != got.y && m.y < 0.0;
        if m.x != got.x {
            self.vel.x = 0.0;
        }
        if m.z != got.z {
            self.vel.z = 0.0;
        }
    }

    /// 记下上一刻的位置，长一刻；到寿命就去掉、返回 false（每个 `tick` 的开头）。
    pub fn grow_older(&mut self) -> bool {
        (self.old, self.o_roll) = (self.pos, self.roll);
        let a = self.age;
        self.age += 1;
        if a >= self.lifetime {
            self.removed = true;
        }
        !self.removed
    }

    /// `Particle.tick`。
    pub fn tick(&mut self, level: &dyn ParticleLevel) {
        if !self.grow_older() {
            return;
        }
        self.vel.y -= 0.04 * self.gravity as f64;
        self.move_by(self.vel, level);
        if self.speed_up_when_y_motion_is_blocked && self.pos.y == self.old.y {
            self.vel.x *= 1.1;
            self.vel.z *= 1.1;
        }
        self.vel *= self.friction as f64;
        if self.on_ground {
            self.vel.x *= 0.7_f32 as f64;
            self.vel.z *= 0.7_f32 as f64;
        }
    }
}

/// 粒子看得到的世界。
pub trait ParticleLevel {
    /// 箱子想移动 `m`，被方块挡过以后实际能移动多少（`Entity.collideBoundingBox`）。
    fn collide(&self, bbox: &Aabb, m: DVec3) -> DVec3;
    fn is_air(&self, p: IVec3) -> bool;
    /// `r` 格内的玩家：(脚下的位置, 速度)。
    fn nearest_player(&self, pos: DVec3, r: f64) -> Option<(DVec3, DVec3)>;
}

/// 走一刻时给的东西。
pub struct ParticleTick<'a> {
    pub level: &'a dyn ParticleLevel,
    /// 冒出来的别的粒子：(粒子, 位置, 速度参数)，照 `level.addParticle`。
    pub spawned: Vec<(Identifier, DVec3, DVec3)>,
}

impl ParticleTick<'_> {
    pub fn add_particle(&mut self, id: Identifier, pos: DVec3, vel: DVec3) {
        self.spawned.push((id, pos, vel));
    }
}

/// 一种粒子的样子。
pub trait ParticleProvider: Send + Sync + 'static {
    /// 造一个（`ParticleProvider.createParticle`）。
    fn create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle;
    /// 走一刻；默认是 [`SpriteParticle::tick`]。
    fn tick(&self, p: &mut SpriteParticle, t: &mut ParticleTick) {
        p.tick(t.level);
    }
    /// 平躺着，不朝着相机（照 `SingleQuadParticle.getFacingCameraMode` 换掉的）。默认朝着相机。
    fn lies_flat(&self) -> bool {
        false
    }
    /// 画多大（`getQuadSize`）；`a` 是这一帧在两刻之间的位置。
    fn quad_size(&self, p: &SpriteParticle, a: f32) -> f32 {
        let _ = a;
        p.quad_size
    }
    /// 画多亮（`getLightCoords`）：`world` 是所在那格的 [天空光, 方块光]，0..1。
    fn light(&self, p: &SpriteParticle, a: f32, world: [f32; 2]) -> [f32; 2] {
        let _ = (p, a);
        world
    }
}

/// 模组注册的样子，按注册顺序（扩展槽里）。
#[derive(Default, Clone)]
pub struct ParticleProviders(pub Vec<(Identifier, Arc<dyn ParticleProvider>)>);

impl ParticleProviders {
    /// 事件总线里注册过的。
    pub fn of(hooks: &Hooks) -> &[(Identifier, Arc<dyn ParticleProvider>)] {
        hooks.ext::<ParticleProviders>().map_or(&[], |p| &p.0)
    }
}

/// 注册粒子的样子。
pub trait ParticleRegistrar {
    /// 照 `RegisterParticleProvidersEvent.registerSpriteSet`。`id` 要先用 `particle_type` 注册过；没注册过、同一种注册两次时
    /// 启动失败，报错里有它的 id。
    fn register_particle_provider(&mut self, id: Identifier, provider: impl ParticleProvider);
}

impl ParticleRegistrar for Registrar<'_> {
    fn register_particle_provider(&mut self, id: Identifier, provider: impl ParticleProvider) {
        let m = self.mod_id();
        if self.ext::<sim::particle::ParticleTypes>().get(id).is_none() {
            return self.error(format!("模组 {m} 注册粒子 {id} 的样子：没有注册过这种粒子"));
        }
        if self.ext::<ParticleProviders>().0.iter().any(|p| p.0 == id) {
            return self.error(format!("模组 {m} 注册粒子 {id} 的样子：已经注册过了"));
        }
        self.ext::<ParticleProviders>().0.push((id, Arc::new(provider)));
    }
}
