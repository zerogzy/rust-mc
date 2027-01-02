//! 流体怎么流（原版 FlowingFluid / WaterFluid / LavaFluid / LiquidBlock），桶、海绵、珊瑚。
//!
//! 流速、每格降几级、看多远找坑、能不能生成新的源按编号查流体表（`world::blocks::FluidDef`，mod-fluids design.md D3），
//! 模组流体照 NeoForge `BaseFlowingFluid`；只有水和岩浆才有的（岩浆碰水变石头、岩浆往上涨得慢、水灌进含水方块）按编号判断。

use crate::item::{Slot, Stack};
use crate::gamerules::Rule;
use crate::level::{Kind, kind};
use crate::place::{DOWN, Edits, HORIZONTAL, UP, base, on, vec, withb};
use glam::{DVec3, IVec3};
use std::collections::{HashSet, VecDeque};
use std::sync::LazyLock;
use world::blocks::{FluidDef, LAVA, WATER, fluid, flag, opposite, reg};
use world::{AIR, BlockId};

/// 一格流体：哪一种、多高（1..8）、是不是往下落的、是不是源头。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fluid {
    /// 编号（`State::liquid`）：1 水、2 岩浆，3 起是模组的。
    pub kind: u8,
    pub amount: u8,
    pub falling: bool,
    pub source: bool,
}

pub fn fluid_of(id: BlockId) -> Option<Fluid> {
    let s = reg().state(id);
    let f = s.fluid;
    (f != 0).then(|| Fluid { kind: s.liquid, amount: f & 15, falling: f & fluid::FALLING != 0, source: f & fluid::SOURCE != 0 })
}

/// 编号对应的流体。
fn def(kind: u8) -> &'static FluidDef {
    reg().fluid_def(kind)
}

fn drop_off(kind: u8) -> u8 {
    def(kind).props.level_decrease_per_block as u8
}

fn delay(kind: u8) -> u64 {
    def(kind).props.tick_rate as u64
}

impl Fluid {
    pub fn water(&self) -> bool {
        self.kind == WATER
    }

    pub fn lava(&self) -> bool {
        self.kind == LAVA
    }

    /// FluidState.createLegacyBlock。没有方块的流体是空气。
    fn block(&self) -> BlockId {
        let level = if self.source { 0 } else { 8 - self.amount.min(8) + if self.falling { 8 } else { 0 } };
        def(self.kind).state(level as u32).unwrap_or(AIR)
    }
}

/// 每种状态哪几面的碰撞形状是整面（按位）。
static FACES: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let r = reg();
    let full = |s: &[world::blocks::Box6], d: usize| {
        let a = d / 2;
        let (u, v) = [(1, 2), (0, 2), (0, 1)][a];
        (0..256).all(|i| {
            let (x, y) = (((i & 15) as f32 + 0.5) / 16.0, ((i >> 4) as f32 + 0.5) / 16.0);
            s.iter().any(|b| if d % 2 == 0 { b[a + 3] > 0.9999 } else { b[a] < 0.0001 } && x > b[u] && x < b[u + 3] && y > b[v] && y < b[v + 3])
        })
    };
    r.shapes.iter().map(|s| (0..6).fold(0, |m, d| m | (full(s, d) as u8) << d)).collect()
});

fn wall(id: BlockId, d: usize) -> bool {
    FACES[reg().state(id).collision as usize] >> d & 1 != 0
}

/// 能不能从 a 往 d 方向流进 b（中间没有整面挡着）。
fn passes(a: BlockId, b: BlockId, d: usize) -> bool {
    !wall(a, d) && !wall(b, opposite(d))
}

fn waterloggable(id: BlockId) -> bool {
    reg().block(id).has("waterlogged")
}

fn holds_any(id: BlockId) -> bool {
    id == AIR || kind(id) == Kind::Liquid || waterloggable(id) || reg().tag(id, "washed_away_by_fluids")
}

