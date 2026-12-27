//! 蜂箱里的蜂群要口粮：蜜蜂带回花粉、糖浆补，过日子、割蜜扣，断了粮就不出蜜。天然的蜂巢不管。
//! 花采过一次 6000 刻内没蜜，准星指着有蜜的花冒点亮光。
// 照抄 Farmers Dislikes（农夫琐事2）data/BeeCareData.java、system/FlowerNectarState.java、client/FlowerNectarClient.java、entity/ai/BeeFeederGoal.java、mixin/Bee*.java

use super::*;
use modapi::payload::{RegisterPayloads, byte_buf_codecs};
use modapi::{BlockCtx, Payload};
use std::sync::{Mutex, PoisonError};

/// 口粮最多几份、多久吃一份。
pub const RATION: u8 = 5;
const MEAL: u16 = 12000;
/// 采过的花多久才又有蜜、最多记几朵。
const RECOVERY: u64 = 6000;
const FLOWERS: usize = 8192;

/// 一箱蜂的账。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hive {
    ration: u8,
    /// 还有多少刻吃掉一份。
    meal: u16,
    /// 上次看到的蜜（被割了就扣一份口粮）。
    honey: u8,
    #[serde(skip)]
    seen: u64,
    #[serde(skip)]
    bees: u8,
}

impl Default for Hive {
    fn default() -> Self {
        Self { ration: RATION, meal: MEAL, honey: 0, seen: 0, bees: 0 }
    }
}

/// 存在世界上的：蜂箱的账、摆着的喂食器、采空的花和它到世界的第几刻才又有蜜。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    hives: Vec<([i32; 3], Hive)>,
    feeders: Vec<[i32; 3]>,
    spent: Vec<([i32; 3], u64)>,
}

static SAVED: OnceLock<AttachKey<Saved>> = OnceLock::new();
/// 发给客户端的：[x, y, z, 几只蜜蜂, 几份口粮] 一箱 14 个字节。
static SHOW: OnceLock<Payload<Vec<u8>>> = OnceLock::new();
static SHOWN: Mutex<Vec<(IVec3, [u32; 2])>> = Mutex::new(Vec::new());

/// 摆下一个喂食器：记住它，蜜蜂才找得到。
pub fn placed(c: &mut BlockCtx, p: IVec3) {
    let Some(&k) = SAVED.get() else { return };
    let list = &mut c.level_data(k).feeders;
    if !list.contains(&p.to_array()) {
        list.push(p.to_array());
    }
}

/// 客户端：这一箱几只蜜蜂、几份口粮。
pub fn care_of(p: IVec3) -> [u32; 2] {
    let list = SHOWN.lock().unwrap_or_else(PoisonError::into_inner);
    list.iter().find(|h| h.0 == p).map_or([0, RATION as u32], |h| h.1)
}

fn blooming(id: BlockId) -> bool {
    reg().tag(id, "flowers")
}

/// 人放的蜂箱，要喂。
pub fn managed(id: BlockId) -> bool {
    is(id, "beehive")
}

#[derive(Default)]
pub struct Bees {
    hives: HashMap<IVec3, Hive>,
    feeders: Vec<IVec3>,
    spent: HashMap<IVec3, u64>,
    /// 世界的第几刻。
    time: u64,
    loaded: bool,
    sent: Vec<u8>,
}

impl Bees {
    pub fn survey(&mut self, lv: &Level) {
        self.time = lv.time;
        let Some(s) = SAVED.get().and_then(|&k| lv.attachments.get(k)) else {
            self.loaded = true;
            return;
        };
        if !std::mem::replace(&mut self.loaded, true) {
            self.hives = s.hives.iter().map(|(p, h)| (IVec3::from(*p), *h)).collect();
            self.spent = s.spent.iter().map(|&(p, t)| (p.into(), t)).collect();
        }
        if self.feeders.len() != s.feeders.len() || lv.time % 100 == 0 {
            self.feeders = s.feeders.iter().map(|p| IVec3::from(*p)).collect();
        }
    }

