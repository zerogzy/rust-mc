//! 扔出去的物品（照 26.3 `ThrowableItemProjectile`）和喷溅的药水（`ThrownSplashPotion`）。
//!
//! 砸到东西时先调方块的 `on_projectile_hit`，再调物品的（`Projectile.onHit`）；物品没有行为就只是没了。

use crate::behavior::BlockCtx;
use crate::effect::MobEffectInstance;
use crate::item::Stack;
use crate::level::{Event, Kind, Level, kind};
use crate::place::Edits;
use crate::player::Player;
use crate::vitals::Effect;
use glam::{DVec3, IVec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thrown {
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    /// 扔的是什么，一个。
    pub item: Stack,
    /// 每刻往下加多少（`getDefaultGravity`）。
    pub gravity: f64,
    pub life: u32,
    /// 哪个玩家或生物扔的（实体编号，0 = 发射器这些）：刚出手那几刻不砸自己。
    pub by: u32,
    /// 见 [`crate::object`]，新建时写 0。
    pub key: u32,
}

/// 砸到了什么。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrownHit {
    /// 撞上的点。
    pub pos: DVec3,
    pub item: Stack,
    /// 砸到的那一格。
    pub block: Option<IVec3>,
    /// 砸到方块的哪一面（方向编号）。
    pub face: Option<usize>,
    /// 砸到的实体的编号。
    pub entity: Option<u32>,
    /// 谁扔的，见 [`Thrown::by`]。
    pub by: u32,
    /// 飞了几刻。
    pub age: u32,
}

/// 药水、药水云对一个玩家或生物做的事。伤害都是间接魔法伤害（`indirectMagic`），算在扔的人头上。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// 加一个效果（`LivingEntity.addEffect`）。
    Effect(MobEffectInstance),
    /// 瞬时效果当场作用一次，`scale` 是强度（`MobEffect.applyInstantaneousEffect`）。
    Instant { effect: Effect, amplifier: u8, scale: f64 },
    /// 泼了水：怕水的受 1 点伤，着火的灭火（`AbstractThrownPotion.affectEntitiesAround`）。
    Water,
}

/// 一次 [`Touch`]：对谁做、算谁的、从哪来。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touched {
    /// 玩家或生物的实体编号。
    pub who: u32,
    /// 谁扔的，0 = 没有人。
    pub by: u32,
    pub from: DVec3,
    /// 伤它的是扔出来的那瓶药水本身，不是药水云（`DamageSource.getDirectEntity`）。
    pub bottle: bool,
    pub what: Touch,
}

/// 喷溅的一样效果：`chance` 是每个人各抽一次的概率。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplashEffect {
    pub effect: Effect,
    pub duration: i32,
    pub amplifier: u8,
    pub chance: f32,
}

/// 喷溅落到玩家身上（`ThrownSplashPotion.onHitAsPotion`）：时长按 `scale` 打折，不到 1 秒的不给。
pub fn splash(p: &mut Player, effects: &[SplashEffect], scale: f64) {
    for e in effects {
        if p.vitals.rand() >= e.chance {
            continue;
        }
        let t = (scale * e.duration as f64 + 0.5) as i32;
        if t > 20 {
            p.affect(e.effect, t, e.amplifier);
        }
    }
}

impl Thrown {
    /// 走一步之前的速度（`ThrowableProjectile.tick`）：先往下掉，再乘阻力，空气里 0.99、水里 0.8。
    fn slow(&mut self, w: &impl crate::collide::Blocks) {
        self.vel.y -= self.gravity;
        self.vel *= if self.in_water(w) { 0.8 } else { 0.99 };
    }

    /// 现在在水里（`isInWater`）。
    pub fn in_water(&self, w: &impl crate::collide::Blocks) -> bool {
        crate::mob::in_water(w, self.pos)
    }

    /// 碰到人的盒子放宽多少（`ProjectileUtil.computeMargin`）：刚出手时不放宽，慢慢到 0.3。
    pub fn margin(age: u32) -> f64 {
        ((age as f32 - 2.0) / 20.0).clamp(0.0, 0.3) as f64
    }

    /// 副本自己走一刻，撞上了就停在那里等服务端说没了（openspec 变更 net-entity-pace）。
    pub fn replay(&mut self, w: &impl crate::collide::Blocks, border: &crate::border::Bounds) {
        self.old = self.pos;
        if !crate::level::here(w, self.pos) {
            return;
        }
        self.life += 1;
        self.slow(w);
        let to = self.pos + self.vel;
        let block = crate::collide::cast(w, self.pos, to, |_, _| false).map_or(to, |h| h.point);
        self.pos = border.clip(self.pos, block).unwrap_or(block);
    }
}

impl Level {
    /// 往 `dir` 射出去的速度（`Projectile.shoot`）：先变成单位长度，再按 `uncertainty` 散开。
    pub fn shoot(&mut self, dir: DVec3, power: f32, uncertainty: f32) -> DVec3 {
        let mut off = || (self.float() - self.float()) as f64 * 0.0172275 * uncertainty as f64;
        (dir.normalize_or_zero() + DVec3::new(off(), off(), off())) * power as f64
    }

