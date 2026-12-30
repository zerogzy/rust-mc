//! 命令和状态效果放的粒子：模组注册的和原版的（openspec 变更 mod-effects-particles，design.md D9、D10）。
//!
//! 和 `entities.rs` 里引擎自己放的粒子（挖方块的碎屑、烟……）是两套：这里按 id 找样子（[`Kinds`]），
//! 样子用 `modapi::client::particle` 的接口写，原版的在 [`vanilla`]。
//!
//! 启动时 [`definitions`] 读每种粒子的定义文件，要的贴图和别的额外贴图一起烘焙，[`install`] 再把贴图名换成贴图层。

pub mod vanilla;

use crate::blockitem::{self, Verts};
use glam::{DVec3, IVec3, Vec3};
use modapi::client::particle::{ParticleCtx, ParticleLevel, ParticleProvider, ParticleProviders, ParticleRandom, ParticleTick, SpriteParticle};
use sim::Aabb;
use sim::collide::{Blocks, Ctx, collect, collide_with_shapes};
use sim::hooks::Hooks;
use sim::particle::ParticleCmd;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use world::Identifier;
use world::swap::Swap;

/// 最多同时有这么多个，满了丢最早的（原版 `ParticleGroup` 每组也是这个数）。
pub const MAX: usize = 16384;
/// 没有“远处也显示”的，离镜头超过这么远不放（`ClientLevel.doAddParticle`）。
pub const FAR: f64 = 32.0;

/// `minecraft:<名字>`。
pub fn vanilla_id(name: &str) -> Identifier {
    Identifier::of("minecraft", name).expect("合法的 id")
}

/// 一张图：贴图层和图占贴图的多大。
pub type SpriteUv = (u32, [f32; 2]);

// ---------------- 定义和贴图 ----------------

/// 每种粒子的贴图名（`assets::Jar::texture` 认的写法），按定义文件里的顺序。
pub type Definitions = Vec<(Identifier, Vec<String>)>;

/// 读全部粒子的定义文件（`ParticleResources.loadParticleDescription`）：引擎做了的原版粒子和模组注册过的粒子。
/// 没有、读不了、没写贴图的，警告一次、用缺失贴图。
pub fn definitions(jar: &mut assets::Jar, hooks: &Hooks) -> Definitions {
    let emitter = vanilla_id("explosion_emitter");
    // 爆炸源自己不画，原版也没有它的定义文件
    let ids = vanilla::ids().filter(|id| *id != emitter).chain(sim::particle::types(hooks).iter().map(|t| t.id));
    ids.map(|id| {
        let names = definition(jar, id).unwrap_or_else(|why| {
            world::log::warn(format!("粒子 {id} 的定义文件{why}，用缺失贴图"));
            vec![assets::bake::MISSING.to_string()]
        });
        (id, names)
    })
    .collect()
}

fn definition(jar: &mut assets::Jar, id: Identifier) -> Result<Vec<String>, String> {
    let bytes = jar.read(&assets::asset_path("particles", id.as_str(), ".json")).map_err(|_| "找不到".to_string())?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| format!("读不出来（{e}）"))?;
    let list = json["textures"].as_array().filter(|l| !l.is_empty()).ok_or("没有写贴图")?;
    list.iter()
        .map(|t| {
            let t = t.as_str().and_then(|s| Identifier::parse(s).ok()).ok_or_else(|| format!("里的贴图名不合法（{t}）"))?;
            Ok(match t.namespace() {
                "minecraft" => format!("particle/{}", t.path()),
                ns => format!("{ns}:particle/{}", t.path()),
            })
        })
        .collect()
}

/// 要追加烘焙的贴图：`have` 里已经有的不重复，另外总是要缺失贴图。
pub fn textures(defs: &Definitions, have: &[String]) -> Vec<String> {
    let missing = assets::bake::MISSING.to_string();
    let mut seen: std::collections::HashSet<&String> = have.iter().collect();
    defs.iter().flat_map(|d| &d.1).chain([&missing]).filter(|n| seen.insert(n)).cloned().collect()
}

