//! 石磨（MillstoneBlock / MillstoneBlockEntity）：3×3 一整块，牲口踩上去就绕着它拉磨。
//!
//! 物品 0 磨着的，1..5 磨出来的；data[0] 进度，data[3] 有没有牲口拉着；`Home::speed` 转一圈几刻，`Home::angle` 停下时的角度。

use modapi::dir::*;
use modapi::{AttachKey, AttachmentType, BlockCtx, BlockId, DVec3, HandlerCtx, HandlerView, IVec3, InteractionResult, ItemHandler, LevelTick, Registrar, Slot, Stack, reg};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::blocks::{K, kind, nine};
use crate::hand::*;
use crate::recipes::{Tool, single};

const OUT: std::ops::Range<usize> = 1..5;
/// 一次最多磨几个。
const BATCH: u8 = 8;

/// 中间那格在哪。
pub fn center(p: IVec3, id: BlockId) -> IVec3 {
    let (x, z) = nine(id);
    p - IVec3::new(x, 0, z)
}

fn idle(items: &[Slot], data: &[u16; 4]) -> bool {
    items[OUT].iter().all(Option::is_none) && !(data[0] > 0 && items[0].is_some())
}

/// `MillstoneBlockEntity.onPutItem`：磨盘空着才放，返回放了几个。
fn put(c: &mut BlockCtx, p: IVec3, s: Stack) -> u8 {
    let b = be(c, p);
    if !idle(&b.items, &b.data) || single(Tool::Millstone, s.id).is_none() {
        return 0;
    }
    let n = s.count.min(BATCH);
    b.items[0] = s.with(n);
    let speed = home(c, p).speed;
    be(c, p).data[0] = if speed == 0 { 200 } else { speed };
    let pitch = c.random_float() * 0.2 + 0.9;
    sound(c, p, "block.stone.hit", 0.8, pitch);
    n
}

/// 点哪一格都算中间那格。
pub fn use_mill(c: &mut BlockCtx, p: IVec3, id: BlockId) -> InteractionResult {
    let q = center(p, id);
    let Some(s) = held(c).filter(|_| kind(c.get(q)) == K::Mill) else { return InteractionResult::Pass };
    match put(c, q, s) {
        0 => InteractionResult::Pass,
        n => {
            spend(c, n);
            InteractionResult::Success
        }
    }
}

pub fn tick(c: &mut BlockCtx, p: IVec3, id: BlockId) {
    if !reg().is(id, "part", "center") || be(c, p).data[3] == 0 {
        return;
    }
    let time = c.game_time();
    let mid = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    let full = |c: &mut BlockCtx| be(c, p).items[OUT].iter().any(Option::is_some);
    // 每秒把磨好的吐到正面那格
    if time % 20 == 9 && full(c) {
        let front = mid + vec(facing_of(id)).as_dvec3();
        let list: Vec<Stack> = be(c, p).items[OUT].iter_mut().filter_map(Option::take).collect();
        list.into_iter().for_each(|s| throw(c, front, DVec3::ZERO, s));
        be(c, p).data[0] = 0;
    }
    // 上面掉的东西自己吸进来（每 10 刻看一次）
    if time % 10 == 0 {
        let (lo, hi) = (mid + DVec3::new(-0.8125, 1.0, -0.8125), mid + DVec3::new(0.8125, 1.5, 0.8125));
        for k in 0..c.edits().lv.loose.len() {
            let l = &c.edits().lv.loose[k];
            let Some(s) = l.stack.clone().filter(|_| l.pos.cmpge(lo).all() && l.pos.cmple(hi).all()) else { continue };
            let n = put(c, p, s.clone());
            if n > 0 {
                c.edits().lv.loose[k].stack = s.with(s.count - n);
                break;
            }
        }
    }
    // 磨的时候飞碎屑
    if time % 5 == 2
        && let Some(s) = { let b = be(c, p); b.items[1].clone().or(b.items[0].clone()) }
    {
        let (sn, cs) = home(c, p).angle.to_radians().sin_cos();
        bits(c, s.id, mid + DVec3::new(sn as f64, 1.0, cs as f64), 5);
    }
    if time % 25 == 0 {
        let pitch = c.random_float() * 0.2 + 0.9;
        sound(c, p, "kaleidoscope_cookery:block.millstone", 0.5, pitch);
    }
    if full(c) {
        return;
    }
    let b = be(c, p);
    b.data[0] = b.data[0].saturating_sub(1);
    if b.data[0] > 0 {
        return;
    }
    let Some(input) = b.items[0].take() else { return };
    match single(Tool::Millstone, input.id).and_then(|r| r.out()) {
        Some(out) => {
            // 每个原料出一份，堆进 4 格
            let max = modapi::building::sim::item::max_stack(out.id) as u32;
            let mut left = out.count as u32 * input.count as u32;
            for i in OUT {
                let n = left.min(max);
                b.items[i] = out.with(n as u8);
                left -= n;
            }
        }
        None => b.items[1] = Some(input),
    }
}

