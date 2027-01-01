//! 每个游戏刻里的表现：声音、粒子、脚步声。世界的事先由 `Game::settle` 结算，这里只看它给的事件表（原版交互参考 第 4、5 章）。

use glam::{DVec3, IVec3, Vec3};
use sim::player::Player;
use sim::player::steps::Steps;
use sim::collide::Blocks;
use world::{AIR, BlockId, Identifier};
use world::blocks::reg;

use crate::entities::{Kind, World};
use crate::game::show::{BREWED, COBWEB_PLACED, DESTROY_BLOCK, DESTROY_PROGRESS, DESTROY_PROGRESS_SOUND, EXTINGUISH_FIRE, FACES, INSTANT_POTION_BREAK, INSTANT_POTION_SPLASH, POTION_BREAK, POTION_SPLASH, TELEPORT_TRAIL};
use crate::game::{Particle, Show, Source};
use crate::interact::Event;
use crate::options::{SND_BLOCK, SND_NEUTRAL, SND_PLAYER, SND_WEATHER};
use crate::sound::Sounds;

/// 捡走的那一个，和还留在世界里的叠球分开。
pub struct OrbCopy {
    pub by: u32,
    pub orb: sim::orb::Orb,
    life: u8,
}

impl OrbCopy {
    pub fn pos(&self, target: DVec3, pt: f32) -> DVec3 {
        let t = (self.life as f64 + pt as f64) / 3.0;
        self.orb.pos.lerp(target, t * t)
    }
}

pub struct Fx {
    pub orb_copies: Vec<OrbCopy>,
    pub world: World,
    pub sounds: Sounds,
    pub lids: crate::lids::Lids,
    /// 正在被冲走的掉落物。
    pub flushed: Vec<crate::flushed::Flushed>,
    /// 沉浸工程电线的形状缓存。
    pub iewire: crate::iewire::Cache,
    /// 模组自己放的声音（mp3、样本流）。
    pub streams: crate::streams::Streams,
    /// 自己的脚步声。
    steps: Steps,
    /// 收到的挖掘中的碎屑：哪一格、哪一面、有没有敲击声。要看那一格是什么方块，等 [`Fx::breaking`] 放。
    digs: Vec<(IVec3, IVec3, bool)>,
}

fn center(p: IVec3) -> Vec3 {
    p.as_vec3() + Vec3::splat(0.5)
}

impl Fx {
    pub fn new(sounds: Sounds) -> Self {
        Self { orb_copies: Vec::new(), world: World::new(), sounds, lids: Default::default(), flushed: Vec::new(), iewire: Default::default(), streams: Default::default(), steps: Steps::default(), digs: Vec::new() }
    }

    /// 换世界：清掉实体和没放完的音效。
    pub fn reset(&mut self) {
        self.world = World::new();
        self.lids = Default::default();
        self.flushed.clear();
        self.orb_copies.clear();
        self.steps = Steps::default();
        self.digs.clear();
        self.streams.reset(&self.sounds);
        self.sounds.stop_voices();
    }

    /// 方块自己的一种声音：kind 0 破坏 1 脚步 2 放置 3 敲击。
    fn block_sound(&mut self, category: usize, id: BlockId, kind: usize, at: Vec3, volume: impl Fn(f32) -> f32, pitch: f32) {
        let b = reg().block(id);
        self.sounds.play(category, b.sounds[kind], Some(at), volume(b.volume), b.pitch * pitch);
    }

    pub fn event(&mut self, e: &Event) {
        match e {
            &Event::Placed { pos, id } => self.block_sound(SND_BLOCK, id, 2, center(pos), |v| (v + 1.0) / 2.0, 0.8),
            // 开始挖的那一下自己放，之后的照服务端发的放（net-block-effects D1）
            &Event::Hit { pos, id, face, destroy_ticks: u32::MAX } => self.breaking_effects(pos, face, id, true),
            Event::Sound(name) => {
                let pitch = 0.8 + self.sounds.rand() * 0.4;
                self.sounds.play(SND_PLAYER, name, None, 0.8, pitch);
            }
            _ => {}
        }
    }

    /// 一个碎屑，`knock` = 加一声敲击 (volume+1)/8、pitch×0.5（ClientLevel.addBreakingBlockEffects）。
    fn breaking_effects(&mut self, pos: IVec3, face: IVec3, id: BlockId, knock: bool) {
        self.world.crack_particle(pos, face, id);
        if knock {
            self.block_sound(SND_BLOCK, id, 3, center(pos), |v| (v + 1.0) / 8.0, 0.5);
        }
    }

    /// 放掉收到的挖掘中的碎屑和敲击声，一刻一次。
    pub fn breaking(&mut self, w: &impl Blocks) {
        for (pos, face, knock) in std::mem::take(&mut self.digs) {
            let id = w.block(pos.x, pos.y, pos.z);
            if id != AIR {
                self.breaking_effects(pos, face, id, knock);
            }
        }
    }