fn holds(id: BlockId, f: Fluid) -> bool {
    if waterloggable(id) {
        return f.water() && f.source && !on(id, "waterlogged") && !reg().is(id, "type", "double");
    }
    // 海草、海带本身就是水源
    id == AIR || kind(id) == Kind::Liquid || reg().state(id).fluid == 0
}

impl Edits<'_> {
    /// 过一个流速再流一步；`kind` 是流体编号。
    pub(crate) fn schedule_fluid(&mut self, p: IVec3, kind: u8) {
        self.lv.schedule(p, delay(kind), 0, true);
    }

    fn same_fluid(&self, p: IVec3, kind: u8) -> Option<Fluid> {
        fluid_of(self.get(p)).filter(|f| f.kind == kind)
    }

    /// LiquidBlock.shouldSpreadLiquid 的反面：岩浆碰到水变石头。
    pub(crate) fn lava_meets_water(&mut self, p: IVec3, id: BlockId) -> bool {
        if ![UP].iter().chain(&HORIZONTAL).any(|&d| self.water_at(p + vec(d))) {
            return false;
        }
        let source = fluid_of(id).is_some_and(|f| f.source);
        self.set(p, base(if source { "obsidian" } else { "cobblestone" }));
        self.fizz(p);
        true
    }

    fn fizz(&mut self, p: IVec3) {
        let (a, b) = (self.float(), self.float());
        self.lv.sound(p, "block.lava.extinguish", 0.5, 2.6 + (a - b) * 0.8);
        self.lv.puff("large_smoke", p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5), DVec3::new(0.5, 0.0, 0.5), 8);
    }

    fn new_liquid(&self, p: IVec3, id: BlockId, kind: u8) -> Option<Fluid> {
        let (mut high, mut sources) = (0, 0);
        for d in HORIZONTAL {
            let n = self.get(p + vec(d));
            if let Some(f) = fluid_of(n).filter(|f| f.kind == kind)
                && passes(id, n, d)
            {
                sources += f.source as u32;
                high = high.max(f.amount);
            }
        }
        // WaterFluid / LavaFluid.canConvertToSource 看规则，模组的流体看自己的类型
        let converts = match kind {
            WATER => self.lv.game_rules.on(Rule::WATER_SOURCE_CONVERSION),
            LAVA => self.lv.game_rules.on(Rule::LAVA_SOURCE_CONVERSION),
            _ => def(kind).ty.can_convert_to_source,
        };
        if sources >= 2 && converts {
            let below = self.get(p + vec(DOWN));
            if reg().state(below).flag(flag::BLOCKS_MOTION) || fluid_of(below).is_some_and(|f| f.kind == kind && f.source) {
                return Some(Fluid { kind, amount: 8, falling: false, source: true });
            }
        }
        let above = self.get(p + vec(UP));
        if fluid_of(above).is_some_and(|f| f.kind == kind) && passes(id, above, UP) {
            return Some(Fluid { kind, amount: 8, falling: true, source: false });
        }
        let amount = high.saturating_sub(drop_off(kind));
        (amount > 0).then_some(Fluid { kind, amount, falling: false, source: false })
    }

    pub(crate) fn tick_fluid(&mut self, p: IVec3) {
        let mut id = self.get(p);
        let Some(mut f) = fluid_of(id) else { return };
        if !f.source {
            match self.new_liquid(p, id, f.kind) {
                None => {
                    self.set(p, AIR);
                    return;
                }
                Some(n) if n != f => {
                    // 岩浆往上涨得慢
                    let mut delay = delay(f.kind);
                    if f.lava() && !f.falling && !n.falling && n.amount > f.amount && self.int(4) != 0 {
                        delay *= 4;
                    }
                    f = n;
                    id = n.block();
                    self.lv.schedule(p, delay, 0, true);
                    self.set(p, id);
                }
                _ => {}
            }
        }
        self.spread(p, id, f);
    }

    /// 这一格能不能往 d 方向流过去（不看流过去之后是什么）。
    fn may_pass(&self, id: BlockId, q: IVec3, d: usize, kind: u8) -> bool {
        // 未加载列读到的空气可能是还没有生成的石头，寻路和实际扩散都不往那里走。
        if !self.loaded_at(q) {
            return false;
        }
        let n = self.get(q);
        !fluid_of(n).is_some_and(|f| f.kind == kind && f.source) && holds_any(n) && passes(id, n, d)
    }

    /// FluidState.canBeReplacedWith：岩浆高到 4/9 时让给水（LavaFluid），别的只让给从上面落下来的另一种
    /// （WaterFluid、BaseFlowingFluid）。
    fn gives_way(&self, q: IVec3, new: Fluid, d: usize) -> bool {
        match fluid_of(self.get(q)) {
            None => true,
            Some(f) if f.lava() => f.amount as f32 / 9.0 >= 0.444_444_45 && new.water(),
            Some(f) => d == DOWN && new.kind != f.kind,
        }
    }

    fn spread(&mut self, p: IVec3, id: BlockId, f: Fluid) {
        let q = p + vec(DOWN);
        let below = self.get(q);
        if q.y >= self.height.min_y() && self.may_pass(id, q, DOWN, f.kind) {
            if let Some(n) = self.new_liquid(q, below, f.kind) {
                if self.gives_way(q, n, DOWN) && holds(below, n) {
                    self.spread_to(q, below, DOWN, n);
                    if HORIZONTAL.iter().filter(|&&d| self.same_fluid(p + vec(d), f.kind).is_some_and(|f| f.source)).count() >= 3 {
                        self.spread_sides(p, id, f);
                    }
                    return;
                }
            }
        }
        if f.source || !self.is_hole(p, id, f.kind) {
            self.spread_sides(p, id, f);
        }
    }

    fn is_hole(&self, p: IVec3, id: BlockId, kind: u8) -> bool {
        let below = self.get(p + vec(DOWN));
        p.y > self.height.min_y() && passes(id, below, DOWN) && (fluid_of(below).is_some_and(|f| f.kind == kind) || holds_any(below))
    }

    fn spread_sides(&mut self, p: IVec3, id: BlockId, f: Fluid) {
        let left = if f.falling { 7 } else { f.amount.saturating_sub(drop_off(f.kind)) };
        if left == 0 {
            return;
        }
        // 哪边离坑最近就往哪边流
        let (mut best, mut to) = (1000, Vec::new());
        for d in HORIZONTAL {
            let q = p + vec(d);
            if !self.may_pass(id, q, d, f.kind) {
                // 只记实际出口，不把寻路过程中探到的远处边界当成出口。
                if (p.x >> 4, p.z >> 4) != (q.x >> 4, q.z >> 4) && !self.loaded_at(q) {
                    self.lv.fluid_edges.entry((q.x >> 4, q.z >> 4)).or_default().insert(p.to_array());
                }
                continue;
            }
            let n = self.get(q);
            let Some(new) = self.new_liquid(q, n, f.kind) else { continue };
            if !holds(n, new) {
                continue;
            }
            let dist = if self.is_hole(q, n, f.kind) { 0 } else { self.slope(q, n, 1, opposite(d), f.kind) };
            if dist < best {
                to.clear();
            }
            if dist <= best {
                if self.gives_way(q, new, d) {
                    to.push((d, new));
                }
                best = dist;
            }
        }
        for (d, new) in to {
            let q = p + vec(d);
            let n = self.get(q);
            self.spread_to(q, n, d, new);
        }
    }

    fn slope(&self, p: IVec3, id: BlockId, pass: i32, from: usize, kind: u8) -> i32 {
        let mut low = 1000;
        for d in HORIZONTAL {
            let q = p + vec(d);
            if d == from || !self.may_pass(id, q, d, kind) {
                continue;
            }
            let n = self.get(q);
            if self.is_hole(q, n, kind) {
                return pass;
            }
            if pass < def(kind).props.slope_find_distance {
                low = low.min(self.slope(q, n, pass + 1, opposite(d), kind));
            }
        }
        low
    }

    fn spread_to(&mut self, p: IVec3, id: BlockId, d: usize, f: Fluid) {
        if f.lava() && d == DOWN && self.water_at(p) {
            if kind(id) == Kind::Liquid {
                self.set(p, base("stone"));
            }
            self.fizz(p);
            return;
        }
        if waterloggable(id) {
            self.waterlog(p, id);
            return;
        }
        if id != AIR && kind(id) != Kind::Liquid {
            if f.lava() {
                self.set(p, AIR);
                self.fizz(p);
            } else {
                self.destroy(p, id, None, true);
            }
        }
        self.set(p, f.block());
    }

    /// 往能含水的方块里灌水（营火、蜡烛会灭）。
    pub(crate) fn waterlog(&mut self, p: IVec3, id: BlockId) {
        let mut s = withb(id, "waterlogged", true);
        if matches!(kind(id), Kind::Campfire | Kind::Candle) && on(id, "lit") {
            s = withb(s, "lit", false);
            self.lv.sound(p, if kind(id) == Kind::Candle { "block.candle.extinguish" } else { "entity.generic.extinguish_fire" }, 1.0, 1.0);
        }
        self.set(p, s);
        self.schedule_fluid(p, WATER);
    }

    // ---------------- 桶 ----------------

    /// 从这一格舀起来，返回装满的桶。
    ///
    /// 没有登记桶的流体照 26.3 `BucketItem.use`：源先被 `pickupBlock` 拿掉，`getBucket()` 是空的所以没有换成桶、没有声音，返回 None。
    pub(crate) fn scoop(&mut self, p: IVec3) -> Slot {
        let id = self.get(p);
        let (bucket, sound, left) = if kind(id) == Kind::Liquid {
            let f = fluid_of(id).filter(|f| f.source)?;
            let d = def(f.kind);
            let Some(bucket) = d.bucket.and_then(|b| reg().item_of(b)) else {
                self.set(p, AIR);
                return None;
            };
            (bucket.name, d.ty.sound_fill.unwrap_or(""), AIR)
        } else if waterloggable(id) && on(id, "waterlogged") {
            ("water_bucket", "item.bucket.fill", withb(id, "waterlogged", false))
        } else if reg().block(id).name == "powder_snow" {
            ("powder_snow_bucket", "item.bucket.fill_powder_snow", AIR)
        } else {
            return None;
        };
        self.set(p, left);
        if left != AIR && !self.survives(left, p) {
            self.destroy(p, left, None, true);
        }
        if !sound.is_empty() {
            self.lv.sound(p, sound, 1.0, 1.0);
        }
        Stack::named(bucket, 1)
    }

    /// BucketItem.emptyContents：把桶里的倒进这一格。
    pub(crate) fn pour(&mut self, p: IVec3, bucket: &str) -> bool {
        let id = self.get(p);
        if bucket == "powder_snow_bucket" {
            if id != AIR && !reg().state(id).flag(flag::REPLACEABLE) {
                return false;
            }
            let s = base("powder_snow");
            self.set(p, s);
            self.lv.sound(p, "item.bucket.empty_powder_snow", 1.0, 1.0);
            return true;
        }
        // 模组流体的桶查表；其余只有 lava_bucket 是岩浆（和改成查表之前一样）
        let kind_of = reg().mod_bucket(bucket).unwrap_or(if bucket == "lava_bucket" { LAVA } else { WATER });
        let full = Fluid { kind: kind_of, amount: 8, falling: false, source: true };
        if full.block() == AIR {
            return false; // 没有方块的流体倒不出来
        }
        let sound = def(kind_of).ty.sound_empty.unwrap_or("item.bucket.empty");
        if full.water() && waterloggable(id) && holds(id, full) {
            self.waterlog(p, id);
            self.lv.sound(p, sound, 1.0, 1.0);
            return true;
        }
        let st = reg().state(id);
        let free = id == AIR || kind(id) == Kind::Liquid || st.flag(flag::REPLACEABLE) || reg().tag(id, "washed_away_by_fluids");
        if !free || waterloggable(id) {
            return false;
        }
        if id != AIR && kind(id) != Kind::Liquid {
            self.destroy(p, id, None, true);
        }
        self.set(p, full.block());
        self.lv.mark(p);
        self.lv.sound(p, sound, 1.0, 1.0);
        true
    }

    // ---------------- 海绵、珊瑚 ----------------

    /// SpongeBlock：6 步以内、最多 64 格水。
    pub(crate) fn soak(&mut self, p: IVec3) {
        let mut seen: HashSet<IVec3> = HashSet::from([p]);
        let mut q = VecDeque::from([(p, 0)]);
        let mut n = 0;
        while let Some((c, depth)) = q.pop_front() {
            if c != p {
                let id = self.get(c);
                if !self.water_at(c) {
                    continue;
                }
                if waterloggable(id) {
                    self.set(c, withb(id, "waterlogged", false));
                } else if kind(id) == Kind::Liquid {
                    self.set(c, AIR);
                } else {
                    for s in self.drops(c, id, None) {
                        self.pop(c, s);
                    }
                    self.set(c, AIR);
                }
                n += 1;
                if n >= 64 {
                    break;
                }
            }
            if depth < 6 {
                for d in 0..6 {
                    let t = c + vec(d);
                    if seen.insert(t) {
                        q.push_back((t, depth + 1));
                    }
                }
            }
        }
        if n > 0 {
            self.set(p, base("wet_sponge"));
            self.lv.sound(p, "block.sponge.absorb", 1.0, 1.0);
        }
    }

    pub(crate) fn coral_wet(&self, p: IVec3, id: BlockId) -> bool {
        on(id, "waterlogged") || (0..6).any(|d| self.water_at(p + vec(d)))
    }

    /// 水流往哪边推（FluidState.getFlow，没有归一化前的方向 × 1）。
    pub fn flow(&self, p: IVec3) -> DVec3 {
        flow(&|q| self.get(q), p)
    }
}

