//! 每个游戏刻里交互事件的后果：声音、粒子、掉落物、脚步声（原版交互参考 第 4、5 章）。

use glam::{DVec3, IVec3, Vec3};
use sim::player::{GameMode, Player};
use sim::collide::Blocks;
use sim::vitals::Cause;
use world::{AIR, BlockId};
use world::blocks::reg;

use crate::entities::World;
use crate::interact::Event;
use sim::level::{Event as Lv, Level};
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

    /// 世界里自己发生的事：声音、粒子、掉落物、推人。w = 世界（玩家受伤事件的上下文用）。
    pub fn level(&mut self, lv: &mut Level, p: &mut Player, drops: &mut crate::game::Drops, w: &dyn sim::level::View) {
        for e in std::mem::take(&mut lv.events) {
            match e {
                Lv::Broke { pos, id } => {
                    // levelEvent 2001：破坏声 (volume+1)/2、pitch×0.8，然后碎屑
                    self.block_sound(SND_BLOCK, id, 0, center(pos), |v| (v + 1.0) / 2.0, 0.8);
                    self.world.destroy_particles(pos, id);
                }
                Lv::Pop { pos, stack } => drops.pop_resource(pos, stack),
                Lv::Throw { pos, vel, stack } => drops.spawn_item(pos, vel, stack, 10),
                Lv::Scatter { pos, stack } => drops.scatter_from(pos, stack),
                Lv::Sound { pos, name, volume, pitch } => self.sounds.play(if name.starts_with("entity.lightning") { SND_WEATHER } else { SND_BLOCK }, &name, Some(pos.as_vec3()), volume, pitch),
                Lv::Rouse { .. } => {}
                // 挥手命令（mod-interaction-events D10）：camera 在这之前已经交给 hooks::swing_cmds
                Lv::Swing { .. } => {}
                Lv::Cry { pos, name, volume, pitch } => self.sounds.play(SND_NEUTRAL, name, Some(pos.as_vec3()), volume, pitch),
                Lv::Bits { id, pos, count } => self.world.bits(pos, id, count),
                Lv::Placed { pos, id } => self.block_sound(SND_BLOCK, id, 2, center(pos), |v| (v + 1.0) / 2.0, 0.8),
                Lv::Lid { pos, open } => self.lids.open(pos, open),
                Lv::Ring { pos, dir } => self.lids.ring(pos, dir),
                Lv::Puff { kind, pos, spread, count } => self.world.puff(kind, pos, spread, count),
                Lv::Particles(c) => self.world.fx.put(&c, p.pos + DVec3::Y * p.eye_height_target() as f64),
                // SeismicSurveyTileEntity.interact（客户端）：4 格内不是创造就晃（animateHurt 0 / 180，hurtDuration 40、hurtTime 40 + 30×近），烟一圈
                Lv::Survey { pos, dist } => {
                    if p.mode != sim::player::GameMode::Creative && dist < 4.0 {
                        let scale = 1.0 - (dist as f64 / 3.0).clamp(0.0, 1.0);
                        p.vitals.hurt_dir = if self.sounds.rand() < 0.5 { 180.0 } else { 0.0 };
                        p.vitals.hurt_len = 40;
                        p.vitals.hurt_time = 40 + (30.0 * scale) as i32;
                    }
                    let c = pos.as_dvec3() + DVec3::new(0.5, 0.25, 0.5);
                    let mut a = 0.0f64;
                    while a < 360.0 {
                        let (xa, za) = (a.to_radians().sin() * 0.75, a.to_radians().cos() * 0.75);
                        let large = self.sounds.rand() >= 0.5;
                        self.world.smoke_at(large, c + DVec3::new(xa, 0.0, za), DVec3::new(0.05 * xa, 0.0, 0.05 * za));
                        a += 11.25;
                    }
                }
                // levelEvent 2002：碎瓶声、瓶子渣、一大团药水粒子；玩家在 4 格里按远近吃到效果
                Lv::Splash { pos, stack, direct } => {
                    let pitch = self.sounds.rand() * 0.1 + 0.9;
                    self.sounds.play(SND_NEUTRAL, "entity.splash_potion.break", Some(pos.as_vec3()), 1.0, pitch);
                    self.world.bits(pos, stack.id, 8);
                    self.world.puff("effect", pos, DVec3::splat(0.5), 100);
                    let d = p.pos - pos;
                    let near = d.x.abs() <= 4.3 && d.z.abs() <= 4.3 && d.y <= 2.0 && d.y >= -3.8;
                    if direct || near && d.length_squared() < 16.0 {
                        let scale = if direct { 1.0 } else { 1.0 - d.length() / 4.0 };
                        sim::food::kt::splash(p, &stack, scale);
                    }
                }
                Lv::Push { body: 0, delta, launch } => {
                    p.pos += delta;
                    if let Some(d) = launch {
                        p.delta[d as usize / 2] = if d % 2 == 0 { 1.0 } else { -1.0 };
                    }
                }
                Lv::Squash { damage } => {
                    p.hurt_in(w, Cause::Anvil, damage);
                }
                Lv::Explode { pos, power, seen, loud } => {
                    let (a, b) = (self.sounds.rand(), self.sounds.rand());
                    self.sounds.play(SND_BLOCK, "entity.generic.explode", Some(pos.as_vec3()), loud, (1.0 + (a - b) * 0.2) * 0.7);
                    if loud == 4.0 {
                        self.world.puff("blast", pos, DVec3::splat(power as f64 * 0.5), 24);
                    }
                    // ServerExplosion.hurtEntities：受伤、被炸飞
                    if p.mode != GameMode::Spectator {
                        let d = (p.pos - pos).length() / (power as f64 * 2.0);
                        let dir = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0) - pos;
                        if d <= 1.0 {
                            let k = (1.0 - d) * seen as f64;
                            p.hurt_in(w, Cause::Explosion, ((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32);
                            if !p.flying {
                                p.delta += dir.normalize_or_zero() * k;
                            }
                        }
                    }
                }
                // DirectionalMiningExplosion：ClientboundExplodePacket 按威力 5 出声、出烟；伤害、击退照 damageEntities（不看挡没挡住）
                Lv::Mine { pos, intensity } => {
                    let (a, b) = (self.sounds.rand(), self.sounds.rand());
                    self.sounds.play(SND_BLOCK, "entity.generic.explode", Some(pos.as_vec3()), 4.0, (1.0 + (a - b) * 0.2) * 0.7);
                    self.world.puff("blast", pos, DVec3::splat(2.5), 24);
                    if p.mode != GameMode::Spectator {
                        let mid = p.pos + DVec3::new(0.0, p.bbox().max.y - p.bbox().min.y, 0.0) * 0.5;
                        if let Some((d, push)) = sim::tech::mining::hit(pos, mid, intensity, 0.0) {
                            p.hurt_in(w, Cause::Explosion, d);
                            if !p.flying {
                                p.delta += push;
                            }
                        }
                    }
                }
                Lv::Zap { body: 0 } => p.zap(w),
                Lv::Crush { body: 0, damage } => {
                    p.hurt_in(w, Cause::Anvil, damage);
                }
                Lv::Crash { wood, leaves } => self.world.crash(&wood, &leaves),
                Lv::Trail { pos, vel } => {
                    let (a, b) = (self.sounds.rand(), self.sounds.rand());
                    self.world.spark(crate::entities::Kind::Star, pos, vel + DVec3::new(a as f64 - 0.5, 0.0, b as f64 - 0.5) * 0.15, [1.0; 3]);
                }
                Lv::Firework { pos, vel, tag } => self.world.shows.push(crate::fireworks::Show::new(pos, vel, tag)),
                Lv::Burst { body: 0, damage } => {
                    p.hurt_in(w, Cause::Firework, damage);
                }
                Lv::Slice { body: 0, damage } => {
                    p.hurt_in(w, Cause::Fan, damage);
                }
                Lv::Flare { body: 0, damage } => p.flare(w, damage),
                Lv::Harm { body: 0, cause, damage } => _ = p.hurt_in(w, cause, damage),
                Lv::Flip { pos, i } => self.home.flip(pos, i),
                Lv::Tap { pos } => self.home.tap(pos),
                Lv::Swallow { min, max } => {
                    let gone = drops.list.extract_if(.., |i| i.picked.is_none() && i.pos.cmpge(min).all() && i.pos.cmplt(max).all());
                    self.home.flushed.extend(gone.map(|i| crate::home::Flushed { pos: i.pos, stack: i.stack, age: 0 }));
                }
                // 动物的那几样在 Controller::hear 里已经挑走了
                Lv::Hen { .. } | Lv::Chick { .. } | Lv::Note { .. } | Lv::Tip { .. } | Lv::Push { .. } | Lv::Zap { .. } | Lv::Crush { .. } | Lv::Burst { .. } | Lv::Slice { .. } | Lv::Flare { .. } | Lv::Harm { .. } | Lv::Cmd(_) => {}
            }
        }
        if let Some(high) = p.sprung.take() {
            // 蹦床：起跳的一大圈，落地弹起来的一小圈
            let y = p.pos.y.min(p.old_pos.y).floor() + 0.82;
            self.world.spark(crate::entities::Kind::Bounce(high), p.old_pos.with_y(y), DVec3::ZERO, [1.0; 3]);
        }
        let mut shows = std::mem::take(&mut self.world.shows);
        shows.retain_mut(|s| s.tick(&mut self.world, &mut self.sounds, p.pos));
        self.world.shows = shows;
        for at in std::mem::take(&mut self.world.honey) {
            let v = 0.3 + self.sounds.rand() * 0.7;
            self.sounds.play(SND_BLOCK, "block.beehive.drip", Some(at.as_vec3()), v, 1.0);
        }
        if p.vitals.bubbles {
            let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
            self.world.puff("bubble", eye, DVec3::splat(0.5), 8);
        }
        for (name, at, spread, n) in std::mem::take(&mut p.puffs) {
            self.world.puff(name, at, spread, n);
        }
        for (name, volume, pitch, spread) in std::mem::take(&mut p.sounds) {
            let (a, b) = (self.sounds.rand(), self.sounds.rand());
            self.sounds.play(SND_PLAYER, &name, Some(p.pos.as_vec3()), volume, pitch + (a - b) * spread);
        }
        // 跑酷动作的粒子
        for f in std::mem::take(&mut p.pk.fx) {
            use sim::player::parkour::Fx as P;
            match f {
                P::Dust { pos, v, id, .. } => self.world.dust(pos, v, id),
                P::EndRod { pos, v } => self.world.spark(crate::entities::Kind::EndRod, pos, v, [1.0; 3]),
                P::Destroy(at, id) => self.world.destroy_particles(at, id),
            }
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