    /// 对一个玩家或生物做一件事。玩家的这一刻结算，生物的在它们下一次更新之前。
    pub fn touch(&mut self, t: Touched) {
        if crate::mob::is_player(t.who) { self.events.push(Event::Touch(t)) } else { self.touched.push(t) }
    }

    /// 玩家走了：编号会给下一个进来的人用，飞着的、留下的云、还没结算的都不再算他的。云记着他的 UUID，回来再认。
    pub fn forget(&mut self, who: u32) {
        self.dead_orb_targets.retain(|p| p.id != who);
        for o in &mut self.orbs {
            if o.following == Some(who) {
                o.following = None;
            }
        }
        self.tnt.iter_mut().filter(|t| t.by == who).for_each(|t| t.by = 0);
        self.thrown.iter_mut().filter(|t| t.by == who).for_each(|t| t.by = 0);
        self.touched.iter_mut().filter(|t| t.by == who).for_each(|t| t.by = 0);
        for c in &mut self.clouds {
            if c.by == who {
                c.by = 0;
            }
            c.victims.retain(|v| v.0 != who);
        }
    }

    /// 扔出一个物品。`by` = 哪个玩家或生物扔的（实体编号，0 = 发射器这些）。
    pub fn throw_item(&mut self, pos: DVec3, vel: DVec3, item: Stack, gravity: f64, by: u32) {
        self.thrown.push(Thrown { pos, old: pos, vel, item: item.with(1).unwrap_or(item), gravity, life: 0, by, key: 0 });
    }

    /// 在 `pos` 炸开一瓶药水：碎瓶声、`color` 颜色的粒子，4 格里的玩家按远近吃到效果。`direct` = 正砸在哪个实体身上。
    pub fn splash(&mut self, pos: DVec3, color: u32, effects: Vec<SplashEffect>, direct: Option<u32>) {
        self.events.push(Event::Splash { pos, color, effects, direct });
    }
}

impl Edits<'_> {
    pub(crate) fn tick_thrown(&mut self) {
        let mut list = std::mem::take(&mut self.lv.thrown);
        list.retain_mut(|t| self.fly_thrown(t));
        list.append(&mut self.lv.thrown);
        self.lv.thrown = list;
    }

    /// ThrowableProjectile.tick：往下掉、阻力，看这一步撞没撞上，再走。返回 false = 没了。
    fn fly_thrown(&mut self, t: &mut Thrown) -> bool {
        t.old = t.pos;
        if !self.loaded_at(t.pos.floor().as_ivec3()) {
            return true;
        }
        t.life += 1;
        t.slow(self);
        let to = t.pos + t.vel;
        let block = crate::collide::cast(self, t.pos, to, |_, _| false);
        // 飞到世界边界也算撞上（`clipIncludingBorder`）
        let edge = self.lv.border.bounds().clip(t.pos, block.as_ref().map_or(to, |h| h.point));
        let block = block.filter(|_| edge.is_none());
        let (a, b) = (t.pos, block.as_ref().map(|h| h.point).or(edge).unwrap_or(to));
        // `ProjectileUtil.getEntityHitResult`：最先碰到的那个，撞上的点在它的盒子边上；从盒子里面出发的穿过去（`AABB.clip`）
        let near = self.lv.bodies.iter().filter(|x| x.living && !(t.by != 0 && x.id == t.by && t.life < 5));
        let margin = DVec3::splat(Thrown::margin(t.life));
        let near = near.filter_map(|x| Some((x.bbox.inflate(margin).ray(a, b).filter(|k| *k > 0.0)?, x.id))).min_by(|x, y| x.0.total_cmp(&y.0));
        let (b, body) = near.map_or((b, None), |(k, id)| (a.lerp(b, k), Some(id)));
        if body.is_some() || block.is_some() || edge.is_some() {
            t.pos = b;
            let block = block.filter(|_| body.is_none());
            self.thrown_hit(ThrownHit { pos: b, item: t.item.clone(), block: block.map(|h| h.pos), face: block.map(|h| crate::place::dir_of(h.normal)), entity: body, by: t.by, age: t.life });
            return false;
        }
        t.pos = to;
        t.life < 1200 && t.pos.y >= self.height.void()
    }

    /// `Projectile.onHit`。
    fn thrown_hit(&mut self, hit: ThrownHit) {
        if let Some(p) = hit.block {
            let id = self.get(p);
            match kind(id) {
                Kind::Mod => {
                    if let Some(b) = crate::behavior::of_state(id) {
                        b.on_projectile_hit(&mut BlockCtx { e: self }, id, p, &hit);
                    }
                }
                Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Balloon => self.balloon_pop(p),
                _ => {}
            }
        }
        if let Some(b) = crate::item_behavior::of(hit.item.id) {
            b.on_projectile_hit(&mut BlockCtx { e: self }, &hit);
        }
        self.flush();
    }
}
