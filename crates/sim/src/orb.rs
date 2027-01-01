//! 经验球（26.3 `ExperienceOrb`，openspec 变更 experience-orbs，design.md D1、D2）。
//!
//! 照抄原版 26.3 net/minecraft/world/entity/ExperienceOrb.java 和 Entity.java 里它用到的几段（`baseTick`、`move`、
//! `moveTowardsClosestSpace`、`unstuckIfPossible`）。受伤没有无敌时间，扣它自己的 `health`。

use crate::border::Bounds;
use crate::collide::{Aabb, Blocks, Ctx, collect, collide_with_shapes, no_collision, solid_boxes};
use crate::enchantment::Value;
use crate::enchantment_helper::{in_slot, repair_from_xp};
use crate::item::Slot;
use crate::level::{Level, roll_float};
use crate::mob::monster::EquipmentSlot;
use crate::place::Edits;
use glam::{DVec3, IVec3};
use world::blocks::reg;

/// 球的碰撞箱是 0.5 见方。
pub const SIZE: f64 = 0.5;

/// 放多久消失，刻。
pub const LIFE: i32 = 6000;

/// 眼睛离脚底多高（`EntityDimensions` 的默认：高的 0.85）。
const EYE: f64 = 0.425f32 as f64;

const GRAVITY: f64 = 0.03;

/// 多近才跟着玩家飞。
const FOLLOW: f64 = 8.0;

/// 副本收包和预测移动共用的碰撞查询上限，包含包围盒和边缘格。
pub fn safe_sweep(vel: DVec3) -> bool {
    vel.is_finite() && (vel.abs().ceil() + 5.0).element_product() <= 32768.0
}

/// 拆成哪几种大小（`ExperienceOrb.getExperienceValue`）。
const VALUES: [i32; 11] = [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];

/// 一个经验球。`count` 个 `value` 点的叠在一起，一次捡一个。
#[derive(Clone, Debug, PartialEq)]
pub struct Orb {
    pub pos: DVec3,
    pub old: DVec3,
    pub delta: DVec3,
    pub on_ground: bool,
    /// 捡一个得多少点。
    pub value: i32,
    /// 叠了几个；0 是没了，等这一刻末尾拿走。
    pub count: i32,
    pub age: i32,
    /// 挨打扣它，到 0 就没了。
    pub health: i32,
    /// 走过几刻（`tickCount`）。
    pub tick: u32,
    /// 还烧几刻（`remainingFireTicks`）。
    pub fire: i32,
    /// 正飞向哪个玩家。
    pub following: Option<u32>,
    /// 见 [`crate::object`]；生成时就编好，合并要看它除以 40 的余数。
    pub key: u32,
    /// 爆炸推过几次，通知跟踪器提前校正。不存盘。
    pub kicks: u32,
    /// 下一步位移乘几（`stuckSpeedMultiplier`）。
    stuck: Option<DVec3>,
}

/// 球会跟着飞的玩家，不含旁观的。
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub id: u32,
    /// 脚底。
    pub pos: DVec3,
    /// 眼睛离脚底多高。
    pub eye: f64,
    pub alive: bool,
}

/// 碰箱压着哪些格（`Entity.checkInsideBlocks` 的范围）。
pub(crate) fn cells(b: &Aabb, skin: f64) -> impl Iterator<Item = IVec3> + use<> {
    let b = b.deflate(skin);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec3::new(x, y, z))))
}

fn block(w: &impl Blocks, p: IVec3) -> world::BlockId {
    w.block(p.x, p.y, p.z)
}

/// 整格都挡（`isCollisionShapeFullBlock`）。
fn full(w: &impl Blocks, p: IVec3) -> bool {
    matches!(solid_boxes(block(w, p)), [b] if *b == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
}

/// 玩家碰了一个球（`ClientboundTakeItemEntityPacket`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    /// 球的 [`Orb::key`]。
    pub key: u32,
    /// 玩家编号。
    pub by: u32,
}

#[derive(Default)]
struct Contact {
    flame: f32,
    cactus: bool,
    lava: bool,
    water: bool,
}

/// 一刻内所有副本复用同一对缓冲。
#[derive(Default)]
pub struct ReplayScratch {
    boxes: Vec<Aabb>,
    hits: Vec<(f64, IVec3)>,
}

