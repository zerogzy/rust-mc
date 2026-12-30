//! 粒子类型的注册和放粒子的命令（openspec 变更 mod-effects-particles，design.md D9）。
//!
//! sim 只管有哪些类型、命令写了什么；长什么样、怎么动在客户端（`modapi::client::particle`、`crates/client/src/particles.rs`）。

use crate::hooks::{Cmd, Hooks, Registrar};
use glam::DVec3;
use world::{BlockId, Identifier};

/// 注册好的一种粒子（照 26.3 `ParticleType`、`SimpleParticleType`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParticleType {
    pub id: Identifier,
    /// 离镜头超过 32 格也放（`overrideLimiter`）。
    pub override_limiter: bool,
}

/// 注册过的粒子类型，按注册顺序（扩展槽里）。
#[derive(Default)]
pub struct ParticleTypes(pub Vec<ParticleType>);

impl ParticleTypes {
    pub fn get(&self, id: Identifier) -> Option<&ParticleType> {
        self.0.iter().find(|t| t.id == id)
    }
}

impl Registrar<'_> {
    /// 注册粒子类型 `<模组 id>:<path>`（`DeferredRegister<ParticleType<?>>`、`new SimpleParticleType(overrideLimiter)`）。
    /// 同一个 id 注册两次、路径不合法时 `build` 报错。
    pub fn particle_type(&mut self, path: &str, override_limiter: bool) -> Identifier {
        let m = self.mod_id();
        let id = match Identifier::of(m, path) {
            Ok(id) => id,
            Err(e) => {
                self.error(format!("模组 {m} 注册粒子 “{path}”：路径不合法（{}）", e.0));
                return Identifier::AIR;
            }
        };
        let list = self.ext::<ParticleTypes>();
        if list.get(id).is_some() {
            self.error(format!("模组 {m} 注册粒子 {id}：这个 id 已经注册过了"));
        } else {
            list.0.push(ParticleType { id, override_limiter });
        }
        id
    }
}

/// 建好的事件总线里注册过的粒子类型。
pub fn types(h: &Hooks) -> &[ParticleType] {
    h.ext::<ParticleTypes>().map_or(&[], |t| &t.0)
}

/// 放粒子的命令（照 `ServerLevel.sendParticles` 的参数）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleCmd {
    pub particle: Identifier,
    /// `0xRRGGBB`，给带颜色的粒子用（`ColorParticleOption`）。
    pub color: Option<u32>,
    /// 大小的倍数，给 `dust` 用。
    pub scale: f32,
    /// 什么方块（状态）、物品的碎屑，给 `block`、`item` 用。
    pub thing: Option<BlockId>,
    pub pos: DVec3,
    /// 0 = 只放一个，位置就是 `pos`，速度参数是 `dist × speed`。
    pub count: u32,
    pub dist: DVec3,
    pub speed: f64,
}

impl ParticleCmd {
    /// 碎屑是什么方块、物品的（`BlockParticleOption`、`ItemParticleOption`）。
    pub fn of(mut self, thing: BlockId) -> Self {
        self.thing = Some(thing);
        self
    }

    pub fn color(mut self, rgb: u32) -> Self {
        self.color = Some(rgb);
        self
    }
}

impl Cmd {
    /// 照 `ServerLevel.sendParticles(particle, x, y, z, count, xDist, yDist, zDist, speed)`。
    pub fn send_particles(particle: Identifier, pos: DVec3, count: u32, dist: DVec3, speed: f64) -> Cmd {
        Cmd::Particles(ParticleCmd { particle, color: None, scale: 1.0, thing: None, pos, count, dist, speed })
    }

    /// 照 `Level.addParticle(particle, x, y, z, xd, yd, zd)`：放一个，速度参数是 `vel`。
    pub fn add_particle(particle: Identifier, pos: DVec3, vel: DVec3) -> Cmd {
        Cmd::send_particles(particle, pos, 0, vel, 1.0)
    }
}

/// `minecraft:entity_effect`（效果冒的粒子）。
pub fn entity_effect() -> Identifier {
    static ID: std::sync::OnceLock<Identifier> = std::sync::OnceLock::new();
    *ID.get_or_init(|| Identifier::parse("minecraft:entity_effect").expect("合法的 id"))
}
