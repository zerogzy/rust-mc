//! 方块自己冒的粒子和环境声（原版 ClientLevel.animateTick + 各方块的 animateTick）。
//!
//! 每刻在玩家周围随机抽 667 × 2 格（半径 16 和 32），抽到的方块看自己的状态冒一次。

use std::sync::LazyLock;

use glam::{DVec3, IVec3};
use sim::level::Level;
use sim::place::{facing_of, vec};
use world::blocks::{Support, flag, reg};
use world::{AIR, BlockId};

use crate::entities::{HONEY_HANG, Kind, World};
use crate::game::drops::Rng;
use crate::interact::EditWorld;
use crate::options::{SND_AMBIENT, SND_BLOCK, SND_WEATHER};
use crate::sound::Sounds;

#[derive(Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
enum A {
    None, Torch, WallTorch, RedTorch, RedWallTorch, Candle, Fire, Campfire, Furnace, EnderChest, EndRod, Firefly, Spore, Sponge,
    Mycelium, Leaves, RedOre, Wire, Repeater, Lever, Sand, Gravel, DeadBush, DryGrass, HangingMoss, Eyeblossom, Dripstone, Sculk, Rod, Hive, FdStove, KcStove, KgGrill, Mod,
}

static TABLE: LazyLock<Vec<A>> = LazyLock::new(|| {
    use A::*;
    #[rustfmt::skip]
    let t: &[(&str, A)] = &[
        ("RedstoneWallTorchBlock", RedWallTorch), ("RedstoneTorchBlock", RedTorch), ("WallTorchBlock", WallTorch), ("TorchBlock", Torch),
        ("AbstractCandleBlock", Candle), ("BaseFireBlock", Fire), ("CampfireBlock", Campfire), ("FurnaceBlock", Furnace), ("EnderChestBlock", EnderChest),
        ("EndRodBlock", EndRod), ("FireflyBushBlock", Firefly), ("SporeBlossomBlock", Spore), ("WetSpongeBlock", Sponge), ("MyceliumBlock", Mycelium),
        ("LeavesBlock", Leaves), ("RedStoneOreBlock", RedOre), ("RedstoneWireBlock", Wire), ("RepeaterBlock", Repeater), ("LeverBlock", Lever),
        ("SandBlock", Sand), ("FallingBlock", Gravel), ("ShortDryGrassBlock", DryGrass), ("TallDryGrassBlock", DryGrass), ("DryVegetationBlock", DeadBush),
        ("HangingMossBlock", HangingMoss), ("EyeblossomBlock", Eyeblossom), ("PointedDripstoneBlock", Dripstone), ("SculkSensorBlock", Sculk), ("LightningRodBlock", Rod),
        ("BeehiveBlock", Hive), ("FdStoveBlock", FdStove), ("KcStoveBlock", KcStove), ("KgGrillBlock", KgGrill),
    ];
    reg()
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            if sim::behavior::of(i as u16).is_some_and(|b| b.animates()) {
                return Mod;
            }
            b.class.split('>').find_map(|c| t.iter().find(|t| t.0 == c)).map_or(None, |t| t.1)
        })
        .collect()
});

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const WATER: [f32; 3] = [0.2, 0.3, 1.0];

struct Ctx<'a, W> {
    w: &'a W,
    out: &'a mut World,
    snd: &'a mut Sounds,
    r: Rng,
    raining: bool,
    thunder: Option<u64>,
}