impl Orb {
    pub fn new(pos: DVec3, delta: DVec3, value: i32) -> Self {
        Self { pos, old: pos, delta, on_ground: false, value, count: 1, age: 0, health: 5, tick: 0, fire: 0, following: None, key: 0, kicks: 0, stuck: None }
    }

    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, SIZE, SIZE)
    }

    /// 还在不在：捡完、并走、受伤没了、到点了的都不在。
    pub fn here(&self) -> bool {
        self.count > 0
    }

    /// `hurtServer`：血是整数，扣完取整。
    pub fn hurt(&mut self, damage: f32) {
        if !self.here() {
            return;
        }
        self.health = (self.health as f32 - damage) as i32;
        if self.health <= 0 {
            self.count = 0;
        }
    }

    fn can_merge(&self, key: u32, value: i32) -> bool {
        self.here() && self.value == value && self.key.abs_diff(key) % 40 == 0
    }

    /// 副本自己走一刻：不合并、不受伤、不消失，这些由服务端说。
    pub fn replay(&mut self, w: &impl Blocks, border: &Bounds, players: &[Near], scratch: &mut ReplayScratch) {
        self.old = self.pos;
        if !w.column_loaded(self.pos.x.floor() as i32, self.pos.z.floor() as i32) {
            return;
        }
        // 出现的那一刻由副本跳过。
        self.tick = self.tick.wrapping_add(1);
        self.pushed(w);
        let (below, fall) = self.fly(w, border, players, None, &mut scratch.boxes);
        self.touch(w, &mut scratch.hits);
        self.finish_move(below, fall);
    }

    /// 被水流、岩浆流推（`Entity.updateFluidInteraction`；不是玩家的推力先归一）。
    fn pushed(&mut self, w: &impl Blocks) {
        let b = self.bbox().deflate(0.001);
        let get = |p: IVec3| block(w, p);
        // 水、岩浆：流向加起来，泡了多深
        let mut push = [(DVec3::ZERO, 0.0f64); 2];
        for p in cells(&self.bbox(), 0.001) {
            let Some(f) = crate::fluid::fluid_of(get(p)) else { continue };
            let top = p.y as f64 + crate::fluid::height(&get, p) as f64;
            if top < b.min.y {
                continue;
            }
            let s = match (f.water(), f.lava()) {
                (true, _) => &mut push[0],
                (_, true) => &mut push[1],
                _ => continue,
            };
            s.1 = s.1.max(top - self.pos.y);
            s.0 += crate::fluid::flow(&get, p) * if s.1 < 0.4 { s.1 } else { 1.0 };
        }
        for ((v, _), scale) in push.into_iter().zip([0.014, 0.007 / 3.0]) {
            if v.length_squared() < 1.0e-5 {
                continue;
            }
            let mut v = v.normalize() * scale;
            if self.delta.x.abs() < 0.003 && self.delta.z.abs() < 0.003 && v.length() < 0.0045 {
                v = v.normalize() * 0.0045;
            }
            self.delta += v;
        }
    }

    fn eye_in_water(&self, w: &impl Blocks) -> bool {
        let eye = self.pos + DVec3::Y * EYE;
        let p = eye.floor().as_ivec3();
        crate::fluid::fluid_of(block(w, p)).is_some_and(|f| f.water()) && eye.y < p.y as f64 + crate::fluid::height(&|q| block(w, q), p) as f64
    }

    /// `followNearbyPlayer`。
    fn follow(&mut self, players: &[Near]) {
        let far = |p: &Near| p.pos.distance_squared(self.pos);
        let old = self.following.and_then(|id| players.iter().find(|p| p.id == id)).filter(|p| far(p) <= FOLLOW * FOLLOW);
        // 最近的那个死了就谁也不跟，不去找第二近的
        let to = old.or_else(|| players.iter().filter(|p| far(p) < FOLLOW * FOLLOW).min_by(|a, b| far(a).total_cmp(&far(b)).then_with(|| a.id.cmp(&b.id))).filter(|p| p.alive));
        self.following = to.map(|p| p.id);
        self.pull(to);
    }

    // 晚加入时最近者可能已经不是球的目标。副本只按服务端选定的人加速，不用上刻生命值重选。
    fn follow_replica(&mut self, players: &[Near]) {
        // 传送前后的玩家位置与球可能分两次到达；超距就等位置对齐，不改服务端指定的编号。
        let target = self.following.and_then(|id| players.iter().find(|p| p.id == id));
        self.pull(target.filter(|p| p.pos.distance_squared(self.pos) <= FOLLOW * FOLLOW));
    }

    fn pull(&mut self, to: Option<&Near>) {
        if let Some(p) = to {
            let d = p.pos + DVec3::Y * (p.eye / 2.0) - self.pos;
            let power = 1.0 - d.length() / FOLLOW;
            self.delta += d.normalize_or_zero() * (power * power * 0.1);
        }
    }

    /// `moveTowardsClosestSpace`：卡在方块里时往最近的空处挤。
    fn squeeze(&mut self, w: &impl Blocks, dice: &mut u64) {
        let c = self.pos + DVec3::Y * (SIZE / 2.0);
        let p = c.floor().as_ivec3();
        let d = c - p.as_dvec3();
        // 北、南、西、东、上；都堵着就往上
        let ways = [(IVec3::NEG_Z, d.z), (IVec3::Z, 1.0 - d.z), (IVec3::NEG_X, d.x), (IVec3::X, 1.0 - d.x), (IVec3::Y, 1.0 - d.y)];
        let mut best = (IVec3::Y, f64::MAX);
        for way in ways {
            if way.1 < best.1 && !full(w, p + way.0) {
                best = way;
            }
        }
        let speed = (roll_float(dice) * 0.2 + 0.1) as f64;
        let way = best.0.as_dvec3();
        self.delta = self.delta * 0.75 * (DVec3::ONE - way.abs()) + way * speed;
    }

    /// 两次收集碰撞盒前都按 shift 实际要用的位移复核，细雪会放大竖直分量。
    fn sweep(&mut self, replica: bool) -> DVec3 {
        let step = self.delta * self.stuck.unwrap_or(DVec3::ONE);
        if replica && !safe_sweep(step) {
            self.delta = DVec3::ZERO;
            self.stuck = None;
            return DVec3::ZERO;
        }
        step
    }

    /// `ExperienceOrb.tick` 去掉合并、消失的部分。`dice` 只有服务端有：岩浆里往哪边蹦、卡住了往外挤。
    fn fly(&mut self, w: &impl Blocks, border: &Bounds, players: &[Near], mut dice: Option<&mut u64>, boxes: &mut Vec<Aabb>) -> (world::BlockId, f64) {
        let water = self.eye_in_water(w);
        let lava = crate::fluid::fluid_of(block(w, self.pos.floor().as_ivec3())).is_some_and(|f| f.lava());
        if water {
            let drag = f64::from(0.99f32);
            self.delta = DVec3::new(self.delta.x * drag, (self.delta.y + f64::from(5.0e-4f32)).min(f64::from(0.06f32)), self.delta.z * drag);
        } else {
            self.delta.y -= GRAVITY;
        }
        if lava {
            let mut side = || dice.as_deref_mut().map_or(0.0, |d| ((roll_float(d) - roll_float(d)) * 0.2) as f64);
            self.delta = DVec3::new(side(), f64::from(0.2f32), side());
        }
        if dice.is_some() {
            self.follow(players);
        } else {
            self.follow_replica(players);
            if !safe_sweep(self.delta) {
                self.delta = DVec3::ZERO;
            }
        }
        // 移动扫过的区域包含起点，通常查一次就能同时判定起点有没有卡住和这一步怎么碰撞。
        let bb = self.bbox();
        let replica = dice.is_none();
        let mut reach = bb.expand_towards(self.sweep(replica));
        collect(w, &reach, Ctx::default(), boxes);
        let colliding = boxes.iter().any(|b| b.intersects(&bb));
        if colliding && !water && !lava {
            self.delta.y += GRAVITY;
        }
        if let Some(dice) = dice
            && self.following.is_none()
            && colliding
            && !no_collision(w, &self.bbox().offset(self.delta), Ctx::default())
        {
            self.squeeze(w, dice);
        }
        if colliding {
            reach = bb.expand_towards(self.sweep(replica));
            collect(w, &reach, Ctx::default(), boxes);
        }
        let fall = self.delta.y;
        border.walls(self.pos, &reach, boxes);
        (self.shift(w, boxes), fall)
    }

    /// 接触方块的效果结算完再减速、反弹。
    fn finish_move(&mut self, below: world::BlockId, fall: f64) {
        let mut drag = 0.98f32;
        if self.on_ground {
            drag *= reg().block(below).friction as f32;
        }
        self.delta *= f64::from(drag);
        if self.on_ground && fall < -GRAVITY {
            self.delta.y = -fall * 0.4;
        }
    }

    /// 踩着的那一格（`getBlockPosBelowThatAffectsMyMovement`）。
    fn under(&self, boxes: &[Aabb], went: DVec3) -> IVec3 {
        let below = (self.pos - DVec3::Y * f64::from(0.999_999f32)).floor().as_ivec3();
        if !self.on_ground {
            return below;
        }
        // findSupportingBlock：脚下薄片碰到的方块里选中心最近的，平局按 Y、Z、X 取大。
        // 刚跨出边沿时还要看水平移动前的支撑。复用本次扫过的碰撞盒。
        let support = |pos: DVec3| {
            let foot = Aabb::at_feet(pos - DVec3::Y * 1e-6, SIZE, 1e-6);
            let dist = |p: &IVec3| (p.as_dvec3() + 0.5).distance_squared(self.pos);
            boxes.iter().filter(|b| b.intersects(&foot)).map(|b| b.center().floor().as_ivec3()).min_by(|a, b| {
                dist(a).total_cmp(&dist(b)).then_with(|| (b.y, b.z, b.x).cmp(&(a.y, a.z, a.x)))
            })
        };
        support(self.pos).or_else(|| support(self.pos - went.with_y(0.0))).map_or(below, |p| IVec3::new(p.x, below.y, p.z))
    }

    /// `Entity.move`；返回决定移动速度和摩擦的方块。
    fn shift(&mut self, w: &impl Blocks, boxes: &[Aabb]) -> world::BlockId {
        let mut want = self.delta;
        if let Some(k) = self.stuck.take() {
            want *= k;
            self.delta = DVec3::ZERO;
        }
        let bb = self.bbox();
        let went = collide_with_shapes(want, &bb, boxes);
        self.pos += went;
        let hit = |a: f64, b: f64| (a - b).abs() >= 1.0e-5;
        if hit(want.x, went.x) {
            self.delta.x = 0.0;
        }
        if hit(want.z, went.z) {
            self.delta.z = 0.0;
        }
        let landed = want.y != went.y && want.y < 0.0;
        if want.y != went.y {
            self.delta.y = 0.0;
        }
        self.on_ground = landed;
        // `getBlockSpeedFactor`
        let at = reg().block(block(w, self.pos.floor().as_ivec3()));
        let below = block(w, self.under(boxes, went));
        let k = if at.speed != 1.0 || matches!(at.name, "water" | "bubble_column") { at.speed } else { reg().block(below).speed };
        self.delta.x *= k as f64;
        self.delta.z *= k as f64;
        below
    }

    /// `checkInsideBlocks`：快速移动时也要算途中穿过的格子，同一格只算一次。
    fn touch(&mut self, w: &impl Blocks, hits: &mut Vec<(f64, IVec3)>) -> Contact {
        let mut contact = Contact::default();
        let end = self.bbox();
        let from = self.old;
        let to = self.pos;
        let mut visit = |p: IVec3| {
            let id = block(w, p);
            if id == world::AIR {
                return;
            }
            match reg().block(id).name {
                "fire" => contact.flame = contact.flame.max(1.0),
                "soul_fire" => contact.flame = contact.flame.max(2.0),
                "cactus" => contact.cactus = true,
                _ => {}
            }
            if let Some(f) = crate::fluid::fluid_of(id) {
                let lo = p.as_dvec3();
                let hi = lo + DVec3::new(1.0, crate::fluid::height(&|q| block(w, q), p) as f64, 1.0);
                if swept(lo, hi, from, to).is_some() {
                    contact.lava |= f.lava();
                    contact.water |= f.water();
                }
            }
            self.stuck = match reg().block(id).name {
                "cobweb" => Some(DVec3::new(0.25, 0.05, 0.25)),
                "powder_snow" => Some(DVec3::new(0.9, 1.5, 0.9)),
                _ if crate::behavior::any() => crate::behavior::of_state(id).and_then(|b| b.stuck_multiplier(id)).or(self.stuck),
                _ => self.stuck,
            };
        };
        let span = end.expand_towards(from - to);
        let inside = end.deflate(1e-5);
        let range = span.deflate(1e-5);
        if inside.min.floor() == range.min.floor() && inside.max.floor() == range.max.floor() {
            cells(&end, 1e-5).for_each(visit);
        } else {
            // 原版每刻最多沿途查 16 步，最后还检查终点。避免异常速度导致遍历巨大的包围盒。
            let stop = from + (to - from).clamp_length_max(16.0);
            let path = Aabb::at_feet(from, SIZE, SIZE).expand_towards(stop - from);
            hits.clear();
            for p in cells(&path, 1e-5) {
                let lo = p.as_dvec3();
                if let Some(t) = swept(lo, lo + 1.0, from, stop) {
                    hits.push((t, p));
                }
            }
            hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            for &(_, p) in hits.iter() {
                visit(p);
            }
            if from.distance_squared(to) > 256.0 {
                for p in cells(&end, 1e-5).filter(|p| !hits.iter().any(|h| h.1 == *p)) {
                    visit(p);
                }
            }
        }
        contact
    }
}