/// 贴图名换成贴图层；烘焙不出来的用缺失贴图，写一条带粒子 id 和贴图名的警告。
pub fn resolve(defs: &Definitions, baked: &HashMap<String, SpriteUv>) -> HashMap<Identifier, Vec<SpriteUv>> {
    let missing = baked.get(assets::bake::MISSING).copied().unwrap_or((0, [1.0; 2]));
    let find = |id: &Identifier, n: &String| {
        baked.get(n).copied().unwrap_or_else(|| {
            if n != assets::bake::MISSING {
                world::log::warn(format!("粒子 {id} 的贴图 {n} 找不到，用缺失贴图"));
            }
            missing
        })
    };
    defs.iter().map(|(id, names)| (*id, names.iter().map(|n| find(id, n)).collect())).collect()
}

// ---------------- 种类 ----------------

struct Kind {
    id: Identifier,
    override_limiter: bool,
    provider: Arc<dyn ParticleProvider>,
    sprites: Vec<SpriteUv>,
}

/// 放得出来的粒子种类：引擎做了的原版粒子，和注册过样子的模组粒子。
pub struct Kinds {
    list: Vec<Kind>,
    index: HashMap<Identifier, usize>,
}

impl Kinds {
    /// `sprites` 是每种粒子的图（[`resolve`]）；表里没有的当成没有图，照样能放，只是画不出来。
    pub fn new(hooks: &Hooks, mut sprites: HashMap<Identifier, Vec<SpriteUv>>) -> Self {
        let own = vanilla::ALL.iter().map(|&(name, far, v)| (vanilla_id(name), far, Arc::new(v) as Arc<dyn ParticleProvider>));
        let types = sim::particle::types(hooks);
        let mods = ParticleProviders::of(hooks).iter().map(|(id, p)| (*id, types.iter().any(|t| t.id == *id && t.override_limiter), p.clone()));
        let list: Vec<Kind> = own.chain(mods).map(|(id, override_limiter, provider)| Kind { id, override_limiter, provider, sprites: sprites.remove(&id).unwrap_or_default() }).collect();
        let index = list.iter().enumerate().map(|(i, k)| (k.id, i)).collect();
        Self { list, index }
    }

    /// 这种粒子的图；没有这种粒子是 None。
    #[cfg(test)]
    pub fn sprites(&self, id: Identifier) -> Option<&[SpriteUv]> {
        self.index.get(&id).map(|&i| &self.list[i].sprites[..])
    }
}

static KINDS: Swap<Arc<Kinds>> = Swap::new();

/// 贴图烘焙好以后装上种类表；换资源包时再装一次，在飞的粒子由调用方清掉（[`Particles`] 拿着旧表）。
pub fn install(kinds: Kinds) {
    KINDS.replace(Arc::new(kinds));
}

// ---------------- 看得见的 ----------------

/// 多留几度：渲染线程录制前还会照最新的鼠标位移补一次视角（`late.rs`），快转时画面边上不能缺。
const SPARE: f32 = 10.0;

/// 画面里看得见哪些粒子。原版 `QuadParticleGroup.extractRenderState` 只画视锥里的；水里有几千个，不筛的话每帧都要全部算顶点、传给显卡。
pub struct Sight {
    view: glam::Mat4,
    /// 左右、上下半个视角的正切（加了 [`SPARE`]），和把半径换算到侧面上的倍数。
    tan: glam::Vec2,
    k: glam::Vec2,
}

impl Sight {
    pub fn new(cam: &gfx::Camera, aspect: f32) -> Self {
        let half = (cam.fov_y * 0.5).tan();
        let tan = glam::Vec2::new(half * aspect, half).map(|t| (t.atan() + SPARE.to_radians()).min(89f32.to_radians()).tan());
        Self { view: cam.view, tan, k: tan.map(|t| (1.0 + t * t).sqrt()) }
    }

    /// `at`（相对相机）处边长一半是 `size` 的方片，有没有一点可能在画面里。
    pub fn sees(&self, at: Vec3, size: f32) -> bool {
        let (v, r) = (self.view.transform_vector3(at), size.abs() * std::f32::consts::SQRT_2);
        let z = -v.z;
        z >= -r && v.x.abs() <= z * self.tan.x + r * self.k.x && v.y.abs() <= z * self.tan.y + r * self.k.y
    }
}