    /// 每 20 刻告诉客户端一次，每 100 刻存一次。
    pub fn level_tick(&mut self, h: &mut Herd) {
        let now = h.tick_count();
        if now % 20 == 0 {
            let mut out = Vec::new();
            for (p, v) in self.hives.iter().filter(|(p, _)| h.reach2(p.as_dvec3()) < 4096.0) {
                out.extend(p.to_array().iter().flat_map(|v| v.to_le_bytes()));
                out.extend([v.bees, v.ration]);
            }
            // 没变的隔 5 秒也再发一次：刚进来的人没收到过
            if (out != self.sent || now % 100 == 0)
                && !(out.is_empty() && self.sent.is_empty())
                && let Some(s) = SHOW.get()
            {
                s.send_to_all_players(out.clone());
                self.sent = out;
            }
        }
        if now % 20 == 0 {
            for p in h.players().iter().filter(|e| e.seen).filter_map(|e| e.aim).collect::<Vec<_>>() {
                if blooming(h.block(p)) && self.flower(p) && h.int(4) == 0 {
                    let n = 1 + h.int(2);
                    h.puff("wax_on", p.as_dvec3() + DVec3::new(0.5, 0.73, 0.5), DVec3::new(0.14, 0.11, 0.14), n);
                }
            }
        }
        if now % 100 == 0 {
            let time = self.time;
            self.spent.retain(|_, t| *t > time);
        }
        if now % 100 == 0 && !(self.hives.is_empty() && self.feeders.is_empty() && self.spent.is_empty()) {
            let mut hives: Vec<([i32; 3], Hive)> = self.hives.iter().map(|(p, v)| (p.to_array(), *v)).collect();
            hives.sort_by_key(|h| h.0);
            let mut spent: Vec<([i32; 3], u64)> = self.spent.iter().map(|(p, t)| (p.to_array(), *t)).collect();
            spent.sort_unstable();
            h.edit(move |c| {
                let Some(&k) = SAVED.get() else { return };
                (c.level_data(k).hives, c.level_data(k).spent) = (hives, spent);
                // 拆掉的喂食器顺手忘了
                let list = c.level_data(k).feeders.clone();
                let gone = |c: &BlockCtx, p: &[i32; 3]| {
                    let id = c.get(IVec3::from(*p));
                    c.loaded(IVec3::from(*p)) && !is(id, blocks::FEEDER)
                };
                let left: Vec<[i32; 3]> = list.into_iter().filter(|p| !gone(c, p)).collect();
                c.level_data(k).feeders = left;
            });
        }
    }

    /// 这朵花还有没有蜜。
    pub fn flower(&self, p: IVec3) -> bool {
        self.spent.get(&p).is_none_or(|t| *t <= self.time)
    }

    /// 采空了一朵；记满了就忘掉最早恢复的。
    pub fn pollinated(&mut self, p: IVec3) {
        if self.spent.len() >= FLOWERS
            && let Some(old) = self.spent.iter().min_by_key(|f| *f.1).map(|f| *f.0)
        {
            self.spent.remove(&old);
        }
        self.spent.insert(p, self.time + RECOVERY);
    }

    /// 引擎看了一眼这一箱：算口粮。返回 false = 断粮了，带回来的花粉酿不成蜜。
    pub fn hive(&mut self, h: &mut Herd, p: IVec3, id: BlockId, bees: usize) -> bool {
        if !managed(id) {
            self.hives.remove(&p);
            return true;
        }
        let now = h.tick_count();
        let honey = num(id, "honey_level") as u8;
        let v = self.hives.entry(p).or_insert(Hive { honey, seen: now, ..Hive::default() });
        // 离得远、没加载的那段时间不算
        let past = now.saturating_sub(v.seen).min(10) as u16;
        (v.seen, v.bees) = (now, bees as u8);
        if bees > 0 || v.meal < MEAL {
            v.meal = v.meal.saturating_sub(past);
            if v.meal == 0 {
                (v.meal, v.ration) = (MEAL, v.ration.saturating_sub(1));
            }
        }
        if honey < v.honey {
            v.ration = v.ration.saturating_sub(1);
        }
        v.honey = honey;
        v.ration > 0
    }

