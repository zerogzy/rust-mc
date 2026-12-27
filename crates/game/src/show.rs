//! 一刻里世界发生的事：先在这里结算（扣血、击退、生成掉落物），给出一份只有表现的事件表 [`Show`]，
//! 声音和粒子由本地一侧照表放（`fx::Fx::show`）。字段名照 26.3 的包（openspec 变更 authority-split D5）。

use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::level::{Event as Lv, View};
use sim::particle::ParticleCmd;
use sim::player::GameMode;
use sim::vitals::Cause;
use world::BlockId;
use world::blocks::reg;

use crate::Game;

/// 声音归哪一类（SoundSource）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Weather,
    Blocks,
    Neutral,
    Players,
    /// `playsound` 写明的（`Level::SOUND_SOURCES` 里第几个）。
    Of(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Particle {
    Named(&'static str),
    /// 物品的碎渣（ItemParticleOption）。
    Item(BlockId),
}

/// LevelEvent.PARTICLES_DESTROY_BLOCK。
pub const DESTROY_BLOCK: u32 = 2001;
/// LevelEvent.PARTICLES_SPELL_POTION_SPLASH。
pub const POTION_SPLASH: u32 = 2002;
/// LevelEvent.PARTICLES_DESTROY_PROGRESS：挖掘中的碎屑。
pub const DESTROY_PROGRESS: u32 = 2019;
/// LevelEvent.PARTICLES_AND_SOUND_DESTROY_PROGRESS：加上敲击声。
pub const DESTROY_PROGRESS_SOUND: u32 = 2020;
/// 上面两种的 data：面的次序，同 `Direction.values()`。
pub const FACES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

#[derive(Clone, Debug)]
pub enum Show {
    /// ClientboundLevelEventPacket。[`DESTROY_BLOCK`] 的 data 是方块，[`POTION_SPLASH`] 的是物品，[`DESTROY_PROGRESS`] 的是 [`FACES`] 里第几个。
    LevelEvent { event: u32, pos: DVec3, data: BlockId },
    /// ClientboundSoundPacket。spread：放的时候音高再随机加减多少。
    Sound { sound: String, source: Source, pos: DVec3, volume: f32, pitch: f32, spread: f32 },
    /// ClientboundStopSoundPacket：停掉这一类的、这个名字的；没写的不限。
    StopSound { source: Option<u8>, sound: Option<String> },
    /// ClientboundLevelParticlesPacket。dist = 往各个方向散开多大。
    LevelParticles { particle: Particle, pos: DVec3, dist: DVec3, count: u32 },
    /// 命令和效果放的粒子（也是 ClientboundLevelParticlesPacket），参数原样带着。
    Particles(ParticleCmd),
    /// ClientboundExplodePacket。volume = 4 的才出烟。
    Explode { center: DVec3, radius: f32, volume: f32 },
    /// 箱子、潜影盒的盖子（以后并成 ClientboundBlockEventPacket，下面的钟也是）。
    Lid { pos: IVec3, open: bool },
    Ring { pos: IVec3, dir: usize },
    /// 地震勘测仪的一圈烟。
    Survey { pos: IVec3 },
    /// 树砸到地上的碎屑。
    Crash { wood: Vec<(DVec3, BlockId)>, leaves: Vec<(DVec3, BlockId)> },
    /// 烟花火箭屁股后面的火花。
    Trail { pos: DVec3, vel: DVec3 },
    Firework { pos: DVec3, vel: DVec3, tag: u32 },
    /// 平底锅、烤架上第几个翻面；水龙头开了一下；马桶冲走的东西。
    Flip { pos: IVec3, i: u8 },
    Tap { pos: IVec3 },
    Flushed { pos: DVec3, stack: Stack },
    /// 蹦床：起跳的一大圈（high），落地弹起来的一小圈。
    Bounce { pos: DVec3, high: bool },
    /// 玩家扩展要冒的粒子。
    Ext(sim::player::ext::ExtParticle),
    /// 枪的弹道或激光（openspec 变更 game-mods D3，下面几样也是）：从枪口画到 `at`。
    GunHit { off: bool, muzzle: DVec3, at: DVec3, effects: Vec<&'static str> },
    /// 一次性的特效：血、爆炸。
    Burst { name: &'static str, pos: DVec3, size: f32 },
    /// 火箭屁股后面的一段烟，两头各是（在哪、往哪飞）。画哪一种由本地从 `trails` 里挑。
    Smoke { trails: &'static [String], from: (DVec3, DVec3), to: (DVec3, DVec3) },
    /// 爆炸晃镜头，晃多少由本地按远近算。
    Rumble { pos: DVec3, power: f32 },
    /// 刚打出去一个榴弹、火箭、手雷。
    Launch(crate::guns::shoot::Flying),
}

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + 0.5
}

/// 事件里的下标指着哪个玩家；指着动物的是 None。
fn hit<'a, 'p>(crowd: &'a mut [(Option<usize>, &'p mut sim::player::Player)], body: usize) -> Option<&'a mut sim::player::Player> {
    crowd.iter_mut().find(|c| c.0 == Some(body)).map(|c| &mut *c.1)
}

impl Game {
    /// 结算 `lv.events` 里的事。w = 世界（玩家受伤事件的上下文用）。
    pub fn settle(&mut self, w: &dyn View) -> Vec<Show> {
        let mut out = Vec::new();
        // 事件里的下标小于 `n` 的是玩家：第几个对应谁
        let n = crate::tick::players_in(&self.lv);
        let ids: Vec<u32> = self.lv.bodies.iter().take(n).filter(|b| b.is_player()).map(|b| b.id).collect();
        let me = self.id;
        let index = |id: u32| ids.iter().position(|&i| i == id).or((ids.is_empty() && id == me).then_some(0));
        // 这一刻有人弄炸的：谁、叫什么
        let bomber = |e: &Lv| if let Lv::Explode { by, .. } = e { (*by != 0).then(|| (*by, self.name_of(*by).to_string())) } else { None };
        let bombers: Vec<(u32, String)> = self.lv.events.iter().filter_map(bomber).collect();
        let pvp = self.lv.game_rules.on(sim::gamerules::Rule::PVP);
        let mut crowd: Vec<(Option<usize>, &mut sim::player::Player)> = Vec::new();
        if self.present {
            crowd.push((index(self.id), &mut self.player));
        }
        crowd.extend(self.others.iter_mut().filter(|o| o.present).map(|o| (index(o.id), &mut o.player)));
        let drops = &mut self.drops;
        for e in std::mem::take(&mut self.lv.events) {
            match e {
                Lv::Broke { pos, id } => out.push(Show::LevelEvent { event: DESTROY_BLOCK, pos: center(pos), data: id }),
                Lv::Pop { pos, stack } => drops.pop_resource(pos, stack),
                Lv::Throw { pos, vel, stack } => drops.spawn_item(pos, vel, stack, 10),
                Lv::Scatter { pos, stack } => drops.scatter_from(pos, stack),
                Lv::Sound { pos, name, volume, pitch } => {
                    let source = if name.starts_with("entity.lightning") { Source::Weather } else { Source::Blocks };
                    out.push(Show::Sound { sound: name, source, pos, volume, pitch, spread: 0.0 });
                }
                Lv::Play { pos, name, volume, pitch, source } => out.push(Show::Sound { sound: name, source: Source::Of(source), pos, volume, pitch, spread: 0.0 }),
                Lv::StopSound { source, name } => out.push(Show::StopSound { source, sound: name }),
                Lv::Rouse { .. } => {}
                // 挥手命令（mod-interaction-events D10）：camera 在这之前已经交给 hooks::swing_cmds
                Lv::Swing { .. } => {}
                Lv::Cry { pos, name, volume, pitch } => out.push(Show::Sound { sound: name.into(), source: Source::Neutral, pos, volume, pitch, spread: 0.0 }),
                Lv::Bits { id, pos, count } => out.push(Show::LevelParticles { particle: Particle::Item(id), pos, dist: DVec3::ZERO, count }),
                Lv::Placed { pos, id } => {
                    let b = reg().block(id);
                    out.push(Show::Sound { sound: b.sounds[2].into(), source: Source::Blocks, pos: center(pos), volume: (b.volume + 1.0) / 2.0, pitch: b.pitch * 0.8, spread: 0.0 });
                }
                Lv::Lid { pos, open } => out.push(Show::Lid { pos, open }),
                Lv::Ring { pos, dir } => out.push(Show::Ring { pos, dir }),
                Lv::Puff { kind, pos, spread, count } => out.push(Show::LevelParticles { particle: Particle::Named(kind), pos, dist: spread, count }),
                Lv::Particles(c) => out.push(Show::Particles(c)),
                // SeismicSurveyTileEntity.interact（客户端）：4 格内不是创造就晃（animateHurt 0 / 180，hurtDuration 40、hurtTime 40 + 30×近），烟一圈
                Lv::Survey { pos, dist } => {
                    let alone = crowd.len() == 1;
                    for (_, p) in &mut crowd {
                        // 几个人时各看各的远近（原版是每个客户端自己算）
                        let dist = if alone { dist as f64 } else { p.pos.distance(center(pos)) };
                        if p.mode != GameMode::Creative && dist < 4.0 {
                            let scale = 1.0 - (dist / 3.0).clamp(0.0, 1.0);
                            p.vitals.hurt_dir = if drops.rng.f() < 0.5 { 180.0 } else { 0.0 };
                            p.vitals.hurt_len = 40;
                            p.vitals.hurt_time = 40 + (30.0 * scale) as i32;
                        }
                    }
                    out.push(Show::Survey { pos });
                }
                // levelEvent 2002：碎瓶声、瓶子渣、一大团药水粒子；玩家在 4 格里按远近吃到效果
                Lv::Splash { pos, stack, direct } => {
                    out.push(Show::LevelEvent { event: POTION_SPLASH, pos, data: stack.id });
                    for (i, p) in &mut crowd {
                        let direct = direct.is_some() && *i == direct;
                        let d = p.pos - pos;
                        let near = d.x.abs() <= 4.3 && d.z.abs() <= 4.3 && d.y <= 2.0 && d.y >= -3.8;
                        if direct || near && d.length_squared() < 16.0 {
                            let scale = if direct { 1.0 } else { 1.0 - d.length() / 4.0 };
                            sim::food::kt::splash(p, &stack, scale);
                        }
                    }
                }
                Lv::Push { body, delta, launch } => {
                    if let Some(p) = hit(&mut crowd, body) {
                        p.pos += delta;
                        if let Some(d) = launch {
                            p.delta[d as usize / 2] = if d % 2 == 0 { 1.0 } else { -1.0 };
                        }
                    }
                }
                Lv::Squash { body, damage } => _ = hit(&mut crowd, body).map(|p| p.hurt_in(w, Cause::Anvil, damage)),
                Lv::Explode { pos, power, seen, loud, by } => {
                    let bomber = bombers.iter().find(|b| b.0 == by);
                    out.push(Show::Explode { center: pos, radius: power, volume: loud });
                    // ServerExplosion.hurtEntities：受伤、被炸飞
                    for (i, p) in crowd.iter_mut().filter(|c| c.1.mode != GameMode::Spectator) {
                        let d = (p.pos - pos).length() / (power as f64 * 2.0);
                        let dir = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0) - pos;
                        if d <= 1.0 {
                            let k = (1.0 - d) * i.and_then(|i| seen.get(i)).copied().unwrap_or(0.0) as f64;
                            // 规则 `pvp` 关着时人弄炸的谁都伤不到，连自己（`ServerPlayer.hurtServer`、`canHarmPlayer`）
                            if (pvp || bomber.is_none())
                                && p.hurt_in(w, Cause::Explosion, ((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32)
                                && let (Some((_, name)), Some(key)) = (bomber, p.vitals.dead.as_mut())
                                && *key == "death.attack.explosion"
                            {
                                // `DamageTypes.PLAYER_EXPLOSION`
                                *key = format!("{key}.player:@{name}");
                            }
                            if !p.flying {
                                p.knocked(p.delta + dir.normalize_or_zero() * (k * (1.0 - p.attribute_value(sim::attribute::EXPLOSION_KNOCKBACK_RESISTANCE))));
                            }
                        }
                    }
                }
                // DirectionalMiningExplosion：ClientboundExplodePacket 按威力 5 出声、出烟；伤害、击退照 damageEntities（不看挡没挡住）
                Lv::Mine { pos, intensity } => {
                    out.push(Show::Explode { center: pos, radius: 5.0, volume: 4.0 });
                    for (_, p) in crowd.iter_mut().filter(|c| c.1.mode != GameMode::Spectator) {
                        let mid = p.pos + DVec3::new(0.0, p.bbox().max.y - p.bbox().min.y, 0.0) * 0.5;
                        if let Some((d, push)) = sim::tech::mining::hit(pos, mid, intensity, 0.0) {
                            p.hurt_in(w, Cause::Explosion, d);
                            if !p.flying {
                                p.knocked(p.delta + push);
                            }
                        }
                    }
                }
                Lv::Zap { body } => _ = hit(&mut crowd, body).map(|p| p.zap(w)),
                Lv::Crush { body, damage } => _ = hit(&mut crowd, body).map(|p| p.hurt_in(w, Cause::Anvil, damage)),
                Lv::Crash { wood, leaves } => out.push(Show::Crash { wood, leaves }),
                Lv::Trail { pos, vel } => out.push(Show::Trail { pos, vel }),
                Lv::Firework { pos, vel, tag } => out.push(Show::Firework { pos, vel, tag }),
                Lv::Burst { body, damage } => _ = hit(&mut crowd, body).map(|p| p.hurt_in(w, Cause::Firework, damage)),
                Lv::Slice { body, damage } => _ = hit(&mut crowd, body).map(|p| p.hurt_in(w, Cause::Fan, damage)),
                Lv::Flare { body, damage } => _ = hit(&mut crowd, body).map(|p| p.flare(w, damage)),
                Lv::Harm { body, cause, damage } => _ = hit(&mut crowd, body).map(|p| p.hurt_in(w, cause, damage)),
                Lv::Flip { pos, i } => out.push(Show::Flip { pos, i }),
                Lv::Tap { pos } => out.push(Show::Tap { pos }),
                Lv::Swallow { min, max } => {
                    let gone = drops.list.extract_if(.., |i| i.picked.is_none() && i.pos.cmpge(min).all() && i.pos.cmplt(max).all());
                    out.extend(gone.map(|i| Show::Flushed { pos: i.pos, stack: i.stack }));
                }
                // 动物的那几样在 `Game::hear` 里已经挑走了
                Lv::Hen { .. } | Lv::Chick { .. } | Lv::Note { .. } | Lv::Tip { .. } | Lv::Cmd(_) => {}
            }
        }
        for (_, p) in crowd {
            if let Some(high) = p.sprung.take() {
                let y = p.pos.y.min(p.old_pos.y).floor() + 0.82;
                out.push(Show::Bounce { pos: p.old_pos.with_y(y), high });
            }
            if p.vitals.bubbles {
                let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
                out.push(Show::LevelParticles { particle: Particle::Named("bubble"), pos: eye, dist: DVec3::splat(0.5), count: 8 });
            }
            out.extend(std::mem::take(&mut p.puffs).into_iter().map(|(name, pos, dist, count)| Show::LevelParticles { particle: Particle::Named(name), pos, dist, count }));
            let at = p.pos;
            out.extend(std::mem::take(&mut p.sounds).into_iter().map(|(sound, volume, pitch, spread)| Show::Sound { sound, source: Source::Players, pos: at, volume, pitch, spread }));
            if let Some(e) = &mut p.ext.0 {
                out.extend(e.take_particles().into_iter().map(Show::Ext));
            }
        }
        out
    }
}