impl<W: EditWorld> Ctx<'_, W> {
    fn get(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    fn n(&mut self, n: u32) -> u32 {
        (self.r.f() * n as f32) as u32
    }

    fn rnd(&mut self) -> DVec3 {
        DVec3::new(self.r.d(), self.r.d(), self.r.d())
    }

    fn sound(&mut self, cat: usize, name: &str, p: DVec3, volume: f32, pitch: f32) {
        self.snd.play(cat, name, Some(p.as_vec3()), volume, pitch);
    }

    /// 模组方块的 `animate_tick`。
    fn modded(&mut self, p: IVec3, id: BlockId) {
        let Some(b) = sim::behavior::of_state(id) else { return };
        let mut random = || self.r.f();
        let mut a = sim::behavior::Animate::new(&mut random);
        b.animate_tick(&mut a, id, p);
        let (particles, sounds) = (a.particles, a.sounds);
        let eye = p.as_dvec3();
        for c in &particles {
            self.out.put_particles(c, eye);
        }
        for (name, at, volume, pitch) in sounds {
            self.sound(SND_BLOCK, name.as_str(), at, volume, pitch);
        }
    }

    /// 抽到的一格。dark = 天黑了多少。
    fn block(&mut self, p: IVec3, dark: u8) {
        let id = self.get(p);
        if id == AIR {
            return;
        }
        let r = reg();
        let s = r.state(id);
        let b = p.as_dvec3();
        let mid = b + 0.5;
        match TABLE[s.block as usize] {
            A::None => {}
            A::Torch => self.torch(b + DVec3::new(0.5, 0.7, 0.5), id),
            A::WallTorch => {
                let o = -vec(facing_of(id)).as_dvec3() * 0.27;
                self.torch(b + DVec3::new(0.5, 0.92, 0.5) + o, id);
            }
            k @ (A::RedTorch | A::RedWallTorch) if r.is(id, "lit", "true") => {
                let o = if k == A::RedWallTorch { -vec(facing_of(id)).as_dvec3() * 0.27 + DVec3::Y * 0.22 } else { DVec3::ZERO };
                let at = b + DVec3::new(0.5, 0.7, 0.5) + (self.rnd() - 0.5) * 0.2 + o;
                self.out.spark(Kind::Dust, at, DVec3::ZERO, RED);
            }
            A::Candle if r.is(id, "lit", "true") => {
                #[rustfmt::skip]
                let at: &[[f64; 3]] = match r.get(id, "candles") {
                    None => &[[8.0, 16.0, 8.0]],
                    Some("1") => &[[8.0, 8.0, 8.0]],
                    Some("2") => &[[6.0, 7.0, 8.0], [10.0, 8.0, 7.0]],
                    Some("3") => &[[8.0, 5.0, 10.0], [6.0, 7.0, 8.0], [9.0, 8.0, 7.0]],
                    _ => &[[7.0, 5.0, 9.0], [10.0, 7.0, 9.0], [6.0, 7.0, 6.0], [9.0, 8.0, 6.0]],
                };
                for &o in at {
                    let q = b + DVec3::from(o) / 16.0;
                    let c = self.r.f();
                    if c < 0.3 {
                        self.out.puff("smoke", q, DVec3::ZERO, 1);
                        if c < 0.17 {
                            let (v, pitch) = (1.0 + self.r.f(), self.r.f() * 0.7 + 0.3);
                            self.sound(SND_BLOCK, "block.candle.ambient", q, v, pitch);
                        }
                    }
                    self.out.spark(Kind::SmallFlame, q, DVec3::ZERO, [1.0; 3]);
                }
            }
            A::Fire => {
                if self.n(24) == 0 {
                    let (v, pitch) = (1.0 + self.r.f(), self.r.f() * 0.7 + 0.3);
                    self.sound(SND_BLOCK, "block.fire.ambient", mid, v, pitch);
                }
                let burn = |q: IVec3| r.block(self.w.block(q.x, q.y, q.z)).ignite > 0;
                let below = self.get(p - IVec3::Y);
                if burn(p - IVec3::Y) || r.state(below).sturdy(2, Support::Full) {
                    for _ in 0..3 {
                        let o = self.rnd() * DVec3::new(1.0, 0.5, 1.0) + DVec3::Y * 0.5;
                        self.out.puff("large_smoke", b + o, DVec3::ZERO, 1);
                    }
                } else {
                    let near: Vec<usize> = [1usize, 0, 5, 4, 2].into_iter().filter(|&d| burn(p + vec(d))).collect();
                    for d in near {
                        for _ in 0..2 {
                            let mut o = self.rnd();
                            let k = self.r.d() * 0.1;
                            o[d / 2] = if d % 2 == 0 { 1.0 - k } else { k };
                            self.out.puff("large_smoke", b + o, DVec3::ZERO, 1);
                        }
                    }
                }
            }
            A::Campfire if r.is(id, "lit", "true") => {
                if self.n(10) == 0 {
                    let (v, pitch) = (0.5 + self.r.f(), self.r.f() * 0.7 + 0.6);
                    self.sound(SND_BLOCK, "block.campfire.crackle", mid, v, pitch);
                }
                if self.n(5) == 0 {
                    self.out.spark(Kind::Lava, mid, DVec3::ZERO, [1.0; 3]);
                }
            }
            A::Furnace if r.is(id, "lit", "true") => {
                let at = b + DVec3::new(0.5, 0.0, 0.5);
                if self.r.f() < 0.1 {
                    self.sound(SND_BLOCK, "block.furnace.fire_crackle", at, 1.0, 1.0);
                }
                let f = vec(facing_of(id)).as_dvec3();
                let ss = self.r.d() * 0.6 - 0.3;
                let o = f * 0.52 + DVec3::new(f.z.abs(), 0.0, f.x.abs()) * ss + DVec3::Y * (self.r.d() * 6.0 / 16.0);
                self.out.puff("smoke", at + o, DVec3::ZERO, 1);
                self.out.spark(Kind::Flame, at + o, DVec3::ZERO, [1.0; 3]);
            }
            // 农夫乐事 StoveBlock.animateTick：正面冒烟和火苗（噼啪声服务端放）
            A::FdStove if r.is(id, "lit", "true") => {
                let at = b + DVec3::new(0.5, 0.0, 0.5);
                let f = vec(facing_of(id)).as_dvec3();
                let ss = self.r.d() * 0.6 - 0.3;
                let o = f * 0.52 + DVec3::new(f.z.abs(), 0.0, f.x.abs()) * ss + DVec3::Y * (self.r.d() * 6.0 / 16.0);
                self.out.puff("smoke", at + o, DVec3::ZERO, 1);
                self.out.spark(Kind::Flame, at + o, DVec3::ZERO, [1.0; 3]);
            }
            // 森罗 StoveBlock.animateTick：噼啪声、顶上冒烟、正面火苗
            A::KcStove if r.is(id, "lit", "true") => {
                if self.n(10) == 0 {
                    let (v, pitch) = (0.5 + self.r.f(), self.r.f() * 0.7 + 0.6);
                    self.sound(SND_BLOCK, "block.campfire.crackle", mid, v, pitch);
                }
                let sg = |r: &mut Self| if r.r.f() < 0.5 { 1.0 } else { -1.0 };
                let (sx, sz) = (sg(self), sg(self));
                let top = mid + DVec3::new(self.r.d() / 3.0 * sx, 0.5 + self.r.d() / 3.0, self.r.d() / 3.0 * sz);
                self.out.puff("smoke", top, DVec3::ZERO, 1);
                let at = b + DVec3::new(0.5, 0.0, 0.5);
                let f = vec(facing_of(id)).as_dvec3();
                let ss = self.r.d() * 0.6 - 0.3;
                let o = f * 0.52 + DVec3::new(f.z.abs(), 0.0, f.x.abs()) * ss + DVec3::Y * (0.25 + self.r.d() * 6.0 / 16.0);
                self.out.spark(Kind::Flame, at + o, DVec3::ZERO, [1.0; 3]);
            }
            // 森罗烧烤 GrillBlock.animateTick：烤架底下冒烟、偶尔一点火苗
            A::KgGrill if r.is(id, "lit", "true") => {
                if self.n(3) == 0 {
                    let at = b + DVec3::new(0.25 + self.r.d() * 0.5, 0.22, 0.25 + self.r.d() * 0.5);
                    self.out.puff("smoke", at, DVec3::ZERO, 1);
                }
                if self.n(8) == 0 {
                    let at = b + DVec3::new(0.3 + self.r.d() * 0.4, 0.18, 0.3 + self.r.d() * 0.4);
                    self.out.spark(Kind::Flame, at, DVec3::new(0.0, 0.01, 0.0), [1.0; 3]);
                }
            }
            A::Mod => self.modded(p, id),
            A::EnderChest => {
                for _ in 0..3 {
                    let (fx, fz) = (if self.r.f() < 0.5 { -1.0 } else { 1.0 }, if self.r.f() < 0.5 { -1.0 } else { 1.0 });
                    let at = b + DVec3::new(0.5 + 0.25 * fx, self.r.d(), 0.5 + 0.25 * fz);
                    let v = DVec3::new(self.r.d() * fx, (self.r.d() - 0.5) * 0.125, self.r.d() * fz);
                    self.out.spark(Kind::Portal, at, v, [1.0; 3]);
                }
            }
            A::EndRod if self.n(5) == 0 => {
                let k = 0.4 - (self.r.d() + self.r.d()) * 0.4;
                let at = b + 0.55 - self.rnd() * 0.1 + vec(facing_of(id)).as_dvec3() * k;
                let v = (self.rnd() + self.rnd() - 1.0) * 0.0122;
                self.out.spark(Kind::EndRod, at, v, [1.0; 3]);
            }
            A::Firefly => {
                let [sky, block] = self.w.light(p + IVec3::Y);
                if self.n(30) == 0 && dark >= 4 && sky == 15 {
                    self.sound(SND_AMBIENT, "block.firefly_bush.idle", b, 1.0, 1.0);
                }
                if sky.saturating_sub(dark).max(block) <= 13 && self.r.f() <= 0.7 {
                    let at = b + self.rnd() * DVec3::new(10.0, 5.0, 10.0) - DVec3::new(5.0, 0.0, 5.0);
                    let v = 0.5 - self.rnd();
                    self.out.spark(Kind::Firefly, at, v, [1.0; 3]);
                }
            }
            A::Spore => {
                let at = b + self.rnd().with_y(0.7);
                self.out.spark(Kind::Spore, at, DVec3::ZERO, [0.32, 0.5, 0.22]);
                for _ in 0..14 {
                    let q = p + IVec3::new(self.n(21) as i32 - 10, -(self.n(10) as i32), self.n(21) as i32 - 10);
                    if !r.state(self.get(q)).flag(flag::COLLISION_FULL) {
                        let at = q.as_dvec3() + self.rnd();
                        self.out.spark(Kind::SporeAir, at, DVec3::ZERO, [0.32, 0.5, 0.22]);
                    }
                }
            }
            A::Sponge => {
                let d = self.n(6) as usize;
                if d != 2 && !r.state(self.get(p + vec(d))).sturdy(d ^ 1, Support::Full) {
                    let mut o = self.rnd() * DVec3::new(1.0, 0.8, 1.0);
                    match d {
                        3 => o.y = -0.05,
                        _ => o[d / 2] = if d % 2 == 0 { 1.0 } else { 0.05 },
                    }
                    self.out.spark(Kind::Hang(false), b + o, DVec3::ZERO, WATER);
                }
            }
            A::Mycelium if self.n(10) == 0 => {
                let at = b + self.rnd().with_y(1.1);
                self.out.spark(Kind::Mote, at, DVec3::ZERO, [1.0; 3]);
            }
            A::Leaves => self.leaves(p, id),
            A::RedOre if r.is(id, "lit", "true") => {
                for d in 0..6 {
                    let n = vec(d);
                    if !r.state(self.get(p + n)).flag(flag::SOLID_RENDER) {
                        let mut o = self.rnd();
                        o[d / 2] = 0.5 + 0.5625 * n[d / 2] as f64;
                        self.out.spark(Kind::Dust, b + o, DVec3::ZERO, RED);
                    }
                }
            }
            A::Wire => {
                let power: f32 = r.get(id, "power").and_then(|v| v.parse().ok()).unwrap_or(0.0);
                if power > 0.0 {
                    let k = power / 15.0;
                    let c = [k * 0.6 + 0.4, (k * k * 0.7 - 0.5).max(0.0), (k * k * 0.6 - 0.7).max(0.0)];
                    for (n, d) in [("north", 5), ("east", 0), ("south", 4), ("west", 1)] {
                        match r.get(id, n) {
                            Some("up") => {
                                self.line(p, c, d, 2, -0.5, 0.5);
                                self.line(p, c, 3, d, 0.0, 0.5);
                            }
                            Some("side") => self.line(p, c, 3, d, 0.0, 0.5),
                            _ => self.line(p, c, 3, d, 0.0, 0.3),
                        }
                    }
                }
            }
            A::Repeater if r.is(id, "powered", "true") => {
                let delay: f64 = r.get(id, "delay").and_then(|v| v.parse().ok()).unwrap_or(1.0);
                let o = if self.r.f() < 0.5 { delay * 2.0 - 1.0 } else { -5.0 } / 16.0;
                let at = b + DVec3::new(0.5, 0.4, 0.5) + (self.rnd() - 0.5) * 0.2 + vec(facing_of(id)).as_dvec3() * o;
                self.out.spark(Kind::Dust, at, DVec3::ZERO, RED);
            }
            A::Lever if r.is(id, "powered", "true") && self.r.f() < 0.25 => {
                // LeverBlock.makeParticle：往贴着的那面退 0.1，再往把手反方向 0.2
                let f = vec(facing_of(id)).as_dvec3();
                let up = match r.get(id, "face") {
                    Some("floor") => DVec3::Y,
                    Some("ceiling") => -DVec3::Y,
                    _ => f,
                };
                self.out.spark(Kind::Dust, mid - f * 0.1 - up * 0.2, DVec3::ZERO, RED);
            }
            k @ (A::Sand | A::Gravel) => {
                let below = self.get(p - IVec3::Y);
                if self.n(16) == 0 && (below == AIR || r.block(below).is("LiquidBlock")) {
                    let at = b + self.rnd().with_y(-0.05);
                    let c = match r.block(id).name {
                        "sand" => [0.859, 0.827, 0.627],
                        "red_sand" => [0.663, 0.345, 0.129],
                        "gravel" => [0.502, 0.486, 0.482],
                        _ => [0.45; 3],
                    };
                    self.out.spark(Kind::FallDust, at, DVec3::ZERO, c);
                }
                if k == A::Sand && self.n(2100) == 0 && self.get(p + IVec3::Y) == AIR && self.desert(p) {
                    self.sound(SND_AMBIENT, "block.sand.idle", b, 1.0, 1.0);
                }
            }
            A::DryGrass if self.n(200) == 0 && self.dry(p) => self.sound(SND_AMBIENT, "block.dry_grass.ambient", b, 1.0, 1.0),
            A::DeadBush if self.n(130) == 0 && self.dry(p) => self.sound(SND_AMBIENT, "block.deadbush.idle", b, 1.0, 1.0),
            A::HangingMoss if self.n(500) == 0 && r.block(self.get(p + IVec3::Y)).name.starts_with("pale_oak_l") => {
                self.sound(SND_AMBIENT, "block.pale_hanging_moss.idle", b, 1.0, 1.0)
            }
            A::Eyeblossom if self.n(700) == 0 && r.block(id).name == "open_eyeblossom" && r.block(self.get(p - IVec3::Y)).name == "pale_moss_block" => {
                self.sound(SND_AMBIENT, "block.eyeblossom.idle", b, 1.0, 1.0)
            }
            // LightningRodBlock.animateTick：打雷时顶上冒电火花
            A::Rod => {
                if self.thunder.is_some_and(|t| self.n(200) as u64 <= t % 200) && self.w.roof(p.x, p.z) == p.y + 1 {
                    let at = mid + vec(facing_of(id)).as_dvec3() * 0.5;
                    self.out.puff("spark", at, DVec3::splat(0.12), 1 + (self.r.f() * 2.0) as u32);
                }
            }
            A::Dripstone => self.dripstone(p, id),
            // 装满蜂蜜的蜂箱往下滴（BeehiveBlock.animateTick）
            A::Hive if r.is(id, "honey_level", "5") && self.r.f() >= 0.3 => self.ooze(p, id, Kind::HoneyHang, HONEY_HANG),
            A::Sculk if r.is(id, "sculk_sensor_phase", "active") => {
                let d = [0usize, 1, 4, 5][self.n(4) as usize];
                let mut o = self.rnd().with_y(0.25);
                o[d / 2] = 0.5 + 0.6 * vec(d)[d / 2] as f64;
                self.out.spark(Kind::Dust, b + o, DVec3::ZERO, [0.22, 0.84, 0.88]);
            }
            _ => {}
        }
        // 流体自己
        // 模组流体没有自己的气泡、水声（NeoForge `Fluid.animateTick` 默认什么也不做）
        let Some(f) = sim::fluid::fluid_of(id).filter(|f| f.water() || f.lava()) else { return };
        let level: u8 = if r.block(id).is("LiquidBlock") { r.get(id, "level").and_then(|v| v.parse().ok()).unwrap_or(0) } else { 0 };
        if f.lava() {
            if self.get(p + IVec3::Y) == AIR {
                let (v, pitch) = (0.2 + self.r.f() * 0.2, 0.9 + self.r.f() * 0.15);
                if self.n(100) == 0 {
                    let at = b + self.rnd().with_y(1.0);
                    self.out.spark(Kind::Lava, at, DVec3::ZERO, [1.0; 3]);
                    self.sound(SND_AMBIENT, "block.lava.pop", at, v, pitch);
                }
                if self.n(200) == 0 {
                    self.sound(SND_AMBIENT, "block.lava.ambient", b, v, pitch);
                }
            }
        } else if (1..8).contains(&level) {
            if self.n(64) == 0 {
                let (v, pitch) = (self.r.f() * 0.25 + 0.75, self.r.f() + 0.5);
                self.sound(SND_AMBIENT, "block.water.ambient", mid, v, pitch);
            }
        } else if self.n(10) == 0 {
            let at = b + self.rnd();
            self.out.spark(Kind::Under, at, DVec3::ZERO, [0.4, 0.4, 0.7]);
        }
        if self.n(10) == 0 {
            self.seep(p - IVec3::Y, f.lava(), r.state(id).sturdy(3, Support::Full));
        }
    }

    fn torch(&mut self, at: DVec3, id: BlockId) {
        self.out.puff("smoke", at, DVec3::ZERO, 1);
        let k = if reg().block(id).name.starts_with("copper") { Kind::CopperFlame } else { Kind::Flame };
        self.out.spark(k, at, DVec3::ZERO, [1.0; 3]);
    }

    /// RedstoneWireBlock.spawnParticlesAlongLine。
    fn line(&mut self, p: IVec3, c: [f32; 3], side: usize, along: usize, from: f64, to: f64) {
        let span = to - from;
        if self.r.d() < 0.2 * span {
            let k = from + span * self.r.d();
            let at = p.as_dvec3() + 0.5 + vec(side).as_dvec3() * 0.4375 + vec(along).as_dvec3() * k;
            self.out.spark(Kind::Dust, at, DVec3::ZERO, c);
        }
    }

    fn leaves(&mut self, p: IVec3, id: BlockId) {
        let r = reg();
        let n = r.block(id).name;
        // LeavesBlock.makeDrippingWaterParticles
        if self.raining && self.n(60) == 0 && self.rained(p + IVec3::Y) && !r.state(self.get(p - IVec3::Y)).sturdy(2, Support::Full) {
            let at = p.as_dvec3() + self.rnd().with_y(-0.05);
            self.out.spark(Kind::Hang(false), at, DVec3::ZERO, WATER);
        }
        if !self.out.litter {
            // FallingParticlesLeavesBlock.makeFallingLeavesParticles
            let chance = match n {
                "cherry_leaves" => 0.1,
                "pale_oak_leaves" => 0.02,
                _ => 0.01,
            };
            if self.r.f() < chance && !r.state(self.get(p - IVec3::Y)).sturdy(2, Support::Full) {
                let at = p.as_dvec3() + self.rnd().with_y(-0.05);
                self.out.shed(at, id);
            }
            return;
        }
        let chance = match n {
            "cherry_leaves" => 0.06,
            "pale_oak_leaves" => 0.02,
            // 针叶几乎不掉
            "spruce_leaves" => 0.001,
            _ => 0.01,
        };
        // 一阵风过来掉得多
        let g = crate::foliage::gust(p.x as f64, p.z as f64, self.out.wind[0]) * self.out.wind[1];
        if self.r.f() < chance * (0.3 + g * 1.5) && !r.state(self.get(p - IVec3::Y)).sturdy(2, Support::Full) {
            let at = p.as_dvec3() + self.rnd().with_y(-0.05);
            self.out.shed(at, id);
        }
    }

    /// 上面有水或岩浆，隔着一层方块往下渗（trySpawnDripParticles）。p = 流体下面那一格，solid = 流体那格底面是实的（含水方块）。
    fn seep(&mut self, p: IVec3, lava: bool, solid: bool) {
        let r = reg();
        let id = self.get(p);
        if sim::fluid::fluid_of(id).is_some() {
            return;
        }
        let boxes = r.collision(id);
        let c = if lava { [1.0; 3] } else { WATER };
        let fold = |i: usize, f: fn(f32, f32) -> f32, s: f32| boxes.iter().map(|b| b[i]).fold(s, f) as f64;
        let b = p.as_dvec3();
        if fold(4, f32::max, 0.0) < 1.0 {
            if solid {
                let at = b + self.rnd().with_y(0.95);
                self.out.spark(Kind::Hang(lava), at, DVec3::ZERO, c);
            }
            return;
        }
        if r.block(id).name.contains("glass") {
            return;
        }
        self.ooze(p, id, Kind::Hang(lava), c);
    }

    /// 一格方块的底面往下挂一滴。
    fn ooze(&mut self, p: IVec3, id: BlockId, kind: Kind, c: [f32; 3]) {
        let r = reg();
        let boxes = r.collision(id);
        let fold = |i: usize, f: fn(f32, f32) -> f32, s: f32| boxes.iter().map(|b| b[i]).fold(s, f) as f64;
        let bottom = fold(1, f32::min, 1.0);
        let below = self.get(p - IVec3::Y);
        let open = r.collision(below).iter().all(|b| b[4] < 1.0) && sim::fluid::fluid_of(below).is_none();
        if bottom > 0.0 || open {
            let (lo, hi) = (DVec3::new(fold(0, f32::min, 1.0), 0.0, fold(2, f32::min, 1.0)), DVec3::new(fold(3, f32::max, 0.0), 0.0, fold(5, f32::max, 0.0)));
            let o = (lo + (hi - lo) * self.rnd()).with_y(bottom - 0.05);
            self.out.spark(kind, p.as_dvec3() + o, DVec3::ZERO, c);
        }
    }

    /// 倒挂的滴水石锥：根上面一格是什么就滴什么。
    fn dripstone(&mut self, p: IVec3, id: BlockId) {
        let r = reg();
        if !r.is(id, "vertical_direction", "down") || !r.is(id, "thickness", "tip") || r.is(id, "waterlogged", "true") {
            return;
        }
        let c = self.r.f();
        if c > 0.12 {
            return;
        }
        let Some(root) = (1..11).map(|k| p + IVec3::Y * k).find(|&q| !r.block(self.get(q)).is("PointedDripstoneBlock")) else { return };
        let above = self.get(root + IVec3::Y);
        let fluid = sim::fluid::fluid_of(above).filter(|f| f.water() || f.lava());
        let lava = fluid.is_some_and(|f| f.lava());
        if c < 0.02 || fluid.is_some() || r.block(above).name == "mud" {
            let [ox, _, oz] = r.offset(id, p.x, p.z);
            let at = p.as_dvec3() + DVec3::new(0.5 + ox as f64, 0.25, 0.5 + oz as f64);
            self.out.spark(Kind::DripHang(lava), at, DVec3::ZERO, if lava { [1.0; 3] } else { WATER });
        }
    }

    fn rained(&self, p: IVec3) -> bool {
        let c = self.w.climate(p.x, p.z);
        self.raining && self.w.roof(p.x, p.z) <= p.y && c.rain && !c.cold(p.y)
    }

    /// 雨点砸在地上的水花、雨声（ClientLevel.tickWeatherEffects）。cam = 眼睛。
    fn rain(&mut self, cam: IVec3, rain: f32) {
        let r = reg();
        let n = (0.225 * 21.0 * 21.0 * rain * rain) as u32;
        let mut heard = None;
        for _ in 0..n {
            let p = cam + IVec3::new(self.n(21) as i32 - 10, 0, self.n(21) as i32 - 10);
            let top = self.w.roof(p.x, p.z);
            let c = self.w.climate(p.x, p.z);
            if top <= self.w.height().min_y() || top >= self.w.height().end() || (top - cam.y).abs() > 10 || !c.rain || c.cold(top) {
                continue;
            }
            let below = IVec3::new(p.x, top - 1, p.z);
            heard = Some(below);
            let id = self.get(below);
            let get = |q: IVec3| self.w.block(q.x, q.y, q.z);
            let high = r.collision(id).iter().map(|b| b[4]).fold(0.0f32, f32::max).max(sim::fluid::height(&get, below));
            let at = below.as_dvec3() + DVec3::new(self.r.d(), high as f64, self.r.d());
            let hot = r.state(id).lava() || matches!(r.block(id).name, "magma_block") || r.block(id).is("CampfireBlock") && r.is(id, "lit", "true");
            if hot {
                self.out.puff("smoke", at, DVec3::ZERO, 1);
            } else {
                self.out.spark(Kind::Splash, at, DVec3::ZERO, [1.0; 3]);
            }
        }
        if let Some(p) = heard {
            let quiet = self.out.rain_sound;
            self.out.rain_sound += 1;
            if self.n(3) < quiet {
                self.out.rain_sound = 0;
                if p.y > cam.y + 1 && self.w.roof(cam.x, cam.z) > cam.y {
                    self.sound(SND_WEATHER, "weather.rain.above", p.as_dvec3() + 0.5, 0.1, 0.5);
                } else {
                    self.sound(SND_WEATHER, "weather.rain", p.as_dvec3() + 0.5, 0.2, 1.0);
                }
            }
        }
    }

    fn sandy(&self, p: IVec3) -> bool {
        matches!(reg().block(self.get(p)).name, "sand" | "red_sand")
    }

    fn dry(&self, p: IVec3) -> bool {
        (1..3).all(|k| self.sandy(p - IVec3::Y * k) || reg().block(self.get(p - IVec3::Y * k)).name.ends_with("terracotta"))
    }

    /// 四面 8 格外至少三面也是露天的沙子。
    fn desert(&self, p: IVec3) -> bool {
        let side = |d: usize| {
            let q = p + vec(d) * 8;
            (-5..=5).any(|k| self.sandy(q + IVec3::Y * k) && self.get(q + IVec3::Y * (k + 1)) == AIR)
        };
        [0, 1, 4, 5].iter().filter(|&&d| side(d)).count() >= 3
    }
}

