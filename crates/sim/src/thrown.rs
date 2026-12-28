//! 扔出去的物品（照 26.3 `ThrowableItemProjectile`）和喷溅的药水（`ThrownSplashPotion`）。
//!
//! 砸到东西时先调方块的 `on_projectile_hit`，再调物品的（`Projectile.onHit`）；物品没有行为就只是没了。

use crate::behavior::BlockCtx;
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
    /// 哪个玩家扔的（实体编号，0 = 不是人扔的）：刚出手那几刻不砸自己。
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
    /// 砸到的实体的编号。
    pub entity: Option<u32>,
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
    /// 走完一步以后的速度：阻力 0.99、往下掉。
    fn slow(&mut self) {
        self.vel *= 0.99;
        self.vel.y -= self.gravity;
    }

    /// 副本自己走一刻，撞上了就停在那里等服务端说没了（openspec 变更 net-entity-pace）。
    pub fn replay(&mut self, w: &impl crate::collide::Blocks, border: &crate::border::Bounds) {
        self.old = self.pos;
        if !crate::level::here(w, self.pos) {
            return;
        }
        self.life += 1;
        let to = self.pos + self.vel;
        let block = crate::collide::cast(w, self.pos, to, |_, _| false).map_or(to, |h| h.point);
        self.pos = border.clip(self.pos, block).unwrap_or(block);
        self.slow();
    }
}

impl Level {
    /// 扔出一个物品。`by` = 哪个玩家扔的（实体编号，0 = 不是人扔的）。
    pub fn throw_item(&mut self, pos: DVec3, vel: DVec3, item: Stack, gravity: f64, by: u32) {
        self.thrown.push(Thrown { pos, old: pos, vel, item: item.with(1).unwrap_or(item), gravity, life: 0, by, key: 0 });
    }

    /// 在 `pos` 炸开一瓶药水：碎瓶声、粒子，4 格里的玩家按远近吃到效果。`direct` = 正砸在哪个实体身上。
    pub fn splash(&mut self, pos: DVec3, item: Stack, effects: Vec<SplashEffect>, direct: Option<u32>) {
        self.events.push(Event::Splash { pos, stack: item, effects, direct });
    }
}

impl Edits<'_> {
    pub(crate) fn tick_thrown(&mut self) {
        let mut list = std::mem::take(&mut self.lv.thrown);
        list.retain_mut(|t| self.fly_thrown(t));
        list.append(&mut self.lv.thrown);
        self.lv.thrown = list;
    }

    /// ThrowableProjectile.tick：先看这一步撞没撞上，再走、阻力 0.99、往下掉。返回 false = 没了。
    fn fly_thrown(&mut self, t: &mut Thrown) -> bool {
        t.old = t.pos;
        if !self.loaded_at(t.pos.floor().as_ivec3()) {
            return true;
        }
        t.life += 1;
        let to = t.pos + t.vel;
        let block = crate::collide::cast(self, t.pos, to, |_, _| false);
        // 飞到世界边界也算撞上（`clipIncludingBorder`）
        let edge = self.lv.border.bounds().clip(t.pos, block.as_ref().map_or(to, |h| h.point));
        let block = block.filter(|_| edge.is_none());
        let (a, b) = (t.pos, block.as_ref().map(|h| h.point).or(edge).unwrap_or(to));
        let body = self.lv.bodies.iter().find(|x| x.living && !(t.by != 0 && x.id == t.by && t.life < 5) && x.bbox.inflate(DVec3::splat(0.125)).intersects_segment(a, b)).map(|x| x.id);
        if body.is_some() || block.is_some() || edge.is_some() {
            t.pos = b;
            self.thrown_hit(ThrownHit { pos: b, item: t.item, block: block.filter(|_| body.is_none()).map(|h| h.pos), entity: body });
            return false;
        }
        t.pos = to;
        t.slow();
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