/// 把目标向外扩到球心刚好能碰到的位置，再求脚底中心线段的进入时刻。
fn swept(lo: DVec3, hi: DVec3, from: DVec3, to: DVec3) -> Option<f64> {
    let half = DVec3::new(SIZE / 2.0, 0.0, SIZE / 2.0);
    Aabb::new(lo - half - DVec3::Y * SIZE, hi + half).deflate(1e-5).ray(from, to)
}

/// 从 `free` 里挖掉 `cut`，剩下的切成几个箱子。
fn carve(free: Vec<Aabb>, cut: &Aabb) -> Vec<Aabb> {
    let mut out = Vec::new();
    for mut b in free {
        if !b.intersects(cut) {
            out.push(b);
            continue;
        }
        for ax in 0..3 {
            if b.min[ax] < cut.min[ax] {
                let mut low = b;
                low.max[ax] = cut.min[ax];
                out.push(low);
                b.min[ax] = cut.min[ax];
            }
            if b.max[ax] > cut.max[ax] {
                let mut high = b;
                high.min[ax] = cut.max[ax];
                out.push(high);
                b.max[ax] = cut.max[ax];
            }
        }
    }
    out
}

/// `unstuckIfPossible`：刚生成就卡在方块里的，中心在 `SIZE` 见方里挪到最近的空处；没有空处就不动。
fn unstick(w: &impl Blocks, border: &Bounds, orb: &mut Orb) {
    if no_collision(w, &orb.bbox(), Ctx::default()) {
        return;
    }
    let half = DVec3::splat(SIZE / 2.0);
    let center = orb.pos + DVec3::Y * (SIZE / 2.0);
    let allowed = Aabb::new(center - half, center + half);
    let mut boxes = Vec::new();
    collect(w, &allowed.inflate(DVec3::splat(SIZE)), Ctx::default(), &mut boxes);
    let mut free = vec![allowed];
    for b in boxes.iter().filter(|b| border.has_box(b)) {
        free = carve(free, &b.inflate(half));
    }
    let far = |p: &DVec3| p.distance_squared(center);
    if let Some(p) = free.iter().map(|b| center.clamp(b.min, b.max)).min_by(|a, b| far(a).total_cmp(&far(b))) {
        orb.pos = p - DVec3::Y * (SIZE / 2.0);
        orb.old = orb.pos;
    }
}

