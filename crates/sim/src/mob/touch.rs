//! 玩家对动物做的事：喂、剪毛、染色、挤奶、驯服、让坐下、骑。

use super::{DYES, Env, Kind, Mobs, flag};
use crate::commands::Trigger;
use glam::{DVec3, IVec3};
use world::BlockId;

/// 右键点了动物的结果。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Used {
    Pass,
    /// 用掉一个手里的东西。
    Spend,
    /// 手里的一个换成这个（空桶 → 奶桶）。
    Trade(&'static str),
    /// 得到一个（手里空着）。
    Give(&'static str),
    /// 磨损工具。
    Wear,
    /// 什么都没用掉，但有动作。
    Done,
    Ride(u32),
    /// 打开对着它的菜单（[`super::Interaction::open_menu`]）。
    Open(crate::menu::MenuKey),
}

fn dye(item: &str) -> Option<u8> {
    let d = item.strip_suffix("_dye")?;
    DYES.iter().position(|x| *x == d).map(|i| i as u8)
}

impl Mobs {
    pub fn interact(&mut self, i: usize, held: Option<&'static str>, env: &Env, get: &(dyn Fn(IVec3) -> BlockId + Sync)) -> Used {
        let (r, r2) = (self.f(), self.f());
        let m = &mut self.list[i];
        if !m.alive() {
            return Used::Pass;
        }
        let (kind, pos) = (m.kind, m.pos);
        let h = held.unwrap_or("");
        // 刷怪蛋点在同类身上：生一只小的
        if Kind::of_spawn_egg(h) == Some(kind) {
            // `SpawnEggItem.spawnOffspringFromSpawnEgg`：没有小的的种类什么也不生
            if super::types::get(kind).is_some_and(|t| !t.builder.class.can_be_baby) {
                return Used::Pass;
            }
            let keep = !super::goes_away(kind);
            m.set(flag::KEEP, keep || m.has(flag::KEEP));
            let (v, c) = (m.variant, m.color);
            self.spawn(kind, pos, true, false);
            if let Some(f) = super::types::get(kind).and_then(|t| t.builder.class.egg_offspring) {
                let mut b = self.list.pop().unwrap();
                f(&self.list[i].clone(), &mut b, &mut |n| self.n(n.max(1) as u32) as i32);
                self.list.push(b);
            }
            let b = self.list.last_mut().unwrap();
            (b.variant, b.color) = (v, c);
            b.set(flag::KEEP, keep);
            return Used::Spend;
        }
        match self.touch_leash(i, h, env) {
            Used::Pass => {}
            u => return u,
        }
        if let Some(u) = self.class_interact(i, held, env, get, (r, r2)) {
            return u;
        }
        self.engine_interact(i, held, env, get, (r, r2))
    }

    /// 引擎自己的那一半：实体类的 `mobInteract` 没管的（给鞍、剪毛、染色、驯服、喂食、骑）。实体类里调 `super.mobInteract` 也走这里。
    pub(super) fn engine_interact(
        &mut self,
        i: usize,
        held: Option<&'static str>,
        env: &Env,
        get: &(dyn Fn(IVec3) -> BlockId + Sync),
        (r, r2): (f32, f32),
    ) -> Used {
        let chew = 1.0 + (r - r2) * 0.2;
        let mine = self.owned_by(&self.list[i], env.who);
        let me = self.people.iter().find(|p| p.0 == env.who).map(|p| p.1);
        let m = &self.list[i];
        let (kind, spec, pos, baby, tame) = (m.kind, m.kind.spec(), m.pos, m.baby(), m.has(flag::TAME));
        let h = held.unwrap_or("");
        if let Some(u) = self.ask(&|p: IVec3| get(p), |x, herd| x.interact(herd, i, held, env)) {
            return u;
        }
        if kind == Kind::Cow && h == "bucket" && !baby {
            // 原版 AbstractCow.mobInteract：空桶直接换成一桶奶
            self.list[i].set(flag::KEEP, true);
            self.out.cry(pos, "entity.cow.milk", 1.0, 1.0);
            return Used::Trade("milk_bucket");
        }
        let m = &mut self.list[i];
        let out = &mut self.out;
        match kind {
            Kind::Pig if h == "saddle" && !baby && !m.has(flag::SADDLE) => {
                m.set(flag::SADDLE | flag::KEEP, true);
                out.cry(pos, "entity.pig.saddle", 0.5, 1.0);
                return Used::Spend;
            }
            Kind::Pig if h == "shears" && m.has(flag::SADDLE) && !env.sneaking => {
                m.set(flag::SADDLE, false);
                out.cry(pos, "item.shears.snip", 1.0, 1.0);
                out.drop(pos + DVec3::Y * 0.5, "saddle", 1);
                return Used::Wear;
            }
            Kind::Sheep if h == "shears" && !baby && !m.has(flag::SHEARED) => {
                m.set(flag::SHEARED | flag::KEEP, true);
                let wool = format!("{}_wool", DYES[m.color as usize & 15]);
                out.cry(pos, "entity.sheep.shear", 1.0, 1.0);
                let n = 1 + (r * 3.0) as u32;
                out.drop(pos + DVec3::Y, &wool, n);
                return Used::Wear;
            }
            Kind::Sheep if let Some(c) = dye(h) => {
                if m.has(flag::SHEARED) || m.color == c {
                    return Used::Pass;
                }
                m.color = c;
                m.set(flag::KEEP, true);
                out.cry(pos, "item.dye.use", 1.0, 1.0);
                return Used::Spend;
            }
            _ => {}
        }
        let likes = spec.food.contains(&h);
        if let Some(t) = spec.tame
            && !tame
            && !baby
        {
            let want = if t.bait.is_empty() { likes } else { t.bait.contains(&h) };
            if !want || m.target != 0 || t.by_day && env.night() {
                return Used::Pass; // 生气的不吃
            }
            m.set(flag::KEEP, true);
            out.cry(pos, if kind == Kind::Cat { "entity.cat.eat" } else { "entity.generic.eat" }, 1.0, chew);
            if r < t.chance {
                m.set(flag::TAME | flag::SIT, true);
                m.owner = me;
                (m.health, m.color) = (kind.tame_hp(), 14);
                m.stop();
                out.puff("heart", m, 7);
                out.note(Trigger::TameAnimal, &[m.id], None);
            } else {
                out.puff("smoke", m, 7);
            }
            return Used::Spend;
        }
        if tame {
            if let Some(c) = dye(h)
                && matches!(kind, Kind::Wolf | Kind::Cat)
                && mine
                && m.color != c
            {
                m.color = c;
                return Used::Spend;
            }
            // 狼谁喂都行，猫只认主人（`Wolf.mobInteract`、`Cat.mobInteract`）
            if likes && (mine || kind != Kind::Cat) && m.health < m.max_hp() {
                m.health = (m.health + 2.0 * crate::vitals::food(h).map_or(1.0, |f| f.nutrition as f32)).min(m.max_hp());
                out.cry(pos, "entity.generic.eat", 1.0, chew);
                out.puff("heart", m, 1);
                return Used::Spend;
            }
        }
        // 跟马一样喂：补血、长大
        if let Some(&(_, heal, grow)) = spec.fodder.iter().find(|f| f.0 == h)
            && (m.health < m.max_hp() || baby)
        {
            m.health = (m.health + heal).min(m.max_hp());
            if baby {
                m.age = (m.age + grow).min(0);
            }
            m.set(flag::KEEP, true);
            out.cry(pos, "entity.horse.eat", 1.0, chew);
            return Used::Spend;
        }
        if likes && baby {
            // 小的喂一次长快一成
            m.age = (m.age + (-m.age / 200).max(1) * 20).min(0);
            m.set(flag::KEEP, true);
            out.puff("happy", m, 4);
            return Used::Spend;
        }
        if likes && m.age == 0 && m.love == 0 {
            m.love = 600;
            m.set(flag::KEEP, true);
            m.set(flag::SIT, false);
            m.wake();
            out.cry(pos, if spec.egg.is_some() || kind == Kind::Bee { "" } else { "entity.generic.eat" }, 0.6, chew);
            out.puff("heart", m, 7);
            return Used::Spend;
        }
        if mine && !likes {
            let sit = !m.has(flag::SIT);
            m.set(flag::SIT, sit);
            m.set(flag::LIE, false);
            m.target = 0;
            m.stop();
            return Used::Done;
        }
        if (spec.ride || m.has(flag::SADDLE)) && !baby && !likes && !env.sneaking {
            m.set(flag::KEEP, true);
            m.stop();
            return Used::Ride(m.id);
        }
        Used::Pass
    }
}