    /// 照收到的表放声音、粒子（`replica::effects`）。`eye` = 看的人的眼睛在哪。
    pub fn show(&mut self, list: Vec<Show>, eye: DVec3) {
        for e in list {
            match e {
                // 破坏声 (volume+1)/2、pitch×0.8，然后碎屑
                Show::LevelEvent { event: DESTROY_BLOCK, pos, data: id } => {
                    self.block_sound(SND_BLOCK, id, 0, pos.as_vec3(), |v| (v + 1.0) / 2.0, 0.8);
                    self.world.destroy_particles(pos.floor().as_ivec3(), id);
                }
                Show::LevelEvent { event: event @ (POTION_SPLASH | INSTANT_POTION_SPLASH), pos, data: color } => self.world.potion_splash(pos, color, event == INSTANT_POTION_SPLASH, eye),
                Show::LevelEvent { event: BREWED, pos, .. } => self.sounds.play(SND_BLOCK, "block.brewing_stand.brew", Some((pos + 0.5).as_vec3()), 1.0, 1.0),
                Show::LevelEvent { event: EXTINGUISH_FIRE, pos, .. } => {
                    let pitch = 2.6 + (self.sounds.rand() - self.sounds.rand()) * 0.8;
                    self.sounds.play(SND_BLOCK, "block.fire.extinguish", Some(pos.as_vec3()), 0.5, pitch);
                }
                Show::LevelEvent { event: POTION_BREAK | INSTANT_POTION_BREAK, pos, .. } => {
                    let pitch = self.sounds.rand() * 0.1 + 0.9;
                    self.sounds.play(SND_NEUTRAL, "entity.splash_potion.break", Some(pos.as_vec3()), 1.0, pitch);
                }
                Show::LevelEvent { event: COBWEB_PLACED, pos, .. } => {
                    self.world.poof_in(pos.floor(), 10, eye);
                    let pitch = (self.sounds.rand() - self.sounds.rand()) * 0.2 + 1.0;
                    self.sounds.play(SND_BLOCK, "block.cobweb.place", Some(pos.as_vec3()), 1.0, pitch);
                }
                // LevelEventHandler 2018：128 颗传送门粒子撒在两格之间
                Show::LevelEvent { event: TELEPORT_TRAIL, pos, data } => {
                    let from = pos.floor();
                    let to = sim::mob::unpack_difference(from.as_ivec3(), data).as_dvec3();
                    let portal = Identifier::parse("minecraft:portal").expect("原版的名字");
                    for _ in 0..128 {
                        let mut r = || self.sounds.rand() as f64;
                        let k = r();
                        let v = DVec3::new(r() - 0.5, r() - 0.5, r() - 0.5) * 0.2;
                        // 末影人宽 0.6、高 2.9
                        let at = to.lerp(from, k) + DVec3::new((r() - 0.5) * 1.2, r() * 2.9, (r() - 0.5) * 1.2);
                        if let sim::hooks::Cmd::Particles(c) = sim::hooks::Cmd::add_particle(portal, at, v) {
                            self.world.put_particles(&c, eye);
                        }
                    }
                }
                Show::LevelEvent { event: event @ (DESTROY_PROGRESS | DESTROY_PROGRESS_SOUND), pos, data } => {
                    let face = FACES[(data as usize).min(FACES.len() - 1)];
                    self.digs.push((pos.floor().as_ivec3(), face, event == DESTROY_PROGRESS_SOUND));
                }
                Show::LevelEvent { event, .. } => world::log::warn_once(format!("事件表里有不认识的 LevelEvent {event}，不放")),
                Show::Sound { sound, source, pos, volume, pitch, spread } => {
                    let category = match source {
                        Source::Weather => SND_WEATHER,
                        Source::Blocks => SND_BLOCK,
                        Source::Neutral => SND_NEUTRAL,
                        Source::Players => SND_PLAYER,
                        // 两边的类别次序一样（`options::SOUND_CATEGORIES`）
                        Source::Of(n) => n as usize,
                    };
                    let k = if spread == 0.0 { 0.0 } else { (self.sounds.rand() - self.sounds.rand()) * spread };
                    self.sounds.play(category, &sound, Some(pos.as_vec3()), volume, pitch + k);
                }
                Show::StopSound { source, sound } => self.sounds.stop(source.map(usize::from), sound.as_deref()),
                Show::LevelParticles { particle: Particle::Named("poof"), pos, dist, count } => self.world.poof(pos, dist, count, eye),
                Show::LevelParticles { particle: Particle::Named("composter"), pos, dist, count } => self.world.compost(pos, dist, count, eye),
                Show::LevelParticles { particle: Particle::Named(name), pos, dist, count } => self.world.puff(name, pos, dist, count),
                Show::LevelParticles { particle: Particle::Item(id), pos, count, .. } => self.world.bits(pos, id, count),
                Show::Particles(c) => self.world.put_particles(&c, eye),
                Show::Explode { center, radius, volume } => {
                    let (a, b) = (self.sounds.rand(), self.sounds.rand());
                    self.sounds.play(SND_BLOCK, "entity.generic.explode", Some(center.as_vec3()), volume, (1.0 + (a - b) * 0.2) * 0.7);
                    if volume == 4.0 {
                        self.world.puff("blast", center, DVec3::splat(radius as f64 * 0.5), 24);
                    }
                }
                Show::Lid { pos, open } => self.lids.open(pos, open),
                Show::Ring { pos, dir } => self.lids.ring(pos, dir),
                Show::Survey { pos } => {
                    let c = pos.as_dvec3() + DVec3::new(0.5, 0.25, 0.5);
                    let mut a = 0.0f64;
                    while a < 360.0 {
                        let (xa, za) = (a.to_radians().sin() * 0.75, a.to_radians().cos() * 0.75);
                        let large = self.sounds.rand() >= 0.5;
                        self.world.smoke_at(large, c + DVec3::new(xa, 0.0, za), DVec3::new(0.05 * xa, 0.0, 0.05 * za));
                        a += 11.25;
                    }
                }
                Show::Crash { wood, leaves } => self.world.crash(&wood, &leaves),
                Show::Trail { pos, vel } => {
                    let (a, b) = (self.sounds.rand(), self.sounds.rand());
                    self.world.spark(Kind::Star, pos, vel + DVec3::new(a as f64 - 0.5, 0.0, b as f64 - 0.5) * 0.15, [1.0; 3]);
                }
                Show::Firework { pos, vel, firework } => self.world.shows.push(crate::fireworks::Show::new(pos, vel, firework)),
                Show::Flushed { pos, stack } => self.flushed.push(crate::flushed::Flushed { pos, stack, age: 0 }),
                Show::Ext(f) => {
                    use sim::player::ext::ExtParticle as P;
                    match f {
                        P::Dust { pos, v, id, .. } => self.world.dust(pos, v, id),
                        P::EndRod { pos, v } => self.world.spark(Kind::EndRod, pos, v, [1.0; 3]),
                        P::Destroy(at, id) => self.world.destroy_particles(at, id),
                    }
                }
            }
        }
    }