// ---- 漏斗 ----

/// 只有顶上能进料（`CapabilitiesRegistry` 的石磨）。
pub struct Hopper;

impl ItemHandler for Hopper {
    fn size(&self, _: &HandlerView) -> usize {
        1
    }

    fn get(&self, v: &HandlerView, _: usize) -> Slot {
        v.items().first().cloned().flatten()
    }

    fn is_valid(&self, _: &HandlerView, _: usize, s: &Stack) -> bool {
        single(Tool::Millstone, s.id).is_some()
    }

    fn insert(&self, h: &mut HandlerCtx, _: usize, s: &Stack, n: u32) -> u32 {
        let p = h.pos;
        put(&mut h.level(), p, Stack { count: n.min(s.count as u32) as u8, ..s.clone() }) as u32
    }

    fn extract(&self, _: &mut HandlerCtx, _: usize, _: &Stack, _: u32) -> u32 {
        0
    }
}

// ---- 拉磨的牲口 ----

/// 拴在哪台磨上、转到几度，跟着这只牲口存。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Yoke {
    pub mill: Option<[i32; 3]>,
    pub angle: f32,
}

static YOKE: OnceLock<AttachKey<Yoke>> = OnceLock::new();

/// 每种牲口拉一圈几刻（`datamap/millstone_bindable_data.json`；没写的 500）。
fn lap(name: &str) -> u16 {
    match name {
        "cow" | "sheep" => 400,
        _ => 500,
    }
}

/// 牲口踩上石磨就拴上，拴上了每刻拖着它绕石磨走一格半径 2 的圈（`MillstoneBlock.stepOn` 加 `MillstoneBlockEntity.tick`）。
fn drive(t: &mut LevelTick) {
    let Some(&key) = YOKE.get() else { return };
    let time = t.edits.lv.time;
    for m in t.mobs.list.iter_mut().filter(|m| m.alive()) {
        let y = m.get_data(key);
        if let Some(q) = y.mill.map(IVec3::from_array) {
            let id = t.edits.get(q);
            let ok = kind(id) == K::Mill && reg().is(id, "part", "center");
            let mid = q.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            if !ok || m.pos.distance_squared(mid) >= 25.0 || m.fall > 0.5 {
                m.set_data(key, Yoke { mill: None, ..y });
                if ok {
                    t.edits.entity(q).data[3] = 0;
                    data::<Home>(t.edits, q).angle = y.angle;
                }
                continue;
            }
            let speed = lap(m.kind.spec().name);
            let angle = (y.angle + 360.0 / speed as f32) % 360.0;
            let (s, k) = angle.to_radians().sin_cos();
            m.pos = mid + DVec3::new(2.0 * s as f64, 0.0, 2.0 * k as f64);
            m.vel = DVec3::ZERO;
            m.yaw = -angle - 90.0;
            m.head = m.yaw;
            m.set_data(key, Yoke { angle, ..y });
            t.edits.entity(q).data[3] = 1;
            let h = data::<Home>(t.edits, q);
            (h.speed, h.angle) = (speed, angle);
            continue;
        }
        if time % 5 != 4 || m.height() < 1.0 || !m.on_ground {
            continue;
        }
        let under = (m.pos - DVec3::new(0.0, 0.05, 0.0)).floor().as_ivec3();
        let id = t.edits.get(under);
        if kind(id) != K::Mill {
            continue;
        }
        let q = center(under, id);
        let b = t.edits.entity(q);
        if b.data[3] == 0 {
            b.data[3] = 1;
            let angle = data::<Home>(t.edits, q).angle;
            m.set_data(key, Yoke { mill: Some(q.to_array()), angle });
        }
    }
}

pub fn register(r: &mut Registrar) {
    let _ = YOKE.set(r.attachment("millstone", AttachmentType::builder(Yoke::default).serialize().build()));
    r.on_level_tick(drive);
}