// ---------------- 世界里的粒子 ----------------

struct Live {
    kind: usize,
    p: SpriteParticle,
}

pub struct Particles {
    kinds: Option<Arc<Kinds>>,
    list: VecDeque<Live>,
    random: ParticleRandom,
}

impl Default for Particles {
    fn default() -> Self {
        Self { kinds: None, list: VecDeque::new(), random: ParticleRandom::new(0x5DEE_CE66_D1CE_4E5B) }
    }
}

/// 粒子看到的世界。
struct Seen<'a, W> {
    world: &'a W,
    /// 玩家：(脚下的位置, 速度)。
    player: (DVec3, DVec3),
}

impl<W: Blocks> ParticleLevel for Seen<'_, W> {
    fn collide(&self, bbox: &Aabb, m: DVec3) -> DVec3 {
        let mut boxes = Vec::new();
        collect(self.world, &bbox.expand_towards(m), Ctx::default(), &mut boxes);
        collide_with_shapes(m, bbox, &boxes)
    }
    fn is_air(&self, p: IVec3) -> bool {
        self.world.block(p.x, p.y, p.z) == world::AIR
    }
    fn nearest_player(&self, pos: DVec3, r: f64) -> Option<(DVec3, DVec3)> {
        (self.player.0.distance_squared(pos) < r * r).then_some(self.player)
    }
}

impl Particles {
    /// 用给定的种类表；平常用 [`install`] 装的那份。
    #[cfg(test)]
    pub fn with_kinds(kinds: Kinds) -> Self {
        Self { kinds: Some(Arc::new(kinds)), ..Self::default() }
    }

    fn kinds(&mut self) -> Arc<Kinds> {
        if let Some(k) = &self.kinds {
            return k.clone();
        }
        match KINDS.get() {
            Some(k) => self.kinds.insert(k.clone()).clone(),
            // 贴图还没烘焙好（没有原版 jar、测试）：有样子没有图
            None => self.kinds.insert(Arc::new(Kinds::new(&crate::hooks::shared(), HashMap::new()))).clone(),
        }
    }

    /// 执行放粒子的命令（`ClientPacketListener.handleParticleEvent`）。`camera` 是镜头的位置。
    pub fn put(&mut self, c: &ParticleCmd, camera: DVec3) {
        for (pos, vel) in self.scatter(c, MAX as u32) {
            let Some(p) = self.spawn(c.particle, c.color, pos, vel, camera) else { continue };
            // ScalableParticleOptionsBase：大小、寿命都乘上倍数
            if c.scale != 1.0 {
                p.quad_size *= c.scale;
                p.lifetime = ((p.lifetime as f32 * c.scale) as i32).max(1);
            }
        }
    }

    /// 一条命令放的每一个的位置和速度参数，最多 `most` 个。
    pub fn scatter(&mut self, c: &ParticleCmd, most: u32) -> Vec<(DVec3, DVec3)> {
        if c.count == 0 {
            return vec![(c.pos, c.dist * c.speed)];
        }
        let r = &mut self.random;
        let mut gauss = || DVec3::new(r.next_gaussian(), r.next_gaussian(), r.next_gaussian());
        // 一次放得比上限还多时，只有最后这些留得下来
        (0..c.count.min(most)).map(|_| (c.pos + gauss() * c.dist, gauss() * c.speed)).collect()
    }

    /// `ClientLevel.addAlwaysVisibleParticle`：粒子设成最少时也看得见一些。
    pub fn add_always(&mut self, id: Identifier, color: Option<u32>, pos: DVec3, vel: DVec3, camera: DVec3) {
        if camera.distance_squared(pos) <= FAR * FAR && crate::drawopts::lets_always(|| self.random.next_float()) {
            self.make(id, color, pos, vel);
        }
    }

