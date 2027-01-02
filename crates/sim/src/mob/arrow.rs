// 照抄原版 26.3 net/minecraft/world/entity/projectile/arrow/AbstractArrow.java（tick、stepMoveAndHit、onHitEntity、onHitBlock、
// tickDespawn、startFalling、setBaseDamageFromMob、tryPickup），net/minecraft/world/entity/projectile/Projectile.java 的
// getMovementToShoot、checkLeftOwner、lerpRotation，ProjectileUtil.computeMargin；带药水的照 arrow/Arrow.java
// 改动：没有穿透、无重力；打没打伤玩家要等算伤害的那边说了，才弹开或者出声（[`Rebound`]）

//! 射出去的箭（openspec 变更 vanilla-extra-mobs，design.md D8）。[`Shot`] 带上 [`Arrow`] 就是箭，飞的那一步两端都算。

use super::{Kind, types, Land, Mob, Mobs, Shot, is_player, nearest};
use crate::collide::{self, Aabb, Blocks, Ctx};
use crate::level::{Event, Kind as LevelKind, View, kind};
use crate::enchantment::{Being, Target, Value};
use crate::enchantment_helper::{self, After, Held, Owner, Source};
use crate::damage_type::{self, By};
use crate::item::Slot;
use crate::vitals::Cause;
use super::monster::EquipmentSlot;
use crate::alchemy::{self, PotionContents};
use crate::effect::MobEffectInstance;
use crate::item::Stack;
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
#[derive(Clone, Debug)]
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
    /// 射出去的是哪一支（`pickupItemStack`）：捡起来是它，药水也写在它上面。
    pub stack: Stack,
    /// 药水的颜色（`ID_EFFECT_COLOR`，[`PotionContents::argb`]），没有药水是 −1。跟着 [`Self::set_stack`] 变；客户端的副本照发来的。
    pub color: i32,
    /// 扎着几刻了（`inGroundTime`），冒粒子、抖动用；只有客户端的副本数它。
    pub ground: u16,
    /// 射它的弓那时的样子（`firedFromWeapon`）：力量、冲击看它，之后手里换了什么不管。
    pub weapon: Slot,
    /// 还着火几刻。
    pub fire: i16,
    /// 刚扎进去还要抖几刻（`shakeTime`）；客户端的副本自己数。
    pub shake: u8,
    /// 谁射的（生物或者玩家的编号，0 = 没有）。
    pub owner: u32,
    left_owner: bool,
    /// 扎着的是什么方块（`lastState`）。
    state: BlockId,
    life: u16,
}

impl Arrow {
    fn new(vel: DVec3, base_damage: f64, owner: u32, item: BlockId) -> Self {
        let (y, x) = rotation(vel);
        let mut a = Self::plain((y, x), base_damage, owner, Stack::new(item, 1));
        a.set_stack(a.stack.clone());
        a
    }

    /// `Arrow.setPickupItemStack`
    pub fn set_stack(&mut self, stack: Stack) {
        self.stack = Stack { count: 1, ..stack };
        self.color = self.potion().map_or(-1, |c| c.argb() as i32);
    }

    /// 带的药水；`PotionContents.EMPTY` 算没有。
    fn potion(&self) -> Option<&PotionContents> {
        PotionContents::of(&self.stack).filter(|c| **c != PotionContents::default())
    }

    /// `Arrow.addEffect`：在这一支上另加一个效果。
    pub fn add_effect(&mut self, effect: MobEffectInstance) {
        let (mut s, mut c) = (self.stack.clone(), PotionContents::of(&self.stack).cloned().unwrap_or_default());
        c.custom_effects.push(effect);
        c.put(&mut s);
        self.set_stack(s);
    }

    /// 射伤了要给的效果（`Arrow.doPostHurtEffects`），时长打过折。瞬时的也是加上去，下一次走效果时才作用。
    pub fn effects(stack: &Stack) -> impl Iterator<Item = MobEffectInstance> + use<'_> {
        let scale = alchemy::duration_scale(stack);
        PotionContents::of(stack).into_iter().flat_map(move |c| c.scaled_effects(scale))
    }

    fn plain((y, x): (f32, f32), base_damage: f64, owner: u32, stack: Stack) -> Self {
        Self { base_damage, crit: false, in_ground: false, y_rot: y, y_rot_o: y, x_rot: x, x_rot_o: x, pickup: Pickup::Disallowed, stack, color: -1, ground: 0, weapon: None, fire: 0, shake: 0, owner, left_owner: false, state: world::AIR, life: 0 }
    }
}

