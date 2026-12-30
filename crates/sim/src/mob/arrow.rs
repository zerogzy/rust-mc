// 照抄原版 26.3 net/minecraft/world/entity/projectile/arrow/AbstractArrow.java（tick、stepMoveAndHit、onHitEntity、onHitBlock、
// tickDespawn、startFalling、setBaseDamageFromMob、tryPickup），net/minecraft/world/entity/projectile/Projectile.java 的
// getMovementToShoot、checkLeftOwner、lerpRotation，ProjectileUtil.computeMargin
// 改动：没有穿透、附魔、无重力；打在玩家身上当成一定打得伤，创造模式的才弹开

//! 射出去的箭（openspec 变更 vanilla-extra-mobs，design.md D8）。[`Shot`] 带上 [`Arrow`] 就是箭，飞的那一步两端都算。

use super::{Kind, Land, Mob, Mobs, Shot, is_player, nearest};
use crate::collide::{self, Aabb, Blocks, Ctx};
use crate::level::View;
use crate::vitals::Cause;
use crate::effect::MobEffectInstance;
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// 扎着、落地以后多少刻消失。
const LIFE: u16 = 1200;
const GRAVITY: f64 = 0.05;
/// 扎进去以后抖多少刻，抖完才捡得起来（`shakeTime`）。
const SHAKE: u8 = 7;

/// 谁捡得起来（`AbstractArrow.Pickup`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pickup {
    #[default]
    Disallowed,
    Allowed,
    CreativeOnly,
}

/// 箭比别的多出来的。
#[derive(Clone, Copy, Debug)]
pub struct Arrow {
    /// `baseDamage`
    pub base_damage: f64,
    pub crit: bool,
    /// `inGround`：扎在方块里。
    pub in_ground: bool,
    /// 箭杆朝哪（度，`yRot`、`xRot`；算法和生物的朝向不一样，见 `Projectile.shoot`），`_o` 是上一刻的。
    pub y_rot: f32,
    pub y_rot_o: f32,
    pub x_rot: f32,
    pub x_rot_o: f32,
    pub pickup: Pickup,
    /// 射中了加的效果（`Arrow.addEffect`）。
    pub effect: Option<MobEffectInstance>,
    shake: u8,
    /// 谁射的（生物或者玩家的编号，0 = 没有）。
    owner: u32,
    left_owner: bool,
    /// 扎着的是什么方块（`lastState`）。
    state: BlockId,
    life: u16,
}

impl Arrow {
    fn new(vel: DVec3, base_damage: f64, owner: u32) -> Self {
        let (y, x) = rotation(vel);
        Self { base_damage, crit: false, in_ground: false, y_rot: y, y_rot_o: y, x_rot: x, x_rot_o: x, pickup: Pickup::Disallowed, effect: None, shake: 0, owner, left_owner: false, state: world::AIR, life: 0 }
    }
}

fn rotation(v: DVec3) -> (f32, f32) {
    (v.x.atan2(v.z).to_degrees() as f32, v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32)
}

/// `Projectile.lerpRotation`：返回 (挪到同一圈里的旧角度, 新角度)。
fn lerp_rotation(old: f32, to: f32) -> (f32, f32) {
    let old = to - super::wrap(to - old);
    (old, old + (to - old) * 0.2)
}

/// 这一点在水里（`isInWater`；箭的盒子只有半格，当成一个点）。
pub(crate) fn in_water(w: &impl Blocks, p: DVec3) -> bool {
    let c = p.floor().as_ivec3();
    let get = |q: IVec3| w.block(q.x, q.y, q.z);
    let id = get(c);
    id != world::AIR && reg().state(id).fluid & world::blocks::fluid::WATER != 0 && c.y as f64 + crate::fluid::height(&get, c) as f64 > p.y
}

impl Shot {
    /// 客户端的副本：一支箭，朝向照发来的。
    pub fn arrow_replica(id: u32, pos: DVec3, item: BlockId, y_rot: f32, x_rot: f32) -> Shot {
        let arrow = Arrow { y_rot, y_rot_o: y_rot, x_rot, x_rot_o: x_rot, ..Arrow::new(DVec3::Z, 0.0, 0) };
        Shot { arrow: Some(arrow), ..Shot::replica(id, pos, item) }
    }

    /// 副本和预测用：照发来的扎着没有。
    pub fn stick(&mut self, in_ground: bool) {
        if let Some(a) = &mut self.arrow {
            a.in_ground = in_ground;
        }
    }

    /// 打中东西那一刻的速度：在水里先减过。
    fn impact(&self, w: &impl Blocks) -> DVec3 {
        if in_water(w, self.pos) { self.vel * 0.6 } else { self.vel }
    }