/// 一次给出很多个最大档经验球时，只扫一遍旧球，之后只看刚脱困的新球。
struct LargeAward {
    start: usize,
    scanned: usize,
    first: [usize; 40],
}

impl LargeAward {
    fn index(amount: i32, start: usize) -> Option<Self> {
        (amount >= VALUES[0] * 40).then(|| Self { start, scanned: 0, first: [usize::MAX; 40] })
    }
}

impl Level {
    /// 放一个球进世界，编上号。
    pub fn add_orb(&mut self, mut orb: Orb) {
        orb.key = self.objects.next();
        self.orbs.push(orb);
    }

    /// 繁殖的球不拆、不并，和其他新球一样带初速度、尝试脱困。
    pub fn spawn_orb(&mut self, w: &impl Blocks, pos: DVec3, value: i32) {
        let mut o = self.new_orb(pos, DVec3::ZERO, value);
        unstick(w, &self.border.bounds(), &mut o);
        self.add_orb(o);
    }

    fn new_orb(&mut self, pos: DVec3, dir: DVec3, value: i32) -> Orb {
        // nextDouble 用 53 位，不能把 nextFloat 扩成 double。
        let mut r = || {
            let high = self.random() >> 6;
            let low = self.random() >> 5;
            ((u64::from(high) << 27) | u64::from(low)) as f64 / (1u64 << 53) as f64
        };
        let mut v = DVec3::new((r() * 0.2 - 0.1) * 2.0, r() * 0.2 * 2.0, (r() * 0.2 - 0.1) * 2.0);
        if dir.dot(v) < 0.0 {
            v = -v;
        }
        Orb::new(pos + dir.normalize_or_zero() * (SIZE * 0.5), v, value)
    }