    /// 放一个药水粒子（`SpellParticleOption`），`power` 见 `Particle.setPower`。
    pub fn add_spell(&mut self, id: Identifier, color: u32, power: f32, pos: DVec3, vel: DVec3, camera: DVec3) {
        if let Some(p) = self.spawn(id, Some(color), pos, vel, camera) {
            let k = power as f64;
            p.vel = DVec3::new(p.vel.x * k, (p.vel.y - 0.1) * k + 0.1, p.vel.z * k);
        }
    }

    /// `ClientLevel.addParticle`：放一个。
    pub fn add(&mut self, id: Identifier, color: Option<u32>, pos: DVec3, vel: DVec3, camera: DVec3) {
        self.spawn(id, color, pos, vel, camera);
    }

    fn spawn(&mut self, id: Identifier, color: Option<u32>, pos: DVec3, vel: DVec3, camera: DVec3) -> Option<&mut SpriteParticle> {
        let kinds = self.kinds();
        let free = kinds.index.get(&id).is_some_and(|&k| kinds.list[k].override_limiter);
        if !free && (camera.distance_squared(pos) > FAR * FAR || !crate::drawopts::lets(|| self.random.next_float())) {
            return None;
        }
        self.make(id, color, pos, vel)
    }

    /// 真的放一个，不管远近和设置。
    fn make(&mut self, id: Identifier, color: Option<u32>, pos: DVec3, vel: DVec3) -> Option<&mut SpriteParticle> {
        let kinds = self.kinds();
        let Some(&kind) = kinds.index.get(&id) else {
            world::log::warn_once(format!("放粒子：没有 {id} 这种粒子，或者没有注册它的样子，不放"));
            return None;
        };
        let k = &kinds.list[kind];
        let p = k.provider.create_particle(&mut ParticleCtx { pos, vel, color, sprites: k.sprites.len(), random: &mut self.random });
        if self.list.len() >= MAX {
            self.list.pop_front();
        }
        self.list.push_back(Live { kind, p });
        self.list.back_mut().map(|l| &mut l.p)
    }

    /// 每游戏刻。`player` 是玩家的（脚下的位置, 速度）；这一刻冒出来的下一刻才开始走。
    pub fn tick(&mut self, world: &impl Blocks, player: (DVec3, DVec3), camera: DVec3) {
        if self.list.is_empty() {
            return;
        }
        let kinds = self.kinds();
        let mut t = ParticleTick { level: &Seen { world, player }, spawned: Vec::new() };
        self.list.retain_mut(|l| {
            kinds.list[l.kind].provider.tick(&mut l.p, &mut t);
            !l.p.removed
        });
        for (id, pos, vel) in t.spawned {
            self.add(id, None, pos, vel, camera);
        }
    }

    /// 现在有的粒子，先放的在前。
    pub fn iter(&self) -> impl Iterator<Item = (Identifier, &SpriteParticle)> {
        self.list.iter().filter_map(|l| Some((self.kinds.as_ref()?.list[l.kind].id, &l.p)))
    }