    /// 箭飞一步（[`Shot::fly`]）。返回这一步扎进方块没有。
    pub(super) fn fly_arrow(&mut self, a: &mut Arrow, w: &impl Blocks, border: &crate::border::Bounds) -> bool {
        self.old = self.pos;
        (a.y_rot_o, a.x_rot_o) = (a.y_rot, a.x_rot);
        if a.in_ground {
            return false;
        }
        let (movement, wet) = (self.vel, in_water(w, self.pos));
        if wet {
            self.vel *= 0.6;
        }
        let (y, x) = rotation(movement);
        (a.y_rot_o, a.y_rot) = lerp_rotation(a.y_rot, y);
        (a.x_rot_o, a.x_rot) = lerp_rotation(a.x_rot, x);
        let to = self.pos + movement;
        let wall = collide::raycast_collider(w, self.pos, to);
        let wall = border.clip(self.pos, wall.unwrap_or(to)).or(wall);
        self.pos = wall.unwrap_or(to);
        if wall.is_some() {
            // onHitBlock：退回来一点点
            let back = DVec3::from_array(movement.to_array().map(|x| if x == 0.0 { 0.0 } else { x.signum() })) * 0.05;
            let c = (self.pos + back * 0.1).floor().as_ivec3();
            a.state = w.block(c.x, c.y, c.z);
            self.pos -= back;
            self.vel = DVec3::ZERO;
            (a.in_ground, a.crit, a.shake) = (true, false, SHAKE);
            return true;
        }
        if !wet {
            self.vel *= 0.99;
        }
        self.vel.y -= GRAVITY;
        false
    }
}

/// 谁挨了一箭。
enum Struck {
    Mob(usize),
    Player(u32),
}

impl Mobs {
    /// `Projectile.shoot` 加放进世界：`dir` 朝哪，`pow` 多快，`uncertainty` 偏多少；伤害照 `setBaseDamageFromMob(power)`。
    pub fn shoot_arrow(&mut self, by: &Mob, item: BlockId, from: DVec3, dir: DVec3, pow: f64, uncertainty: f64, power: f64) -> u32 {
        // 一个一个掷：参数里的次序就是原版的次序
        let g = 0.017_227_5 * uncertainty;
        let spread = DVec3::new(self.triangle(0.0, g), self.triangle(0.0, g), self.triangle(0.0, g));
        let vel = (dir.normalize_or_zero() + spread) * pow;
        let base = power * 2.0 + self.triangle(self.world.difficulty.id() as f64 * 0.11, 0.57425);
        self.launch(from, vel, item, by.kind, false);
        let s = self.shots.last_mut().unwrap();
        s.arrow = Some(Arrow::new(vel, base, by.id));
        s.id
    }

    /// 玩家射一支（`shootFromRotation`）：朝着看的方向，加上人自己的速度；基础伤害是箭的 2。返回箭的编号。
    pub fn shoot_arrow_by_player(&mut self, who: u32, p: &crate::player::Player, item: BlockId, pow: f64, uncertainty: f64, crit: bool, pickup: Pickup) -> u32 {
        let g = 0.017_227_5 * uncertainty;
        let spread = DVec3::new(self.triangle(0.0, g), self.triangle(0.0, g), self.triangle(0.0, g));
        let mut own = p.delta;
        if p.on_ground {
            own.y = 0.0;
        }
        let shot = (p.look_vector().as_dvec3().normalize_or_zero() + spread) * pow;
        let from = p.pos + DVec3::Y * (p.eye_height_target() as f64 - 0.1);
        // `kind` 只有怪物射的才看
        self.launch(from, shot + own, item, Kind::Cow, false);
        let s = self.shots.last_mut().unwrap();
        // 朝向在加上人的速度以前就定了
        s.arrow = Some(Arrow { crit, pickup, ..Arrow::new(shot, 2.0, who) });
        s.id
    }

    /// `playerTouch`：玩家碰着的、捡得起来的箭。`take` 把箭放进物品栏，放不下返回 false。返回捡起来的在哪。
    pub fn pick_arrows(&mut self, reach: &Aabb, creative: bool, mut take: impl FnMut(BlockId) -> bool) -> Vec<DVec3> {
        let mut picked = Vec::new();
        self.shots.retain(|s| {
            let Some(a) = s.arrow.filter(|a| a.in_ground && a.shake == 0) else { return true };
            // EntityType.ARROW：半格见方
            let b = Aabb { min: s.pos - DVec3::new(0.25, 0.0, 0.25), max: s.pos + DVec3::new(0.25, 0.5, 0.25) };
            let got = reach.intersects(&b)
                && match a.pickup {
                    Pickup::Disallowed => false,
                    Pickup::Allowed => take(s.item),
                    Pickup::CreativeOnly => creative,
                };
            if got {
                picked.push(s.pos);
            }
            !got
        });
        picked
    }