    /// 在 `pos` 给出 `amount` 点经验，拆成几个球（`ExperienceOrb.award`）。
    pub fn award(&mut self, w: &impl Blocks, pos: DVec3, amount: i32) {
        self.award_toward(w, pos, DVec3::ZERO, amount);
    }

    /// 同上，球大致往 `dir` 那边飞（`awardWithDirection`）；`dir` 是零就不管。
    pub fn award_toward(&mut self, w: &impl Blocks, pos: DVec3, dir: DVec3, mut amount: i32) {
        let border = self.border.bounds();
        let mut index = LargeAward::index(amount, self.orbs.len());
        while let Some(mut o) = self.next_orb(pos, dir, &mut amount, &mut index, |p| w.column_loaded(p.x, p.z)) {
            unstick(w, &border, &mut o);
            self.add_orb(o);
        }
    }

    /// 用 `recipe` 烧成 `n` 次该给几点，小数按几率进一（`AbstractFurnaceBlockEntity.createExperience`）；没有这条配方是 None。
    pub fn smelt_xp(&mut self, recipe: &str, n: i32) -> Option<i32> {
        let all = n as f32 * crate::rules::rules().cook_xp(recipe)?;
        if !(0.0..i32::MAX as f32).contains(&all) {
            world::log::warn(format!("烧炼配方 {recipe} 的累计经验超出范围，跳过"));
            return None;
        }
        let part = all - all.floor();
        let more = part != 0.0 && self.float() < part;
        Some((all.floor() as i32).saturating_add(more as i32))
    }