    /// 蜜蜂回巢了：花粉一份，糖浆两份。
    pub fn came_home(&mut self, p: IVec3, m: &mut Mob) {
        let syrup = std::mem::take(&mut care(m).syrup);
        if let Some(v) = self.hives.get_mut(&p) {
            v.ration = (v.ration + m.has(flag::NECTAR) as u8 + 2 * syrup as u8).min(RATION);
        }
    }

    /// 蜂箱缺口粮：去 16 格内的喂食器吸一份糖浆带回去。
    pub fn sip(&mut self, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
        let inside = env.night() || env.rain;
        let c = care(m);
        c.seek = c.seek.saturating_sub(step);
        let (syrup, thirst) = (c.syrup, c.seek);
        let Some(home) = m.bee.hive.filter(|_| !syrup && !m.has(flag::NECTAR | flag::STUNG) && !m.baby() && !inside && m.leash.is_none()) else {
            care(m).spot = None;
            return false;
        };
        let lack = managed(h.block(home)) && self.hives.get(&home).is_some_and(|v| v.ration < RATION);
        let fill = |h: &Herd, p: IVec3| if is(h.block(p), blocks::FEEDER) { num(h.block(p), "fill") } else { 0 };
        if care(m).spot.is_none() {
            if thirst > 0 || self.feeders.is_empty() {
                return false;
            }
            care(m).seek = 200 + (m.id % 40) as u16;
            if !lack {
                return false;
            }
            let near = self.feeders.iter().filter(|p| p.as_dvec3().distance_squared(home.as_dvec3()) <= 256.0 && fill(h, **p) > 0);
            let best = near.min_by(|a, b| a.as_dvec3().distance_squared(m.pos).total_cmp(&b.as_dvec3().distance_squared(m.pos)).then(a.to_array().cmp(&b.to_array()))).copied();
            let c = care(m);
            (c.spot, c.way, c.chew) = (best, 0, 0);
        }
        let Some(p) = care(m).spot else { return false };
        care(m).way += step;
        let n = fill(h, p);
        if n == 0 || care(m).way > 600 || !lack {
            let c = care(m);
            (c.spot, c.way, c.seek) = (None, 0, 40);
            return false;
        }
        m.act = Act::Follow;
        let hover = p.as_dvec3() + DVec3::new(0.5, 1.05, 0.5);
        if m.pos.distance_squared(hover) > 0.64 {
            care(m).chew = 0;
            h.fly(m, hover, 1.0);
            return true;
        }
        (m.goal, m.pace) = (Some(hover), 0.3);
        care(m).chew += step;
        if care(m).chew >= 40 {
            h.set_block(p, set_num(h.block(p), "fill", n - 1));
            h.puff("happy", m.pos + DVec3::Y * m.height() * 0.6, DVec3::new(m.width() * 0.7, m.height() * 0.4, m.width() * 0.7), 3);
            let c = care(m);
            (c.syrup, c.spot, c.way) = (true, None, 0);
            m.go_home();
            h.stop(m);
        }
        true
    }
}

pub fn register(r: &mut Registrar) {
    let _ = SAVED.set(r.attachment("bees", AttachmentType::builder(Saved::default).serialize().build()));
    let show = r.payloads("1").optional().play_to_client("hives", byte_buf_codecs::byte_array(1 << 16), |b: Vec<u8>| {
        let n = |b: &[u8]| i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let list = b.chunks_exact(14).map(|b| (IVec3::new(n(b), n(&b[4..]), n(&b[8..])), [b[12] as u32, b[13] as u32]));
        *SHOWN.lock().unwrap_or_else(PoisonError::into_inner) = list.collect();
    });
    let _ = SHOW.set(show);
}