    /// 要放好几刻的（烟花、滴落的蜂蜜）往前走一步，每刻只调一次。`feet` = 看的人的脚在哪。
    pub fn tick(&mut self, feet: DVec3) {
        let mut shows = std::mem::take(&mut self.world.shows);
        shows.retain_mut(|s| s.tick(&mut self.world, &mut self.sounds, feet));
        self.world.shows = shows;
        for at in std::mem::take(&mut self.world.honey) {
            let v = 0.3 + self.sounds.rand() * 0.7;
            self.sounds.play(SND_BLOCK, "block.beehive.drip", Some(at.as_vec3()), v, 1.0);
        }
    }

    /// 一只蜜蜂的嗡嗡声。
    pub fn hum(&mut self, id: u32, angry: bool, pos: DVec3, volume: f32, pitch: f32) {
        let (kind, name) = if angry { (3u64, "entity.bee.loop_aggressive") } else { (2, "entity.bee.loop") };
        self.sounds.hold(kind << 32 | id as u64, SND_NEUTRAL, name, Some(pos.as_vec3()), volume, pitch);
    }

    /// 一直响着的：鞘翅的风声（ElytraOnPlayerSoundInstance）。
    pub fn loops(&mut self, p: &Player) {
        if p.gliding > 20 {
            let fast = p.delta.length_squared() as f32;
            let k = ((p.gliding - 20) as f32 / 20.0).min(1.0);
            let v = (fast / 4.0).clamp(0.0, 1.0) * k;
            if v > 0.01 {
                self.sounds.hold(1, SND_PLAYER, "item.elytra.flying", None, v, 1.0 + (v - 0.8).max(0.0));
            }
        }
        self.sounds.end_loops();
    }

    /// 玩家这一刻移动后：脚步声（Entity.move → walkingStepSound / playStepSound）。
    pub fn after_move(&mut self, w: &impl Blocks, p: &Player, moved: DVec3) {
        let sounds = &mut self.sounds;
        for h in self.steps.after_move(w, p, moved, || sounds.rand()) {
            self.sounds.play(SND_PLAYER, h.sound, Some(p.pos.as_vec3()), h.volume, h.pitch);
        }
    }

    /// 捡走一个球的声音和三刻的飞行动画，两种连接都按收到的包来。
    pub fn picked_orbs(&mut self, takes: &mut Vec<(sim::orb::Orb, u32)>) {
        self.orb_copies.retain_mut(|c| {
            c.life += 1;
            c.life < 3
        });
        for (orb, by) in takes.drain(..) {
            let (a, b) = (self.sounds.rand(), self.sounds.rand());
            self.sounds.play(SND_PLAYER, "entity.experience_orb.pickup", Some(orb.pos.as_vec3()), 0.1, (a - b) * 0.35 + 0.9);
            self.orb_copies.push(OrbCopy { by, orb, life: 0 });
        }
    }

    pub fn picked(&mut self, list: Vec<glam::DVec3>) {
        for pos in list {
            let (a, b) = (self.sounds.rand(), self.sounds.rand());
            self.sounds.play(SND_PLAYER, "entity.item.pickup", Some(pos.as_vec3()), 0.2, (a - b) * 1.4 + 2.0);
        }
    }
}