    /// `ExperienceOrb.repairPlayerItems`：`amount` 点经验先修装备着的、有经验修补的，返回剩几点。
    /// `gear` 按 [`EquipmentSlot::ALL`] 排。
    pub fn repair_with_xp(&mut self, mut gear: [&mut Slot; 6], mut amount: i32) -> i32 {
        let all = self.enchantments.clone();
        if all.is_empty() {
            return amount;
        }
        loop {
            // `getRandomItemWith`：一件上有几种这样的附魔就算几份
            let mut found = Vec::new();
            for (k, slot) in EquipmentSlot::ALL.into_iter().enumerate() {
                let Some(s) = gear[k].as_ref().filter(|s| s.damaged()) else { continue };
                found.extend(in_slot(s, &all, slot).iter().filter(|h| h.enchantment.works.has(Value::RepairWithXp)).map(|_| k));
            }
            if found.is_empty() {
                return amount;
            }
            let Some(s) = gear[found[self.int(found.len() as i32) as usize]].as_mut() else { return amount };
            let able = repair_from_xp(s, &all, &mut || roll_float(self.dice()), amount);
            let repair = able.min(s.damage as i32);
            if repair <= 0 {
                return 0;
            }
            s.damage -= repair as u16;
            amount = amount.wrapping_sub(repair.wrapping_mul(amount) / able);
            if amount <= 0 {
                return 0;
            }
        }
    }

    /// 先并进旁边已有的，遇到新球就让调用者脱困再放进世界，下一次合并看脱困后的位置。
    fn next_orb(&mut self, pos: DVec3, dir: DVec3, amount: &mut i32, index: &mut Option<LargeAward>, loaded: impl Fn(IVec3) -> bool) -> Option<Orb> {
        while let Some(&value) = VALUES.iter().find(|v| **v <= *amount) {
            *amount -= value;
            // `tryMergeToExisting`
            let around = Aabb::new(pos - 0.5, pos + 0.5);
            let key = self.int(40) as u32;
            let near = |o: &Orb| o.bbox().intersects(&around) && loaded(o.pos.floor().as_ivec3());
            let found = if let Some(cache) = index.as_mut().filter(|_| value == VALUES[0]) {
                for (i, o) in self.orbs.iter().enumerate().skip(cache.scanned) {
                    // 同一笔新发的球可以相互叠放；未加载列里原有的球仍然冻结。
                    if o.here() && o.value == value && (i >= cache.start || near(o)) {
                        let slot = &mut cache.first[(o.key % 40) as usize];
                        *slot = (*slot).min(i);
                    }
                }
                cache.scanned = self.orbs.len();
                self.orbs.get_mut(cache.first[key as usize])
            } else {
                self.orbs.iter_mut().find(|o| o.can_merge(key, value) && near(o))
            };
            if let Some(o) = found {
                o.count = o.count.saturating_add(1);
                o.age = 0;
                continue;
            }
            return Some(self.new_orb(pos, dir, value));
        }
        None
    }
}