pub fn tick(w: &impl EditWorld, lv: &Level, seen: &crate::replica::block_entity::BlockEntities, weather: &sim::weather::Weather, out: &mut World, snd: &mut Sounds, center: IVec3) {
    let seed = ((out.rng.f() * 1e7) as u64 ^ lv.time << 24).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let thunder = (weather.is_thundering() && weather.is_raining()).then_some(lv.time);
    let mut c = Ctx { w, out, snd, r: Rng::new(seed), raining: weather.is_raining(), thunder };
    if weather.rain > 0.0 {
        c.rain(center + IVec3::Y, weather.rain);
    }
    let dark = lv.sky_darken();
    for _ in 0..667 {
        for r in [16, 32] {
            let mut o = || c.n(r) as i32 - c.n(r) as i32;
            let p = center + IVec3::new(o(), o(), o());
            c.block(p, dark);
        }
    }
    // StoveBlockEntity.particleTick：点着的炉灶上每样东西 20% 冒三缕烟
    for (p, be) in seen.iter() {
        if (p - center).abs().max_element() > 32 || sim::level::kind(c.get(p)) != sim::level::Kind::FdStove || !reg().is(c.get(p), "lit", "true") {
            continue;
        }
        let f = facing_of(c.get(p));
        let (fv, cw) = (vec(f).as_dvec3(), vec(sim::place::cw(f)).as_dvec3());
        const AT: [(f64, f64); 6] = [(0.3, 0.2), (0.0, 0.2), (-0.3, 0.2), (0.3, -0.2), (0.0, -0.2), (-0.3, -0.2)];
        for (i, s) in be.items.iter().enumerate().take(6) {
            if s.is_none() || c.r.f() >= 0.2 {
                continue;
            }
            let (mut ox, mut oy) = (AT[i].0 as f32 as f64, AT[i].1 as f32 as f64);
            if fv.x != 0.0 {
                (ox, oy) = (oy, ox);
            }
            let at = p.as_dvec3() + DVec3::new(0.5 - fv.x * ox + cw.x * ox, 1.0, 0.5 - fv.z * oy + cw.z * oy);
            for _ in 0..3 {
                c.out.puff("smoke", at, DVec3::new(0.0, 5.0e-4, 0.0), 1);
            }
        }
    }
    // GrillLoopSound：点着、架上有串就一直滋滋响（0.65 音量，声源在 y+0.35）
    for (p, be) in seen.iter() {
        let id = c.get(p);
        if (p - center).abs().max_element() > 24 || sim::level::kind(id) != sim::level::Kind::KgGrill || !reg().is(id, "lit", "true") || be.items.iter().all(|s| s.is_none()) {
            continue;
        }
        let key = 0x4B47_0000_0000_0000 ^ ((p.x as u64 & 0xFFFFF) << 28 | (p.z as u64 & 0xFFFFF) << 8 | (p.y as u64 & 0xFF));
        c.snd.hold(key, SND_BLOCK, "grilling.grill_loop", Some((p.as_dvec3() + DVec3::new(0.5, 0.35, 0.5)).as_vec3()), 0.65, 1.0);
    }
    // 正在倒的树一路抖叶子
    for t in &lv.timber {
        let (pos, q) = t.pose(1.0);
        for _ in 0..2 {
            if let Some(&(p, id)) = t.cells[t.branches..].get(c.n((t.cells.len() - t.branches) as u32) as usize) {
                c.out.shed(pos + q * (p.as_dvec3() + 0.5 - t.hinge), id);
            }
        }
    }
    for (at, lava) in std::mem::take(&mut c.out.drips) {
        let v = 0.3 + c.r.f() * 0.7;
        c.sound(SND_BLOCK, if lava { "block.pointed_dripstone.drip_lava" } else { "block.pointed_dripstone.drip_water" }, at, v, 1.0);
    }
}