/// 自己的高度 0..1（上面还是同一种流体时 = 1）。
pub fn height(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> f32 {
    let Some(f) = fluid_of(get(p)) else { return 0.0 };
    if fluid_of(get(p + vec(UP))).is_some_and(|a| a.kind == f.kind) { 1.0 } else { f.amount as f32 / 9.0 }
}

/// FlowingFluid.getFlow。
pub fn flow(get: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> DVec3 {
    let Some(me) = fluid_of(get(p)) else { return DVec3::ZERO };
    let own = |f: &Fluid| f.amount as f32 / 9.0;
    let affects = |id: BlockId| fluid_of(id).is_none_or(|f| f.kind == me.kind);
    let mut v = DVec3::ZERO;
    for d in HORIZONTAL {
        let q = p + vec(d);
        let n = get(q);
        if !affects(n) {
            continue;
        }
        let h = fluid_of(n).map_or(0.0, |f| own(&f));
        let mut dist = 0.0;
        if h == 0.0 {
            if !reg().state(n).flag(flag::BLOCKS_MOTION) {
                let b = get(q + vec(DOWN));
                if affects(b) {
                    let h = fluid_of(b).map_or(0.0, |f| own(&f));
                    if h > 0.0 {
                        dist = own(&me) - (h - 0.888_888_9);
                    }
                }
            }
        } else {
            dist = own(&me) - h;
        }
        if dist != 0.0 {
            v += vec(d).as_dvec3() * dist as f64;
        }
    }
    if me.falling && HORIZONTAL.iter().any(|&d| solid_face(get, p + vec(d), d, me.kind) || solid_face(get, p + vec(d) + vec(UP), d, me.kind)) {
        v = v.normalize_or_zero() + DVec3::new(0.0, -6.0, 0.0);
    }
    v.normalize_or_zero()
}

fn solid_face(get: &dyn Fn(IVec3) -> BlockId, q: IVec3, d: usize, same: u8) -> bool {
    let n = get(q);
    !fluid_of(n).is_some_and(|f| f.kind == same) && !crate::level::is_ice(n) && reg().state(n).sturdy(opposite(d), world::blocks::Support::Full)
}