impl Edits<'_> {
    /// 见 [`Level::award`]。
    pub fn award(&mut self, pos: DVec3, mut amount: i32) {
        if self.lv.client_side {
            return;
        }
        let border = self.lv.border.bounds();
        let mut index = LargeAward::index(amount, self.lv.orbs.len());
        while let Some(mut o) = self.lv.next_orb(pos, DVec3::ZERO, &mut amount, &mut index, |p| self.world.loaded(p.x >> 4, p.z >> 4)) {
            unstick(self, &border, &mut o);
            self.lv.add_orb(o);
        }
    }

    pub(crate) fn tick_orbs(&mut self) {
        if self.lv.orbs.is_empty() {
            return;
        }
        let near: Vec<Near> = self.lv.bodies.iter().filter(|b| b.is_player())
            .map(|b| Near { id: b.id, pos: b.bbox.feet(), eye: b.eye, alive: b.living })
            .chain(self.lv.dead_orb_targets.iter().copied()).collect();
        let border = self.lv.border.bounds();
        let mut list = std::mem::take(&mut self.lv.orbs);
        // 点数和编号余数这一刻不会变。只在有球扫描时建索引，组内仍按原顺序，位置读实时的。
        let mut groups = std::collections::HashMap::<(i32, u32), Vec<usize>>::new();
        let (mut boxes, mut hits) = (Vec::new(), Vec::new());
        for i in 0..list.len() {
            let mut o = list[i].clone();
            if !o.here() || !self.loaded_at(o.pos.floor().as_ivec3()) {
                continue;
            }
            o.old = o.pos;
            o.tick = o.tick.wrapping_add(1);
            o.pushed(self);
            self.smoulder(&mut o);
            if o.pos.y < self.height.void() {
                o.count = 0;
            }
            // `scanForMerges`：位置要到后面才变，先并后飞一样
            if o.here() && o.tick % 20 == 1 {
                let (around, key, value) = (o.bbox().inflate(DVec3::splat(0.5)), o.key, o.value);
                if groups.is_empty() {
                    for (j, q) in list.iter().enumerate() {
                        groups.entry((q.value, q.key % 40)).or_default().push(j);
                    }
                }
                for &j in &groups[&(value, key % 40)] {
                    let other = &mut list[j];
                    if j == i || !other.here() || !other.bbox().intersects(&around) || !self.loaded_at(other.pos.floor().as_ivec3()) {
                        continue;
                    }
                    o.count = o.count.saturating_add(other.count);
                    o.age = o.age.min(other.age);
                    other.count = 0;
                }
            }
            if o.here() {
                let mut dice = *self.lv.dice();
                let (below, fall) = o.fly(self, &border, &near, Some(&mut dice), &mut boxes);
                *self.lv.dice() = dice;
                let contact = o.touch(self, &mut hits);
                self.scorch(&mut o, contact);
                o.finish_move(below, fall);
                o.age = o.age.saturating_add(1);
                if o.age >= LIFE {
                    o.count = 0;
                }
            }
            list[i] = o;
        }
        list.retain(Orb::here);
        list.append(&mut self.lv.orbs);
        self.lv.orbs = list;
    }

    /// 身上着着火（`Entity.baseTick`）。
    fn smoulder(&mut self, o: &mut Orb) {
        if o.fire > 0 {
            if o.fire % 20 == 0 && (o.tick == 1 || !self.in_lava(o)) {
                o.hurt(1.0);
            }
            o.fire -= 1;
        }
    }

    fn in_lava(&self, o: &Orb) -> bool {
        self.in_fluid(o, |f| f.lava())
    }

    fn in_fluid(&self, o: &Orb, which: impl Fn(&crate::fluid::Fluid) -> bool) -> bool {
        cells(&o.bbox(), 0.001).any(|p| crate::fluid::fluid_of(self.get(p)).is_some_and(|f| which(&f)) && p.y as f64 + crate::fluid::height(&|q| self.get(q), p) as f64 > o.pos.y)
    }

    /// 碰到的方块伤它（`applyEffectsFromBlocks`）：岩浆、火、仙人掌；水和雨浇灭它。
    fn scorch(&mut self, o: &mut Orb, Contact { flame, cactus, lava, water }: Contact) {
        if flame > 0.0 {
            o.fire = o.fire.max(160);
            o.hurt(flame);
        }
        if cactus {
            o.hurt(1.0);
        }
        if lava {
            o.fire = o.fire.max(300);
            o.hurt(4.0);
            let pitch = 2.0 + self.float() * 0.4;
            self.lv.play_sound(o.pos, "entity.generic.burn", "ambient", 0.4, pitch);
        }
        let top = o.pos + DVec3::Y * SIZE;
        if o.fire > 0 && (water || self.raining_at(o.pos.floor().as_ivec3()) || self.raining_at(top.floor().as_ivec3())) {
            o.fire = 0;
            let pitch = 1.6 + (self.float() - self.float()) * 0.4;
            self.lv.play_sound(o.pos, "entity.generic.extinguish_fire", "ambient", 0.7, pitch);
        }
    }

    /// 爆炸、风爆推它，`hurts` 时还伤它（`ServerExplosion.hurtEntities`）。
    pub(crate) fn blast_orbs(&mut self, c: DVec3, power: f32, hurts: bool) {
        for i in 0..self.lv.orbs.len() {
            let o = &self.lv.orbs[i];
            if !crate::wind::reaches(c, power, o.pos) || !self.loaded_at(o.pos.floor().as_ivec3()) {
                continue;
            }
            let seen = self.seen_percent(c, &o.bbox());
            let k = (1.0 - o.pos.distance(c) / (power as f64 * 2.0)) * seen as f64;
            let push = crate::wind::push(c, power, o.pos, EYE, seen, 0.0);
            let o = &mut self.lv.orbs[i];
            if hurts {
                o.hurt(((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32);
            }
            if let Some(push) = push {
                o.delta += push;
                o.kicks = o.kicks.wrapping_add(1);
            }
        }
        self.lv.orbs.retain(Orb::here);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replica_limits_effective_powder_snow_sweep() {
        let snow = DVec3::new(0.9, 1.5, 0.9);
        let mut o = Orb::new(DVec3::ZERO, DVec3::splat(27.0), 1);
        o.stuck = Some(snow);
        assert!(safe_sweep(o.delta));
        assert!(!safe_sweep(o.delta * snow));
        assert_eq!(o.sweep(false), DVec3::splat(27.0) * snow);
        assert_eq!(o.sweep(true), DVec3::ZERO);
        assert_eq!((o.delta, o.stuck), (DVec3::ZERO, None));
        o.stuck = Some(snow);
        o.delta = DVec3::Y;
        assert_eq!(o.sweep(true), DVec3::Y * 1.5);
        assert_eq!(o.stuck, Some(snow));
    }

    /// 26.3 ExperienceOrb.java:156–175 只在新选目标时检查存活；两端等距时按编号消除列表顺序差别。
    #[test]
    fn late_replica_keeps_authoritative_target() {
        let mut o = Orb::new(DVec3::ZERO, DVec3::ZERO, 1);
        let near = Near { id: 1, pos: DVec3::X, eye: 1.62, alive: true };
        let old = Near { id: 2, pos: -DVec3::X * 3.0, eye: 1.62, alive: false };
        o.following = Some(old.id);
        o.follow_replica(&[near]);
        assert_eq!((o.following, o.delta), (Some(old.id), DVec3::ZERO));
        for pos in [DVec3::X * 80.0, DVec3::Y * 20_000_000.0] {
            o.follow_replica(&[near, Near { pos, ..old }]);
            assert_eq!((o.following, o.delta), (Some(old.id), DVec3::ZERO));
        }
        o.follow_replica(&[near, old]);
        assert!(o.delta.x < 0.0);
        let before = o.delta;
        o.following = None;
        o.follow_replica(&[near]);
        assert_eq!(o.delta, before);
    }

    #[test]
    fn nearest_and_cached_target() {
        let mut o = Orb::new(DVec3::ZERO, DVec3::ZERO, 1);
        let a = Near { id: 1, pos: DVec3::X, eye: 1.62, alive: false };
        let b = Near { id: 2, pos: DVec3::NEG_X * 2.0, eye: 1.62, alive: true };
        o.follow(&[b, a]);
        assert_eq!(o.following, None);
        let live = Near { alive: true, ..a };
        for pair in [[b, live], [live, b]] {
            o.following = None;
            o.follow(&pair.map(|p| Near { pos: p.pos.normalize(), ..p }));
            assert_eq!(o.following, Some(a.id));
        }
        o.follow(&[a, b]);
        assert_eq!(o.following, Some(a.id));
    }

    /// `getExperienceValue`：每一档刚好够、差一点。
    #[test]
    fn splits_by_the_vanilla_sizes() {
        let biggest = |n: i32| VALUES.iter().copied().find(|v| *v <= n);
        for (i, &v) in VALUES.iter().enumerate() {
            assert_eq!(biggest(v), Some(v));
            assert_eq!(biggest(v - 1), VALUES.get(i + 1).copied(), "{v} 差一点");
        }
    }

    /// 挖掉中间一块，剩下的不重叠、体积对得上、不碰挖掉的。
    #[test]
    fn carving_keeps_the_rest() {
        let volume = |b: &Aabb| (b.max - b.min).element_product();
        let cut = Aabb::new(DVec3::splat(0.25), DVec3::new(0.75, 2.0, 0.5));
        let left = carve(vec![Aabb::new(DVec3::ZERO, DVec3::ONE)], &cut);
        assert!((left.iter().map(volume).sum::<f64>() - (1.0 - 0.5 * 0.75 * 0.25)).abs() < 1e-12);
        for (i, a) in left.iter().enumerate() {
            assert!(!a.intersects(&cut));
            assert!(left[i + 1..].iter().all(|b| !a.intersects(b)));
        }
    }

    /// 血是整数，扣小数也往下取整。
    #[test]
    fn hurting_truncates() {
        let mut o = Orb::new(DVec3::ZERO, DVec3::ZERO, 1);
        o.hurt(0.5);
        assert_eq!((o.health, o.here()), (4, true));
        o.hurt(4.0);
        assert!(!o.here());
    }
}