    /// 一支箭走一刻；返回 true = 没了。
    pub(super) fn tick_arrow(&mut self, w: &Land<impl View>, s: &mut Shot) -> bool {
        let Some(mut a) = s.arrow else { return true };
        a.shake = a.shake.saturating_sub(1);
        if a.in_ground {
            s.old = s.pos;
            let c = s.pos.floor().as_ivec3();
            let around = Aabb { min: s.pos, max: s.pos }.inflate(DVec3::splat(0.06));
            if a.state != w.0.block(c) && collide::no_collision(w, &around, Ctx::default()) {
                // startFalling
                (a.in_ground, a.life) = (false, 0);
            } else {
                a.life += 1;
                // 扎着够久，药效没了
                if a.life >= 600 {
                    a.effect = None;
                }
            }
            s.arrow = Some(a);
            return a.life >= LIFE;
        }
        let vel = s.impact(w);
        let hit_wall = s.fly_arrow(&mut a, w, &self.border);
        if !a.left_owner {
            let owner = if is_player(a.owner) { self.player(a.owner).map(|p| p.bbox) } else { self.get(a.owner).filter(|m| m.alive()).map(Mob::bbox) };
            let owner = owner.map(|b| b.inflate(DVec3::ONE));
            a.left_owner = owner.is_none_or(|b| !b.intersects_segment(s.old, s.pos));
        }
        if let Some((at, struck)) = self.arrow_target(s, &a) {
            let mut damage = (vel.length() * a.base_damage).max(0.0).ceil();
            if a.crit {
                damage += self.n(damage as u32 / 2 + 2) as f64;
            }
            let shot_by_player = is_player(a.owner);
            let cause = if shot_by_player { Cause::PlayerArrow } else { Cause::Arrow(s.kind) };
            let hurt = match struck {
                Struck::Mob(j) => {
                    let by = if shot_by_player || self.get(a.owner).is_some_and(Mob::alive) { a.owner } else { 0 };
                    let from = self.list[j].pos - vel;
                    let hurt = self.hurt_from(w.0, j, damage as f32, cause, by, Some(from), 0.4);
                    if let Some(e) = a.effect.filter(|_| hurt) {
                        self.give_effect(w.0, self.list[j].id, e);
                    }
                    hurt
                }
                Struck::Player(who) => {
                    let p = self.player(who).copied();
                    // 玩家打玩家不看难度，看 `pvp`
                    let hurt = p.is_some_and(|p| if shot_by_player { p.prey && self.world.pvp } else { self.can_hit(&p) });
                    if let Some(p) = p.filter(|_| hurt) {
                        if shot_by_player {
                            self.out.duel.push((damage as f32, p.pos - vel, who, a.owner));
                        } else {
                            self.out.shot_effects.extend(a.effect.map(|e| (self.out.shot.len(), e)));
                            self.out.shot.push((cause, damage as f32, p.pos - vel, who));
                            self.quarrel(who, a.owner);
                        }
                    }
                    hurt
                }
            };
            if hurt {
                self.arrow_sound(at);
                return true;
            }
            // 打不伤的弹开（`ProjectileDeflection.REVERSE`，再乘 0.2）
            a.in_ground = false;
            (s.pos, s.vel) = (at, vel * -0.1);
            if s.vel.length_squared() < 1.0e-7 {
                if a.pickup == Pickup::Allowed
                    && let Some(stack) = crate::item::Stack::new(s.item, 1).with(1)
                {
                    self.out.events.push(crate::level::Event::Throw { pos: s.pos + DVec3::Y * 0.1, vel: DVec3::new(0.0, 0.2, 0.0), stack });
                }
                return true;
            }
            s.vel = s.vel * 0.99 - DVec3::Y * GRAVITY;
        } else if hit_wall {
            self.arrow_sound(s.pos);
        }
        s.arrow = Some(a);
        s.pos.y < w.height().void()
    }

    fn arrow_sound(&mut self, at: DVec3) {
        let pitch = 1.2 / (self.f() * 0.2 + 0.9);
        self.out.cry(at, "entity.arrow.hit", 1.0, pitch);
    }

    /// 这一步路上最先碰着的活物，和碰在哪（`findHitEntities`）。
    fn arrow_target(&self, s: &Shot, a: &Arrow) -> Option<(DVec3, Struck)> {
        // computeMargin
        let margin = DVec3::splat(((s.age as f64 - 2.0) / 20.0).clamp(0.0, 0.3));
        let hits = |b: Aabb| b.inflate(margin).ray(s.old, s.pos);
        let mut best: Option<(f64, Struck)> = None;
        let mut take = |k: f64, what: Struck| {
            if best.as_ref().is_none_or(|b| k < b.0) {
                best = Some((k, what));
            }
        };
        self.grid.near(s.old, s.pos.distance(s.old) + 4.0, |j| {
            if let Some(m) = self.list.get(j).filter(|m| m.alive() && (a.left_owner || m.id != a.owner))
                && let Some(k) = hits(m.bbox())
            {
                take(k, Struck::Mob(j));
            }
        });
        if let Some((k, who)) = nearest(&self.players, s.old, |p| p.seen && (a.left_owner || p.who != a.owner) && hits(p.bbox).is_some()).and_then(|p| Some((hits(p.bbox)?, p.who))) {
            take(k, Struck::Player(who));
        }
        best.map(|(k, what)| (s.old.lerp(s.pos, k), what))
    }
}
