//! 火药桶的定向采矿爆炸（DirectionalMiningExplosion）。
//!
//! 先看周围半径 7 里的方块：埋得深（够多方块、总抗爆不太大、空的地方少）就往空的那边定向打洞，
//! 埋得浅一点炸个大坑，露天的炸个小坑、冲击波推远一点。被选中的方块照爆炸掉落（和 TNT 一样全掉），
//! 碰到 TNT / 火药桶就点着。活物伤害、击退交给客户端（Event::Mine）。

use glam::{DVec3, IVec3};
use std::collections::BTreeSet;
use world::AIR;
use world::blocks::{flag, reg};

use crate::item::Stack;
use crate::level::{Event, Kind, kind};
use crate::place::Edits;

const SCAN: i32 = 7;
const BLASTING_LENGTH: f64 = 80.0;
const SUBSURFACE_LENGTH: f64 = 175.0;
const THIRD_VOLUME: i32 = 714;
const BLASTING_SHAPING_RESISTANCE: f32 = 10000.0;

impl Edits<'_> {
    /// getExplosionResistance（方块 + 液体；液体 100）。
    fn blast_resistance(&self, id: world::BlockId) -> f32 {
        let r = reg();
        r.block(id).resistance + if r.state(id).fluid != 0 { 100.0 } else { 0.0 }
    }

    /// DirectionalMiningExplosion.explode + finalizeExplosion。
    pub(crate) fn mining_explode(&mut self, c: DVec3) {
        let r = reg();
        // new BlockPos((int)(x − 0.5), (int)(y ± 0.5), (int)(z − 0.5))：Java 的 int 转换往 0 截
        let center = IVec3::new((c.x - 0.5) as i32, (if c.y > 0.0 { c.y + 0.5 } else { c.y - 0.5 }) as i32, (c.z - 0.5) as i32);
        let (mut blocks, mut resistance) = (0, 0.0f32);
        let (mut weak, mut blast_weak) = (DVec3::ZERO, DVec3::ZERO);
        for x in -SCAN..=SCAN {
            for y in -SCAN..=SCAN {
                for z in -SCAN..=SCAN {
                    let len = IVec3::new(x, y, z).as_dvec3().length();
                    if len > SCAN as f64 {
                        continue;
                    }
                    let id = self.get(center + IVec3::new(x, y, z));
                    let wet = r.state(id).fluid != 0;
                    if id != AIR {
                        resistance += self.blast_resistance(id);
                        blocks += 1;
                    }
                    if (id == AIR || r.state(id).flag(flag::REPLACEABLE)) && !wet {
                        let inv = |v: i32| if v == 0 { 0.0 } else { 1.0 / v as f64 };
                        let w = DVec3::new(inv(x), inv(y), inv(z));
                        weak += w;
                        if len < 5.0 {
                            blast_weak += w;
                        }
                    }
                }
            }
        }
        let step = blast_weak * ((5.0 - (blast_weak.length() / 8.0).sqrt()) / blast_weak.length());
        let mut blow = BTreeSet::new();
        let intensity = if weak.length() < BLASTING_LENGTH && blocks >= THIRD_VOLUME && resistance <= BLASTING_SHAPING_RESISTANCE {
            self.staged_blast(&mut blow, center, Some(step), 3.2, 3.2, 25.0)
        } else if weak.length() < SUBSURFACE_LENGTH && blocks >= THIRD_VOLUME {
            self.staged_blast(&mut blow, center, None, 3.0, 11.0, 6.0)
        } else {
            self.staged_blast(&mut blow, center, None, 2.0, 16.0, 1.75)
        };
        self.lv.events.push(Event::Mine { pos: c, intensity });
        self.blast_things(c, 8.0 * 1.5);
        // finalizeExplosion：按 y、x、z 的顺序拆，掉落攒成 16 一堆
        let mut list: Vec<IVec3> = blow.into_iter().map(IVec3::from_array).collect();
        list.sort_by_key(|p| (p.y, p.x, p.z));
        let mut loot: Vec<(Stack, IVec3)> = Vec::new();
        for p in list {
            let id = self.get(p);
            if id == AIR || kind(id) == Kind::Liquid {
                continue;
            }
            if kind(id) == Kind::Tnt {
                self.set(p, AIR);
                let f = self.int(20) + 10;
                self.prime(p, id, f);
                continue;
            }
            for s in self.drops(p, id, Stack::named("iron_pickaxe", 1)) {
                match loot.iter_mut().find(|(l, _)| l.same(&s) && l.count + s.count <= 16.min(l.max())) {
                    Some((l, _)) => l.count += s.count,
                    None => loot.push((s, p)),
                }
            }
            let left = self.leftover(id);
            self.set(p, left);
        }
        for (s, p) in loot {
            self.pop(p, s);
        }
    }

    /// stagedExplosionDetonation：坑里的全炸（坑边 10% 留下），冲击波只炸抗爆 ≤ 0.4 的；定向的再沿着 step 打两个更大的球。
    /// 返回伤害强度（shockwave / 8）。
    fn staged_blast(&mut self, blow: &mut BTreeSet<[i32; 3]>, center: IVec3, step: Option<DVec3>, crater: f32, shockwave: f32, res: f32) -> f32 {
        let shock = shockwave as i32;
        for x in -shock..=shock {
            for y in -shock..=shock {
                for z in -shock..=shock {
                    let len = ((x * x + y * y + z * z) as f64).sqrt();
                    let p = center + IVec3::new(x, y, z);
                    if len < (crater - 0.9) as f64 {
                        self.schedule_blow(blow, p, res, 0.0);
                    } else if len < crater as f64 {
                        self.schedule_blow(blow, p, res, 0.1);
                    } else if len < shock as f64 {
                        self.schedule_blow(blow, p, 0.4, 0.0);
                    }
                }
            }
        }
        if let Some(step) = step {
            let s = IVec3::new(step.x as i32, step.y as i32, step.z as i32);
            for (k, mul) in [(1, 1.25f32), (2, 1.5)] {
                let at = center + s * k;
                let b = (crater * mul) as i32;
                for x in -b..=b {
                    for y in -b..=b {
                        for z in -b..=b {
                            // (int)Math.sqrt：取整后再比
                            let len = ((x * x + y * y + z * z) as f64).sqrt() as i32 as f32;
                            let p = at + IVec3::new(x, y, z);
                            if len < b as f32 - 0.9 {
                                self.schedule_blow(blow, p, res, 0.0);
                            } else if len < b as f32 {
                                self.schedule_blow(blow, p, res, 0.1);
                            }
                        }
                    }
                }
            }
        }
        shockwave / 8.0
    }

    /// scheduleBlockExplosion：不是空气、抗爆不超过、随机数 > chance 就记上。
    fn schedule_blow(&mut self, blow: &mut BTreeSet<[i32; 3]>, p: IVec3, res: f32, chance: f32) {
        let id = self.get(p);
        if id != AIR && self.blast_resistance(id) <= res && self.float() > chance {
            blow.insert(p.to_array());
        }
    }
}

/// damageEntities 的一个活物：离中心（身子中间）len < intensity × 8 才算；伤害 = intensity³ / len² × 192，
/// 击退 = √(伤害 × (1 − 爆炸击退抗性))，每个轴夹在 ±5。返回 (伤害, 速度增量)。
pub fn hit(c: DVec3, body_center: DVec3, intensity: f32, knock_res: f64) -> Option<(f32, DVec3)> {
    let d = body_center - c;
    let len = d.length() as f32;
    if len >= intensity * 8.0 {
        return None;
    }
    let dir = d / len as f64;
    let damage = intensity * intensity * intensity / (len * len) * 192.0;
    let k = (damage as f64 * (1.0 - knock_res)).sqrt();
    Some((damage, (dir * k).clamp(DVec3::splat(-5.0), DVec3::splat(5.0))))
}