/// 射中玩家的箭，没打伤他时弹回去的样子。
#[derive(Clone, Debug)]
pub struct Rebound(Shot);

impl Rebound {
    /// 碰着他的地方。
    pub fn at(&self) -> DVec3 {
        self.0.pos
    }
}

/// 射中玩家的那支箭，结算时要看的。
#[derive(Clone, Debug)]
pub struct Dart {
    pub weapon: Slot,
    /// 谁射的。
    pub owner: u32,
    pub vel: DVec3,
    pub on_fire: bool,
    /// 是哪一支（[`Arrow::effects`]）。
    pub stack: Stack,
}

impl Dart {
    /// 射中时把人点着几刻（`igniteForSeconds(5)`）。
    pub const BURN: i32 = 100;

    /// `AbstractArrow.doKnockback`：冲击加的速度，`left` 是击退抗性剩下的。
    pub fn push(vel: DVec3, power: f64, left: f64) -> DVec3 {
        let d = vel.with_y(0.0).normalize_or_zero() * power * 0.6 * left.max(0.0);
        if power > 0.0 && d != DVec3::ZERO { d.with_y(0.1) } else { DVec3::ZERO }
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
    /// 打不伤的弹开（`ProjectileDeflection.REVERSE`，再乘 0.2），走完这一刻剩下的。Some = 弹不动了，没了；里面是掉出来的箭。
    /// `r` = 0..1 的随机数，箭身转 170～190 度。
    fn deflect(&mut self, a: &mut Arrow, r: f32) -> Option<Option<Event>> {
        self.vel *= -0.1;
        (a.y_rot, a.y_rot_o) = (a.y_rot + 170.0 + r * 20.0, a.y_rot_o + 170.0 + r * 20.0);
        if self.vel.length_squared() < 1.0e-7 {
            let drop = Event::Throw { pos: self.pos + DVec3::Y * 0.1, vel: DVec3::new(0.0, 0.2, 0.0), stack: a.stack.clone() };
            return Some((a.pickup == Pickup::Allowed).then_some(drop));
        }
        self.vel = self.vel * 0.99 - DVec3::Y * GRAVITY;
        None
    }

    /// 客户端的副本：一支箭，朝向照发来的。
    pub fn arrow_replica(id: u32, pos: DVec3, item: BlockId, y_rot: f32, x_rot: f32) -> Shot {
        let arrow = Arrow { y_rot, y_rot_o: y_rot, x_rot, x_rot_o: x_rot, ..Arrow::new(DVec3::Z, 0.0, 0, item) };
        Shot { arrow: Some(arrow), ..Shot::replica(id, pos, item) }
    }

    /// 副本用：照发来的扎着没有。刚扎进去、自己还没算到的开始抖（`onSyncedDataUpdated`）；`fresh` = 第一次见到，扎着的也不抖。
    pub fn land(&mut self, in_ground: bool, fresh: bool) {
        if let Some(a) = self.arrow.as_mut().filter(|a| in_ground && !a.in_ground && !fresh && a.shake == 0) {
            a.shake = SHAKE;
        }
        self.stick(in_ground);
    }

    /// 副本用：不自己飞的（单人的房主），朝向（偏航、俯仰）和扎着没有照发来的。`ticked` = 走完了一刻。
    pub fn follow(&mut self, [y, x]: [f32; 2], in_ground: bool, fresh: bool, ticked: bool) {
        self.land(in_ground, fresh);
        let Some(a) = &mut self.arrow else { return };
        if ticked {
            (a.y_rot_o, a.x_rot_o) = (a.y_rot, a.x_rot);
        }
        (a.y_rot, a.x_rot) = (y, x);
        if fresh {
            (a.y_rot_o, a.x_rot_o) = (y, x);
        }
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
        s.arrow = Some(Arrow::new(vel, base, by.id, item));
        let id = s.id;
        self.fired_from(id, by.item_by_slot(EquipmentSlot::MainHand));
        id
    }

    /// 这支箭是拿 `weapon` 射的（`AbstractArrow` 的构造函数、`EnchantmentHelper.onProjectileSpawned`）。
    pub fn fired_from(&mut self, id: u32, weapon: Slot) {
        let held = self.bow(weapon.clone());
        let fire = enchantment_helper::projectile_spawned(&held, &mut || self.f());
        if let Some(a) = self.shots.iter_mut().rev().find(|s| s.id == id).and_then(|s| s.arrow.as_mut()) {
            (a.weapon, a.fire) = (weapon, fire.min(i16::MAX as i32) as i16);
        }
    }

    fn bow(&self, weapon: Slot) -> Vec<Held> {
        weapon.map_or_else(Vec::new, |s| enchantment_helper::on_item(&s, &self.enchantments, EquipmentSlot::MainHand))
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
        s.arrow = Some(Arrow { crit, pickup, ..Arrow::new(shot, 2.0, who, item) });
        s.id
    }

    /// 发射器射一支（`ArrowItem.asProjectile`）：没有射的人，谁都捡得起来。
    pub(crate) fn dispense_arrow(&mut self, from: DVec3, vel: DVec3, stack: Stack) {
        self.launch(from, vel, stack.id, Kind::Cow, false);
        let mut a = Arrow { pickup: Pickup::Allowed, ..Arrow::new(vel, 2.0, 0, stack.id) };
        a.set_stack(stack);
        self.shots.last_mut().unwrap().arrow = Some(a);
    }

    /// 刚射出去的 `id` 是 `stack` 里的一支（`setPickupItemStack`）。
    pub fn set_pickup_item(&mut self, id: u32, stack: Stack) {
        if let Some(s) = self.shots.iter_mut().rev().find(|s| s.id == id)
            && let Some(a) = s.arrow.as_mut()
        {
            s.item = stack.id;
            a.set_stack(stack);
        }
    }

    /// `playerTouch`：玩家碰着的、捡得起来的箭。`take` 把箭放进物品栏，放不下返回 false。返回捡起来的在哪。
    pub fn pick_arrows(&mut self, reach: &Aabb, creative: bool, mut take: impl FnMut(Stack) -> bool) -> Vec<DVec3> {
        let mut picked = Vec::new();
        self.shots.retain(|s| {
            let Some(a) = s.arrow.clone().filter(|a| a.in_ground && a.shake == 0) else { return true };
            // EntityType.ARROW：半格见方
            let b = Aabb { min: s.pos - DVec3::new(0.25, 0.0, 0.25), max: s.pos + DVec3::new(0.25, 0.5, 0.25) };
            let got = reach.intersects(&b)
                && match a.pickup {
                    Pickup::Disallowed => false,
                    Pickup::Allowed => take(a.stack),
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
        let Some(mut a) = s.arrow.clone() else { return true };
        a.shake = a.shake.saturating_sub(1);
        if a.fire > 0 {
            a.fire = if in_water(w, s.pos) || self.rained(w, s.pos, 0.5) { 0 } else { a.fire - 1 };
        }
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
                if a.life >= 600
                    && a.potion().is_some()
                    && let Some(plain) = world::blocks::reg().item("minecraft:arrow")
                {
                    a.set_stack(Stack::new(plain, 1));
                    s.item = plain;
                }
            }
            s.arrow = Some(a.clone());
            return a.life >= LIFE;
        }
        let vel = s.impact(w);
        let flying = a.clone();
        let hit_wall = s.fly_arrow(&mut a, w, &self.border);
        if !a.left_owner {
            let owner = if is_player(a.owner) { self.player(a.owner).map(|p| p.bbox) } else { self.get(a.owner).filter(|m| m.alive()).map(Mob::bbox) };
            let owner = owner.map(|b| b.inflate(DVec3::ONE));
            a.left_owner = owner.is_none_or(|b| !b.intersects_segment(s.old, s.pos));
        }
        let target = self.arrow_target(s, &a);
        if a.fire > 0 {
            // 一刻飞得过好几格：先看碰着东西以前路上有没有水，再算打中（`applyEffectsFromBlocks` 在 `hitTargetsOrDeflectSelf` 前面）
            let to = target.as_ref().map_or(s.pos, |t| t.0);
            let n = (to.distance(s.old) / 0.25).ceil().max(1.0) as i32;
            if (0..=n).any(|k| in_water(w, s.old.lerp(to, k as f64 / n as f64))) {
                a.fire = 0;
            }
        }
        if let Some((at, struck)) = target {
            // 先碰着的是它，后面那堵墙这一刻还没碰到：暴击、扎着的方块都不算数
            (a.in_ground, a.crit, a.shake, a.state) = (false, flying.crit, flying.shake, flying.state);
            let shot_by_player = is_player(a.owner);
            let cause = if shot_by_player { Cause::PlayerArrow } else if a.owner == 0 { damage_type::arrow() } else { Cause::Arrow(s.kind) };
            let held = self.bow(a.weapon.clone());
            let this = match struck {
                Struck::Mob(j) => Being::mob(&self.list[j]),
                Struck::Player(_) => Being::some_player(),
            };
            let src = Source::shot(cause, if shot_by_player { Some(Being::some_player()) } else { self.get(a.owner).map(Being::mob) });
            let base = if held.is_empty() { a.base_damage } else { enchantment_helper::change(&held, Value::Damage, this, &src, &mut || self.f(), a.base_damage as f32) as f64 };
            let mut damage = (vel.length() * base).max(0.0).ceil();
            if a.crit {
                damage += self.n(damage as u32 / 2 + 2) as f64;
            }
            let dart = Dart { weapon: a.weapon.clone(), owner: a.owner, vel, on_fire: a.fire > 0, stack: a.stack.clone() };
            let hurt = match struck {
                Struck::Mob(j) => {
                    let by = if shot_by_player || self.get(a.owner).is_some_and(Mob::alive) { a.owner } else { 0 };
                    let from = self.list[j].pos - vel;
                    let burning = self.list[j].fire;
                    if dart.on_fire {
                        self.list[j].ignite(Dart::BURN as i16);
                    }
                    let hurt = self.hurt_from(w.0, j, damage as f32, cause, by, Some(from), 0.4);
                    if !hurt {
                        // 末影人这种：不弹开，火也留着，箭下一刻从碰着的地方接着飞
                        if types::get(self.list[j].kind).is_some_and(|t| t.builder.class.shrugs_off_arrows) {
                            // 水里的 0.6 已经在 `vel` 里了
                            let drag = if in_water(w, s.old) { 1.0 } else { 0.99 };
                            (s.pos, s.vel) = (at, vel * drag - DVec3::Y * GRAVITY);
                            s.arrow = Some(a);
                            return false;
                        }
                        self.list[j].fire = burning;
                    } else {
                        let worn = self.worn(&self.list[j]);
                        if !held.is_empty() || !worn.is_empty() {
                            self.after_arrow(w.0, j, &dart, (&worn, &held), this, &src);
                        }
                    }
                    if hurt {
                        // 刚被这一箭射死的也给：消失时才起作用的效果（渗浆、盘丝、蓄风）要用
                        Arrow::effects(&a.stack).for_each(|e| self.put_effect(w.0, j, e));
                    }
                    hurt
                }
                Struck::Player(who) => {
                    let p = self.player(who).copied();
                    // 玩家打玩家不看难度，看 `pvp`；发射器射的和平难度也照样伤人
                    let hurt = p.is_some_and(|p| if shot_by_player { p.prey && self.world.pvp } else if a.owner == 0 { p.prey } else { self.can_hit(&p) });
                    if let Some(p) = p.filter(|_| hurt) {
                        // 打没打伤要等他那边算完：声音、弹不弹开都到那时候（[`Mobs::arrow_lands`]、[`Mobs::arrow_bounces`]）
                        let back = Rebound(Shot { pos: at, vel, arrow: Some(a.clone()), ..*s });
                        if shot_by_player {
                            self.out.duel.push((damage as f32, p.pos - vel, who, dart, back));
                        } else {
                            let n = self.out.shot.len();
                            self.out.shot_back.push((n, back));
                            self.out.shot_effects.extend(Arrow::effects(&a.stack).map(|e| (n, e)));
                            self.out.shot_by.push((n, dart));
                            self.out.shot.push((cause, damage as f32, p.pos - vel, who));
                        }
                        return true;
                    }
                    false
                }
            };
            if hurt {
                self.arrow_sound(at);
                return true;
            }
            (s.pos, s.vel) = (at, vel);
            if let Some(drop) = s.deflect(&mut a, self.f()) {
                self.out.events.extend(drop);
                return true;
            }
        } else if hit_wall {
            self.arrow_sound(s.pos);
            // TntBlock、CampfireBlock、AbstractCandleBlock 的 onProjectileHit：带着火的点着它们；生物射的 TNT 和营火要看 mob_griefing
            if a.fire > 0 {
                // 射它的已经不在了也行（`Projectile.mayInteract`）
                let may = is_player(a.owner) || self.world.griefing || self.get(a.owner).is_none();
                let by = if is_player(a.owner) { a.owner } else { 0 };
                let c = (s.pos + DVec3::from_array(vel.to_array().map(|x| if x == 0.0 { 0.0 } else { x.signum() })) * 0.055).floor().as_ivec3();
                self.out.edits.push(Box::new(move |e| {
                    let id = e.get(c);
                    if id != world::AIR && (may || matches!(kind(id), LevelKind::Candle | LevelKind::CandleCake)) {
                        let before = std::mem::replace(&mut e.by, by);
                        e.ignite(c);
                        e.by = before;
                    }
                }));
            }
        }
        s.arrow = Some(a);
        s.pos.y < w.height().void()
    }

    /// 箭打伤了第 `j` 只以后：冲击再推一下，再算打中以后的（荆棘落在射箭的身上）。
    fn after_arrow(&mut self, v: &impl View, j: usize, dart: &Dart, (worn, held): (&[Held], &[Held]), this: Being, src: &Source) {
        let power = enchantment_helper::change(held, Value::Knockback, this, src, &mut || self.f(), 0.0);
        let m = &mut self.list[j];
        let push = Dart::push(dart.vel, power as f64, m.knockback_left());
        if push.is_finite() {
            m.vel += push;
        }
        let (id, theirs) = (m.id, Owner { by: By::Mob(m.kind), id: m.id, pos: m.pos });
        let by = if is_player(dart.owner) { By::Player } else { self.get(dart.owner).map_or(By::Mob(Kind::Cow), |m| By::Mob(m.kind)) };
        let mine = Owner { by, id: dart.owner, pos: self.get(dart.owner).map_or(theirs.pos - dart.vel, |m| m.pos) };
        for f in enchantment_helper::post_attack(worn, held, this, src, &mut || self.f()) {
            let owner = if f.owner == Target::Victim { theirs } else { mine };
            match f.after {
                // 附在弓上的：箭只带着它的样子
                After::Wear(..) if f.owner != Target::Victim => {}
                After::Wear(..) => self.suffer(v, id, &f.after, &owner),
                _ if f.who == Target::Victim => self.suffer(v, id, &f.after, &owner),
                after if is_player(dart.owner) => self.out.back.push((dart.owner, after, owner)),
                _ => self.suffer(v, dart.owner, &f.after, &owner),
            }
        }
    }

    fn arrow_sound(&mut self, at: DVec3) {
        let sound = self.arrow_lands(at);
        self.out.events.push(sound);
    }

    /// 箭扎进去的声音。
    pub fn arrow_lands(&mut self, at: DVec3) -> Event {
        let pitch = 1.2 / (self.f() * 0.2 + 0.9);
        Event::Cry { pos: at, name: "entity.arrow.hit", volume: 1.0, pitch }
    }

    /// 没打伤玩家的箭弹开，接着飞；弹不动的没了，捡得起来的掉在地上。
    pub fn arrow_bounces(&mut self, back: Rebound) -> Option<Event> {
        let mut s = back.0;
        let mut a = s.arrow.clone()?;
        match s.deflect(&mut a, self.f()) {
            Some(drop) => drop,
            None => {
                s.arrow = Some(a);
                self.shots.push(s);
                None
            }
        }
    }

    /// 这一步路上最先碰着的活物，和碰在哪（`findHitEntities`）。
    fn arrow_target(&self, s: &Shot, a: &Arrow) -> Option<(DVec3, Struck)> {
        // computeMargin
        let margin = DVec3::splat(((s.age as f64 - 2.0) / 20.0).clamp(0.0, 0.3));
        // 先看身子，擦边的才看放宽的；从里面往外飞的不算碰着（`AABB.clip` 只认往里进的那一面，`getManyEntityHitResult` 的 `includeFromEntity` 是 false）；
        // 留一点余量，正好停在面上的不因为舍入又碰一次
        let enters = |b: Aabb| b.ray(s.old, s.pos).filter(|k| *k > 1.0e-9);
        let hits = |b: Aabb| enters(b).or_else(|| enters(b.inflate(margin)));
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