    /// 生成看得见的那些的顶点（相对相机）。`light` 返回一个位置的 [天空光, 方块光]，0..1；`cam_q` 是相机的旋转。
    pub fn emit(&self, out: &mut Verts, sight: &Sight, cam_pos: DVec3, pt: f32, cam_q: glam::Quat, light: impl Fn(DVec3) -> [f32; 2]) {
        let Some(kinds) = &self.kinds else { return };
        for Live { kind, p } in &self.list {
            let k = &kinds.list[*kind];
            if p.hidden || k.sprites.is_empty() {
                continue;
            }
            let center = (p.old.lerp(p.pos, pt as f64) - cam_pos).as_vec3();
            let size = k.provider.quad_size(p, pt);
            if !sight.sees(center, size) {
                continue;
            }
            let (layer, [u, v]) = k.sprites[p.sprite_index(k.sprites.len())];
            let face = if k.provider.lies_flat() { glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2) } else { cam_q };
            let normal = (face * Vec3::Z).to_array();
            let (sin, cos) = (p.o_roll + (p.roll - p.o_roll) * pt).sin_cos();
            let corner = |x: f32, y: f32| (center + face * Vec3::new(x * cos - y * sin, x * sin + y * cos, 0.0) * size).to_array();
            let light = k.provider.light(p, pt, light(p.pos));
            let color = [p.color[0], p.color[1], p.color[2], p.alpha.clamp(0.0, 1.0)];
            let [tex, layer] = blockitem::tex_info(layer);
            let vert = |pos: [f32; 3], uv: [f32; 2]| gfx::EntityVertex { pos, uv, normal, color, light, info: [tex, layer, 2, 0] };
            // 和 entities.rs 的公告板一样：U 反着取
            let q = [vert(corner(1.0, -1.0), [0.0, v]), vert(corner(1.0, 1.0), [0.0, 0.0]), vert(corner(-1.0, 1.0), [u, 0.0]), vert(corner(-1.0, -1.0), [u, v])];
            let list = if p.translucent || p.alpha < 1.0 { &mut out.glass } else { &mut out.solid };
            list.extend([0, 1, 2, 2, 3, 0].map(|i| q[i]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{Kind, World};
    use crate::game::drops::Rng;

    const ASPECT: f32 = 16.0 / 9.0;

    /// 朝 (偏航, 俯仰) 看，上下视角 70 度。
    fn camera(yaw: f32, pitch: f32) -> gfx::Camera {
        let view = glam::Mat4::from_quat(crate::late::rotation(yaw, pitch, 0.0)).transpose();
        gfx::Camera { block: IVec3::ZERO, frac: Vec3::ZERO, view, fov_y: 70f32.to_radians() }
    }

    /// 方片有一个角在画面里的，一个都不能少；镜头在录制前又转了几度也不能少。
    #[test]
    fn nothing_on_screen_is_skipped() {
        let mut r = Rng::new(7);
        let mut shown = 0;
        for i in 0..200_000 {
            let (yaw, pitch) = (r.f() * 360.0, r.f() * 180.0 - 90.0);
            let cam = camera(yaw, pitch);
            let sight = Sight::new(&cam, ASPECT);
            let at = (Vec3::new(r.f(), r.f(), r.f()) * 2.0 - 1.0) * if i % 2 == 0 { 32.0 } else { 2.0 };
            let size = r.f();
            let late = camera(yaw + r.f() * 6.0 - 3.0, (pitch + r.f() * 6.0 - 3.0).clamp(-90.0, 90.0));
            let q = glam::Quat::from_mat4(&cam.view).conjugate();
            let on = [&cam, &late].iter().any(|c| {
                let m = c.view_proj(ASPECT);
                [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].iter().any(|&(x, y)| {
                    let p = m * (at + q * Vec3::new(x, y, 0.0) * size).extend(1.0);
                    p.w > 0.05 && p.x.abs() <= p.w && p.y.abs() <= p.w
                })
            });
            shown += on as u32;
            assert!(!on || sight.sees(at, size), "偏航 {yaw} 俯仰 {pitch}：{at} 大小 {size} 在画面里，却没画");
        }
        assert!(shown > 10_000, "前提：抽到的有不少在画面里，实际 {shown}");
    }

    /// 玩家四周 32 格里撒满（水里就是这样），只给看得见的那些算顶点。
    #[test]
    fn only_particles_in_view_are_built() {
        let mut w = World::new();
        let n = 4000;
        for _ in 0..n {
            let at = DVec3::new(w.rng.d(), w.rng.d(), w.rng.d()) * 64.0 - 32.0;
            let p = w.make(Kind::Block, at, DVec3::ZERO, [1.0; 3]);
            w.particles.push(p);
        }
        for pitch in [0.0, 90.0] {
            let cam = camera(30.0, pitch);
            let mut out = Verts::default();
            w.emit(&[], &mut out, &Sight::new(&cam, ASPECT), DVec3::ZERO, 0.0, glam::Quat::IDENTITY, DVec3::ZERO, |_, _, _| (15, 0));
            let built = out.solid.len() / 6;
            assert!((n / 10..n * 35 / 100).contains(&built), "俯仰 {pitch}：{n} 个里算了 {built} 个");
        }
    }
}
