//! 每个游戏刻里的表现：声音、粒子、脚步声。世界的事先由 `Game::settle` 结算，这里只看它给的事件表（原版交互参考 第 4、5 章）。

use glam::{DVec3, IVec3, Vec3};
use sim::player::{GameMode, Player};
use sim::collide::Blocks;
use world::{AIR, BlockId};
use world::blocks::reg;

use crate::entities::{Kind, World};
use crate::game::show::{DESTROY_BLOCK, POTION_SPLASH};
use crate::game::{Particle, Show, Source};
use crate::interact::Event;
use crate::options::{SND_BLOCK, SND_NEUTRAL, SND_PLAYER, SND_WEATHER};
use crate::sound::Sounds;

pub struct Fx {
    pub world: World,
    pub sounds: Sounds,
    pub lids: crate::lids::Lids,
    pub home: crate::home::Rig,
    /// 沉浸工程电线的形状缓存。
    pub iewire: crate::iewire::Cache,
    /// 电脑放的 mp3 和扬声器的流。
    pub cc_audio: crate::cc_audio::CcAudio,
    /// Entity.moveDist / nextStep（脚步声）。
    move_dist: f32,
    next_step: f32,
}

fn center(p: IVec3) -> Vec3 {
    p.as_vec3() + Vec3::splat(0.5)
}

impl Fx {
    pub fn new(sounds: Sounds) -> Self {
        Self { world: World::new(), sounds, lids: Default::default(), home: Default::default(), iewire: Default::default(), cc_audio: Default::default(), move_dist: 0.0, next_step: 1.0 }
    }

    /// 换世界：清掉实体和没放完的音效。
    pub fn reset(&mut self) {
        self.world = World::new();
        self.lids = Default::default();
        self.home = Default::default();
        (self.move_dist, self.next_step) = (0.0, 1.0);
        self.cc_audio.reset(&self.sounds);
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
            &Event::Hit { pos, id, face, destroy_ticks } => {
                // 每刻一个裂纹粒子；开始挖时（u32::MAX）和之后每 4 刻一声敲击 (volume+1)/8、pitch×0.5
                self.world.crack_particle(pos, face, id);
                if destroy_ticks == u32::MAX || (destroy_ticks + 1) % 4 == 0 {
                    self.block_sound(SND_BLOCK, id, 3, center(pos), |v| (v + 1.0) / 8.0, 0.5);
                }
            }
            Event::Sound(name) => {
                let pitch = 0.8 + self.sounds.rand() * 0.4;
                self.sounds.play(SND_PLAYER, name, None, 0.8, pitch);
            }
            _ => {}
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
                // 碎瓶声、瓶子渣、一大团药水粒子
                Show::LevelEvent { event: POTION_SPLASH, pos, data: id } => {
                    let pitch = self.sounds.rand() * 0.1 + 0.9;
                    self.sounds.play(SND_NEUTRAL, "entity.splash_potion.break", Some(pos.as_vec3()), 1.0, pitch);
                    self.world.bits(pos, id, 8);
                    self.world.puff("effect", pos, DVec3::splat(0.5), 100);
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
                // 枪的在 `Guns::show` 里放
                Show::GunHit { .. } | Show::Burst { .. } | Show::Smoke { .. } | Show::Rumble { .. } | Show::Launch(_) => {}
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
                Show::Firework { pos, vel, tag } => self.world.shows.push(crate::fireworks::Show::new(pos, vel, tag)),
                Show::Flip { pos, i } => self.home.flip(pos, i),
                Show::Tap { pos } => self.home.tap(pos),
                Show::Flushed { pos, stack } => self.home.flushed.push(crate::home::Flushed { pos, stack, age: 0 }),
                Show::Bounce { pos, high } => self.world.spark(Kind::Bounce(high), pos, DVec3::ZERO, [1.0; 3]),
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
        if p.mode == GameMode::Spectator {
            return;
        }
        let climbing = p.on_climbable(w);
        let d = if climbing { moved.length() } else { moved.with_y(0.0).length() };
        self.move_dist += d as f32 * 0.6;
        if p.wet() && !p.flying && self.move_dist > self.next_step {
            // Entity.waterSwimSound
            self.next_step = self.move_dist.floor() + 1.0;
            let v = p.delta;
            let v = ((v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() * 0.35).min(1.0) as f32;
            let (a, b) = (self.sounds.rand(), self.sounds.rand());
            self.sounds.play(SND_PLAYER, "entity.player.swim", Some(p.pos.as_vec3()), v, 1.0 + (a - b) * 0.4);
            return;
        }
        if self.move_dist <= self.next_step || !(p.on_ground || climbing) || p.flying || p.crouching {
            return;
        }
        let q = p.on_pos(w, 0.2);
        let id = w.block(q.x, q.y, q.z);
        if id == AIR {
            return;
        }
        self.next_step = self.move_dist.floor() + 1.0;
        // 踩在地毯、雪上：听上面那层的
        let r = reg();
        let above = w.block(q.x, q.y + 1, q.z);
        let at = p.pos.as_vec3();
        if r.tag(above, "inside_step_sound_blocks") {
            self.block_sound(SND_PLAYER, above, 1, at, |v| v * 0.15, 1.0);
        } else if r.tag(above, "combination_step_sound_blocks") {
            self.block_sound(SND_PLAYER, above, 1, at, |v| v * 0.15, 1.0);
            self.block_sound(SND_PLAYER, id, 1, at, |v| v * 0.05, 0.8);
        } else {
            self.block_sound(SND_PLAYER, id, 1, at, |v| v * 0.15, 1.0);
        }
    }

    pub fn picked(&mut self, list: Vec<glam::DVec3>) {
        for pos in list {
            let (a, b) = (self.sounds.rand(), self.sounds.rand());
            self.sounds.play(SND_PLAYER, "entity.item.pickup", Some(pos.as_vec3()), 0.2, (a - b) * 1.4 + 2.0);
        }
    }
}
