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
    /// 手里的空笼子装上了鸡（物品的 tag）。
    Cage(u32),
    /// 磨损工具。
    Wear,
    /// 什么都没用掉，但有动作。
    Done,
    Ride(u32),
}

fn dye(item: &str) -> Option<u8> {
    let d = item.strip_suffix("_dye")?;
    DYES.iter().position(|x| *x == d).map(|i| i as u8)
}

impl Mobs {
    pub fn interact(&mut self, i: usize, held: Option<&'static str>, env: &Env, get: &dyn Fn(IVec3) -> BlockId) -> Used {
        let (r, r2) = (self.f(), self.f());
        let chew = 1.0 + (r - r2) * 0.2;
        let mine = self.owned_by(&self.list[i], env.who);
        let me = self.people.iter().find(|p| p.0 == env.who).map(|p| p.1);
        let m = &mut self.list[i];
        if !m.alive() {
            return Used::Pass;
        }
        let (kind, spec, pos, baby, tame) = (m.kind, m.kind.spec(), m.pos, m.baby(), m.has(flag::TAME));
        let h = held.unwrap_or("");
        // 刷怪蛋点在同类身上：生一只小的
        if Kind::of_spawn_egg(h) == Some(kind) {
            m.set(flag::KEEP, true);
            let (v, c) = (m.variant, m.color);
            self.spawn(kind, pos, true, false);
            let b = self.list.last_mut().unwrap();
            (b.variant, b.color) = (v, c);
            b.set(flag::KEEP, true);
            return Used::Spend;
        }
        if matches!(kind, Kind::Rat | Kind::Sparrow | Kind::Scarecrow) {
            return Used::Pass;
        }
        match self.touch_leash(i, h, env) {
            Used::Pass => {}
            u => return u,
        }
        if self.ranch {
            if let Some(u) = self.tend(i, h, env, get) {
                return u;
            }
        } else if kind == Kind::Cow && h == "bucket" && !baby {
            // 原版 AbstractCow.mobInteract：空桶直接换成一桶奶
            self.list[i].set(flag::KEEP, true);
            self.out.cry(pos, "entity.cow.milk", 1.0, 1.0);
            return Used::Trade("milk_bucket");
        }
        // 屠宰工艺 ButcherKnifeItem：能剪的先剪，再一刀宰了，掉 butcher_knife/<动物> 那张表
        if h == "butcher_knife"
            && let Some(t) = crate::food::bc::knife_table(spec.name)
        {
            let m = &mut self.list[i];
            if kind == Kind::Sheep && !baby && !m.has(flag::SHEARED) {
                m.set(flag::SHEARED | flag::KEEP, true);
                let wool = format!("{}_wool", DYES[m.color as usize & 15]);
                self.out.cry(pos, "entity.sheep.shear", 1.0, 1.0);
                let n = 1 + (r * 3.0) as u32;
                self.out.drop(pos + DVec3::Y, &wool, n);
            }
            self.out.cry(pos, "entity.player.attack.sweep", 1.0, 1.0);
            self.butcher = Some(t);
            self.hurt(&get, i, 99999.0, env.who, None, 0.0);
            self.butcher = None;
            return Used::Done;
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
                out.drop(pos + DVec3::Y, &wool, if m.robust() { n + 1 } else if m.thin() { (n - 1).max(1) } else { n });
                if m.trusted() {
                    out.events.push(crate::level::Event::Tip { key: "farm.msg.first_sheep_wool", pos: None });
                }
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
        if kind.pet() && !tame && !baby {
            let (want, chance) = match kind {
                Kind::Wolf => (h == "bone", 1.0 / 3.0),
                Kind::FeralWolf => (h == "bone", 0.15),
                _ => (likes, 1.0 / 3.0),
            };
            if !want || m.target != 0 || kind == Kind::Coyote && env.night() {
                return Used::Pass; // 生气的不吃；郊狼晚上在打猎，不理人
            }
            m.set(flag::KEEP, true);
            out.cry(pos, if kind == Kind::Cat { "entity.cat.eat" } else { "entity.generic.eat" }, 1.0, chew);
            if r < chance {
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
        // 驯鹿跟马一样吃很多东西，补血、长大
        if kind == Kind::Reindeer {
            let (heal, grow) = match h {
                "sugar" => (1.0, 600),
                "wheat" => (2.0, 400),
                "apple" => (3.0, 1200),
                "hay_block" => (20.0, 3600),
                _ => (0.0, 0),
            };
            if heal > 0.0 && (m.health < m.max_hp() || baby) {
                m.health = (m.health + heal).min(m.max_hp());
                if baby {
                    m.age = (m.age + grow).min(0);
                }
                m.set(flag::KEEP, true);
                out.cry(pos, "entity.horse.eat", 1.0, chew);
                return Used::Spend;
            }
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
        if (kind == Kind::Reindeer || m.has(flag::SADDLE)) && !baby && !likes && !env.sneaking {
            m.set(flag::KEEP, true);
            m.stop();
            return Used::Ride(m.id);
        }
        Used::Pass
    }
}
