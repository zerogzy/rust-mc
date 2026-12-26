//! 红石。按“电路图”的思路重写：红石线整张网一次算完（先找出连在一起的线，再从最强的电源往外传，每格弱 1），
//! 算完才通知用电的东西，所以没有原版逐格更新的顺序怪癖。
//!
//! 有意不保留的原版怪癖：半连接（活塞、发射器隔一格被激活）、红石火把烧断、一刻脉冲让黏性活塞丢下方块。
//!
//! 方向约定跟原版一样：`d` = 从用电的一方指向供电的一方。

use crate::item::{Slot, Stack};
use crate::level::{Event, Kind, kind, slots};
use crate::place::{DOWN, E, Edits, HORIZONTAL, N, S, UP, W, axis, ccw, cw, dir_named, facing_of, num, on, vec, with, withb};
use crate::rules::rules;
use glam::{DVec3, IVec3};
use std::collections::{BinaryHeap, HashMap};
use world::blocks::{DIR_NAMES, flag, opposite, reg};
use world::{AIR, BlockId};

/// 音符盒上面放头颅时的“乐器”。
const HEADS: [&str; 7] = ["zombie", "skeleton", "creeper", "dragon", "wither_skeleton", "piglin", "custom_head"];

fn conducts(id: BlockId) -> bool {
    reg().state(id).flag(flag::CONDUCTOR)
}

/// 拉杆、按钮：贴着的那面反方向（指向外面）。
fn out_of_wall(id: BlockId) -> usize {
    match reg().get(id, "face") {
        Some("floor") => UP,
        Some("ceiling") => DOWN,
        _ => facing_of(id),
    }
}

/// 一排格子的比较器读数（AbstractContainerMenu.getRedstoneSignalFromContainer）。
pub(crate) fn fullness<'a>(items: impl Iterator<Item = &'a Slot>) -> u8 {
    let (mut n, mut sum, mut any) = (0, 0.0f32, false);
    for s in items {
        n += 1;
        if let Some(s) = s {
            sum += s.count as f32 / s.max() as f32;
            any = true;
        }
    }
    if n == 0 { 0 } else { (sum / n as f32 * 14.0).floor() as u8 + any as u8 }
}

fn wood_kind(n: &str) -> &'static str {
    if n.starts_with("cherry") {
        "cherry_wood"
    } else if n.starts_with("bamboo") {
        "bamboo_wood"
    } else if n.contains("copper") {
        "copper"
    } else if n.starts_with("iron") {
        "iron"
    } else {
        "wooden"
    }
}

/// 门、活板门、栅栏门、按钮、压力板的声音名字前缀。
pub(crate) fn sound_set(id: BlockId) -> String {
    let n = reg().block(id).name;
    let w = wood_kind(n);
    match kind(id) {
        Kind::Door => format!("block.{w}_door"),
        Kind::Trapdoor => format!("block.{w}_trapdoor"),
        Kind::Gate if w == "wooden" => "block.fence_gate".into(),
        Kind::Gate => format!("block.{w}_fence_gate"),
        Kind::Button if n.contains("stone") => "block.stone_button".into(),
        Kind::Button => format!("block.{w}_button"),
        Kind::Weighted => "block.metal_pressure_plate".into(),
        _ if n.contains("stone") => "block.stone_pressure_plate".into(),
        _ => format!("block.{w}_pressure_plate"),
    }
}

/// 门、活板门、栅栏门打开 / 关上的声音：模组方块自己带的，没有就按方块名字算。
pub(crate) fn swing_sound(id: BlockId, open: bool) -> String {
    match crate::behavior::door_set(id) {
        Some(d) => if open { d.open } else { d.close }.into(),
        None => format!("{}.{}", sound_set(id), if open { "open" } else { "close" }),
    }
}

impl Edits<'_> {
    // ---------------- 谁在供电 ----------------

    fn weak(&self, id: BlockId, p: IVec3, d: usize) -> u8 {
        let lit = |b: bool| if b { 15 } else { 0 };
        match kind(id) {
            Kind::Wire => {
                if self.lv.wires_off || d == DOWN {
                    return 0;
                }
                let v = num(id, "power") as u8;
                if v > 0 && (d == UP || !reg().is(id, DIR_NAMES[opposite(d)], "none")) { v } else { 0 }
            }
            Kind::Torch => lit(on(id, "lit") && d != UP),
            Kind::WallTorch => lit(on(id, "lit") && d != facing_of(id)),
            Kind::Lever | Kind::Button | Kind::Plate | Kind::Hook | Kind::DetectorRail | Kind::Rod => lit(on(id, "powered")),
            Kind::Weighted | Kind::Daylight | Kind::Target | Kind::Sculk => num(id, "power") as u8,
            Kind::Calibrated if d != facing_of(id) => num(id, "power") as u8,
            Kind::Repeater | Kind::Observer => lit(on(id, "powered") && facing_of(id) == d),
            Kind::Comparator if facing_of(id) == d => self.lv.entities.get(&p).map_or(0, |b| b.data[0] as u8),
            Kind::RedstoneBlock => 15,
            Kind::TrappedChest => self.lv.entities.get(&p).map_or(0, |b| b.viewers.min(15)),
            Kind::Tech => self.ie_signal(p, id, d, false),
            _ => 0,
        }
    }

    fn strong(&self, id: BlockId, p: IVec3, d: usize) -> u8 {
        let yes = match kind(id) {
            Kind::Wire | Kind::Repeater | Kind::Comparator | Kind::Observer => true,
            Kind::Torch | Kind::WallTorch => d == DOWN,
            Kind::Lever | Kind::Button => out_of_wall(id) == d,
            Kind::Hook | Kind::Rod => facing_of(id) == d,
            Kind::Plate | Kind::Weighted | Kind::DetectorRail | Kind::TrappedChest | Kind::Sculk | Kind::Calibrated => d == UP,
            Kind::Tech => return self.ie_signal(p, id, d, true),
            _ => false,
        };
        if yes { self.weak(id, p, d) } else { 0 }
    }

    /// Level.getSignal：`p` 那一格往 `d` 的反方向给出多强。
    pub(crate) fn emitted(&self, p: IVec3, d: usize) -> u8 {
        let id = self.get(p);
        if id == AIR {
            return 0;
        }
        let s = self.weak(id, p, d);
        if s < 15 && conducts(id) {
            return (0..6).map(|k| self.strong(self.get(p + vec(k)), p + vec(k), k)).fold(s, u8::max);
        }
        s
    }

    /// 电压表读红石（MessageRequestRedstoneUpdate.buildData）：不是信号源 = None 且读贴着它的强信号（getDirectSignalTo，原版不显示）；
    /// 信号源：沉浸工程的探针、状态单元按频道读（overrideVoltmeterRead），计时器、红石断路器什么都不列，别的取各方向最强。
    pub fn voltmeter_redstone(&self, p: IVec3) -> Option<Result<u8, Vec<(usize, u8)>>> {
        use crate::tech::{Rs, Tk, tk};
        let id = self.get(p);
        if !reg().state(id).flag(flag::SIGNAL_SOURCE) {
            return None;
        }
        let v = |i: usize| self.lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.v[i]).clamp(0, 15) as u8;
        match tk(id) {
            Tk::Rs(Rs::Probe) => return Some(Err(vec![(crate::tech::ie::rs_rx(id), v(0)), (crate::tech::ie::rs_tx(id), v(4))])),
            Tk::Rs(Rs::Cell) => return Some(Err(vec![(crate::tech::ie::rs_rx(id), v(0))])),
            Tk::Rs(Rs::Timer) | Tk::Breaker { rs: true } => return Some(Err(Vec::new())),
            _ => {}
        }
        let power = reg().get(id, "power").and_then(|x| x.parse::<u8>().ok()).unwrap_or(0);
        Some(Ok((0..6).map(|d| self.weak(id, p, d)).fold(power, u8::max)))
    }

    /// 四周给这一格的最强信号。
    pub(crate) fn signal(&self, p: IVec3) -> u8 {
        (0..6).map(|d| self.emitted(p + vec(d), d)).max().unwrap_or(0)
    }

    pub fn powered(&self, p: IVec3) -> bool {
        (0..6).any(|d| self.emitted(p + vec(d), d) > 0)
    }

    /// 比较器能读的数。`dir` 是从这一格看比较器在哪边（模组方块的 `get_analog_output_signal` 要）。
    pub(crate) fn analog(&self, id: BlockId, p: IVec3, dir: usize) -> Option<u8> {
        if !reg().state(id).flag(flag::ANALOG) {
            return None;
        }
        let be = |q: IVec3| self.lv.entities.get(&q);
        Some(match kind(id) {
            Kind::Chest | Kind::TrappedChest => {
                let (a, b) = self.chest_halves(p, id);
                let empty = vec![None; 27];
                let get = |q: IVec3| be(q).map_or(&empty, |b| &b.items);
                match b {
                    Some(b) => fullness(get(a).iter().chain(get(b))),
                    None => fullness(get(a).iter()),
                }
            }
            Kind::Cake => 14 - num(id, "bites") as u8 * 2,
            Kind::CandleCake => 14,
            Kind::Composter => num(id, "level") as u8,
            Kind::Cauldron => match reg().block(id).name {
                "cauldron" => 0,
                "lava_cauldron" => 3,
                _ => num(id, "level") as u8,
            },
            Kind::Books => be(p).map_or(0, |b| b.data[0] as u8),
            Kind::Bulb => if on(id, "lit") { 15 } else { 0 },
            Kind::Beehive => num(id, "honey_level") as u8,
            Kind::Crafter => be(p).map_or(0, |b| (0..9).filter(|&i| b.items[i].is_some() || b.data[0] >> i & 1 != 0).count() as u8),
            Kind::Shelf => be(p).map_or(0, |b| (0..3).map(|i| (b.items[i].is_some() as u8) << i).sum()),
            Kind::Statue => ["standing", "sitting", "running", "star"].iter().position(|q| reg().is(id, "copper_golem_pose", q)).unwrap_or(0) as u8 + 1,
            Kind::Switch => on(id, "enabled") as u8,
            Kind::Doorbell => if on(id, "enabled") { 15 } else { 0 },
            Kind::FdFeast => num(id, "servings") as u8,
            Kind::FdPie => 4 - num(id, "bites") as u8,
            // 油壶 256 份、搪瓷盆 32 份：有就至少 1
            Kind::KcBite | Kind::KcBite2 | Kind::KcBite9 => (3u32.saturating_sub(num(id, "bites")) * 5) as u8,
            Kind::KcOilPot => be(p).map_or(0, |b| (b.data[0] as f64 / 256.0 * 14.0) as u8 + (b.data[0] > 0) as u8),
            Kind::KcBasin => (num(id, "oil_count") as f64 / 32.0 * 14.0) as u8 + (num(id, "oil_count") > 0) as u8,
            Kind::FdCompost => 8 - num(id, "composting") as u8,
            Kind::KgRack => be(p).map_or(0, |b| fullness(b.items.iter().take(crate::food::kg::RACK))),
            // 森罗酒馆 PressingTubBlock.getAnalogOutputSignal：液体量（mB，比较器封顶 15）
            Kind::KtTub => be(p).map_or(0, |b| b.data[0].min(15) as u8),
            Kind::Tech => self.ie_analog(p, id),
            Kind::IeMultiblock => self.mb_analog(p, id),
            Kind::Mod => crate::behavior::of_state(id).map_or(0, |b| b.get_analog_output_signal(&crate::capability::ComparatorCtx { e: self }, id, p, dir).min(15)),
            k if slots(k) > 0 => be(p).map_or(0, |b| fullness(b.items.iter())),
            _ => 0,
        })
    }

    // ---------------- 红石线 ----------------

    /// 从 `p` 能走到的别的线：(位置, p 的电能不能传给它)。
    fn wire_links(&self, p: IVec3, out: &mut Vec<(IVec3, bool)>) {
        out.clear();
        let wire = |q: IVec3| kind(self.get(q)) == Kind::Wire;
        let roof = conducts(self.get(p + vec(UP)));
        let floor = conducts(self.get(p + vec(DOWN)));
        for d in HORIZONTAL {
            let q = p + vec(d);
            let id = self.get(q);
            if kind(id) == Kind::Wire {
                out.push((q, true));
                continue;
            }
            // 上面一阶的线总能读到下面的；下面的要读上面的，中间那格得是实心的（玻璃、台阶只往上传）
            let (hi, lo) = (q + vec(UP), q + vec(DOWN));
            if !roof && wire(hi) {
                out.push((hi, true));
            }
            if !conducts(id) && wire(lo) {
                out.push((lo, floor));
            }
        }
    }

    pub(crate) fn update_wires(&mut self) {
        let mut todo = std::mem::take(&mut self.lv.wires);
        let mut net: Vec<IVec3> = Vec::new();
        let mut at: HashMap<IVec3, usize> = HashMap::new();
        let mut links = Vec::new();
        while let Some(p) = todo.pop() {
            if at.contains_key(&p) || kind(self.get(p)) != Kind::Wire || net.len() >= 8192 {
                continue;
            }
            at.insert(p, net.len());
            net.push(p);
            self.wire_links(p, &mut links);
            todo.extend(links.iter().map(|l| l.0));
        }
        // 每根线自己从外面拿到多少电
        self.lv.wires_off = true;
        let mut power: Vec<u8> = net.iter().map(|&p| self.signal(p)).collect();
        self.lv.wires_off = false;
        let mut heap: BinaryHeap<(u8, usize)> = power.iter().enumerate().filter(|x| *x.1 > 0).map(|(i, &v)| (v, i)).collect();
        while let Some((v, i)) = heap.pop() {
            if v < power[i] || v <= 1 {
                continue;
            }
            self.wire_links(net[i], &mut links);
            for &(q, gives) in &links {
                if let Some(&j) = at.get(&q)
                    && gives
                    && power[j] < v - 1
                {
                    power[j] = v - 1;
                    heap.push((v - 1, j));
                }
            }
        }
        let mut changed = Vec::new();
        for (i, &p) in net.iter().enumerate() {
            let id = self.get(p);
            if num(id, "power") as u8 != power[i] {
                self.put(p, with(id, "power", &power[i].to_string()));
                changed.push(p);
            }
        }
        // 全部写好以后再通知
        for p in changed {
            for d in 0..6 {
                let q = p + vec(d);
                let id = self.get(q);
                self.observe(q, id, opposite(d));
                self.mark_user(q, id);
                if conducts(id) {
                    for k in 0..6 {
                        let t = q + vec(k);
                        let id = self.get(t);
                        self.mark_user(t, id);
                    }
                }
            }
        }
    }

    fn mark_user(&mut self, p: IVec3, id: BlockId) {
        if !matches!(kind(id), Kind::Wire | Kind::Plain) {
            self.lv.mark(p);
        }
    }

    // ---------------- 中继器、比较器 ----------------

    fn diode_input(&self, p: IVec3, id: BlockId) -> u8 {
        let f = facing_of(id);
        let q = p + vec(f);
        let v = self.emitted(q, f);
        let n = self.get(q);
        if v < 15 && kind(n) == Kind::Wire { v.max(num(n, "power") as u8) } else { v }
    }

    /// 从侧面来的信号（SignalGetter.getControlInputSignal）。
    fn side_input(&self, p: IVec3, id: BlockId, only_diodes: bool) -> u8 {
        let f = facing_of(id);
        let one = |d: usize| {
            let q = p + vec(d);
            let n = self.get(q);
            match kind(n) {
                Kind::Repeater | Kind::Comparator => self.weak(n, q, d),
                _ if only_diodes => 0,
                Kind::RedstoneBlock => 15,
                Kind::Wire => num(n, "power") as u8,
                _ if reg().state(n).flag(flag::SIGNAL_SOURCE) => self.strong(n, q, d),
                _ => 0,
            }
        };
        one(cw(f)).max(one(ccw(f)))
    }

    fn comparator_input(&self, p: IVec3, id: BlockId) -> u8 {
        let v = self.diode_input(p, id);
        let f = facing_of(id);
        let q = p + vec(f);
        let n = self.get(q);
        if let Some(a) = self.analog(n, q, opposite(f)) {
            return a;
        }
        if v < 15 && conducts(n) {
            let q = q + vec(f);
            let framed = self.lv.frame_signal(q, f);
            return match self.analog(self.get(q), q, opposite(f)) {
                Some(a) => a.max(framed),
                None if framed > 0 => framed,
                None => v,
            };
        }
        v
    }

    fn comparator_output(&self, p: IVec3, id: BlockId) -> (u8, bool) {
        let (v, side) = (self.comparator_input(p, id), self.side_input(p, id, false));
        let sub = reg().is(id, "mode", "subtract");
        let out = match () {
            _ if v == 0 || side > v => 0,
            _ if sub => v - side,
            _ => v,
        };
        (out, v > 0 && (v > side || v == side && !sub))
    }

    /// 前面接着另一个没对着自己的二极管：优先算。
    fn diode_first(&self, p: IVec3, id: BlockId) -> bool {
        let back = opposite(facing_of(id));
        let n = self.get(p + vec(back));
        matches!(kind(n), Kind::Repeater | Kind::Comparator) && facing_of(n) != back
    }

    // ---------------- 邻居变了 ----------------

    pub(crate) fn neighbor_changed(&mut self, p: IVec3) {
        let id = self.get(p);
        if id == AIR {
            return;
        }
        let st = reg().state(id);
        let k = kind(id);
        if st.fluid != 0 {
            if st.lava() && k == Kind::Liquid && self.lava_meets_water(p, id) {
                return;
            }
            self.schedule_fluid(p, st.liquid);
        }
        if crate::behavior::overridden(id, crate::behavior::over::NEIGHBOR_CHANGED) {
            return self.mod_neighbor_changed(p, id);
        }
        self.vanilla_neighbor(p);
    }

    /// 原版和老模块的 [`Self::neighbor_changed`]（流体的刻除外）；模组子类的 `super.neighborChanged` 也走这里。
    pub(crate) fn vanilla_neighbor(&mut self, p: IVec3) {
        let id = self.get(p);
        match kind(id) {
            Kind::Plain | Kind::Liquid => {}
            Kind::Tech => self.ie_neighbor(p, id),
            Kind::IeSlope => self.slope_neighbor(p),
            Kind::Wire => self.lv.wires.push(p),
            Kind::Torch | Kind::WallTorch => {
                if on(id, "lit") == self.torch_off(p, id) {
                    self.lv.schedule(p, 2, 0, false);
                }
            }
            Kind::Repeater => {
                let locked = self.side_input(p, id, true) > 0;
                if locked != on(id, "locked") {
                    self.set(p, withb(id, "locked", locked));
                }
                let (is, want) = (on(id, "powered"), self.diode_input(p, id) > 0);
                if !locked && is != want {
                    let prio = if self.diode_first(p, id) { -3 } else if is { -2 } else { -1 };
                    self.lv.schedule(p, num(id, "delay") as u64 * 2, prio, false);
                }
            }
            Kind::Comparator => {
                let (out, want) = self.comparator_output(p, id);
                let old = self.entity(p).data[0] as u8;
                if out != old || want != on(id, "powered") {
                    let prio = if self.diode_first(p, id) { -1 } else { 0 };
                    self.lv.schedule(p, 2, prio, false);
                }
            }
            Kind::Lamp => {
                let lit = on(id, "lit");
                if lit != self.powered(p) {
                    if lit {
                        self.lv.schedule(p, 4, 0, false);
                    } else {
                        self.set(p, withb(id, "lit", true));
                    }
                }
            }
            Kind::Bulb => {
                let v = self.powered(p);
                if v != on(id, "powered") {
                    let mut s = id;
                    if v {
                        s = withb(s, "lit", !on(s, "lit"));
                        self.lv.sound(p, if on(s, "lit") { "block.copper_bulb.turn_on" } else { "block.copper_bulb.turn_off" }, 1.0, 1.0);
                    }
                    self.set(p, withb(s, "powered", v));
                }
            }
            Kind::Door => {
                let other = p + vec(if reg().is(id, "half", "lower") { UP } else { DOWN });
                let v = self.powered(p) || self.powered(other);
                if v != on(id, "powered") {
                    self.open_by_signal(p, id, v);
                }
            }
            Kind::Trapdoor | Kind::Gate => {
                let v = self.powered(p);
                if v != on(id, "powered") {
                    self.open_by_signal(p, id, v);
                }
            }
            Kind::Dispenser | Kind::Dropper | Kind::Crafter => {
                let v = self.powered(p);
                if v != on(id, "triggered") {
                    if v {
                        self.lv.schedule(p, 4, 0, false);
                    }
                    self.set(p, withb(id, "triggered", v));
                }
            }
            Kind::Hopper => {
                let v = !self.powered(p);
                if v != on(id, "enabled") {
                    self.set(p, withb(id, "enabled", v));
                }
            }
            Kind::Piston => self.check_piston(p, id),
            Kind::PistonHead => {
                let q = p + vec(opposite(facing_of(id)));
                let b = self.get(q);
                let ok = kind(b) == Kind::Piston && on(b, "extended") && facing_of(b) == facing_of(id) || kind(b) == Kind::Moving;
                if !ok {
                    self.set(p, AIR);
                }
            }
            Kind::PoweredRail => {
                let v = self.powered(p) || self.rail_signal(p, id, true, 0) || self.rail_signal(p, id, false, 0);
                if v != on(id, "powered") {
                    self.set(p, withb(id, "powered", v));
                    // 同一条线上高一阶低一阶的也要跟着重算
                    for d in HORIZONTAL {
                        self.lv.mark(p + vec(d) + vec(UP));
                        self.lv.mark(p + vec(d) + vec(DOWN));
                    }
                }
            }
            Kind::Tnt => {
                // TntBlock.neighborChanged：点着了才拿掉方块
                if self.powered(p) && self.prime(p, id, 80) {
                    self.set(p, AIR);
                }
            }
            Kind::Note => {
                let s = self.note_state(p, id);
                let v = self.powered(p);
                if v && !on(s, "powered") {
                    self.play_note(p, s);
                }
                let s = withb(s, "powered", v);
                if s != id {
                    self.set(p, s);
                }
            }
            Kind::Bell => {
                let v = self.powered(p);
                if v != on(id, "powered") {
                    if v {
                        self.lv.sound(p, "block.bell.use", 2.0, 1.0);
                        self.lv.events.push(crate::level::Event::Ring { pos: p, dir: facing_of(id) });
                    }
                    self.set(p, withb(id, "powered", v));
                }
            }
            Kind::Shelf => self.update_shelf(p, id),
            Kind::BigDripleaf => {
                if !reg().is(id, "tilt", "none") && self.powered(p) {
                    self.set(p, with(id, "tilt", "none"));
                }
            }
            Kind::Hook => self.update_hook(p, id),
            Kind::KcSpit => self.kc_spit_signal(p, id),
            Kind::KcTrash => self.kc_trash_signal(p, id),
            Kind::KtTap => self.kt_tap_signal(p, id),
            Kind::KtHolder | Kind::KtTilted | Kind::KtCircular | Kind::KtCellar => self.kt_storage_signal(p, id),
            Kind::KtIncense => self.kt_incense_signal(p, id),
            Kind::BcHook | Kind::BcBlock => self.bc_neighbor(p, id),
            Kind::Tripwire => self.wire_to_hooks(p),
            Kind::ConcretePowder if self.touches_water(p) => self.set(p, crate::level::concrete(id)),
            Kind::Falling | Kind::Dish | Kind::ConcretePowder | Kind::Anvil | Kind::KcSteamer => self.lv.schedule(p, 2, 0, false),
            Kind::Leaves => {
                if num(id, "distance") != self.leaf_distance(p) {
                    self.lv.schedule(p, 1, 0, false);
                }
            }
            Kind::Sponge => self.soak(p),
            Kind::Coral => {
                if !self.coral_wet(p, id) {
                    let t = 60 + self.int(40) as u64;
                    self.lv.schedule(p, t, 0, false);
                }
            }
            Kind::Fire => {
                if !self.fire_ok(p) {
                    self.set(p, AIR);
                } else {
                    let s = self.fire_state(p, num(id, "age"));
                    if s != id {
                        self.set(p, s);
                    }
                    let t = 30 + self.int(10) as u64;
                    self.lv.schedule(p, t, 0, false);
                }
            }
            _ => {}
        }
    }

    fn open_by_signal(&mut self, p: IVec3, id: BlockId, v: bool) {
        if v != on(id, "open") {
            let pitch = self.float() * 0.1 + 0.9;
            self.lv.sound(p, swing_sound(id, v), 1.0, pitch);
        }
        self.set(p, withb(withb(id, "powered", v), "open", v));
    }

    fn torch_off(&self, p: IVec3, id: BlockId) -> bool {
        let d = if kind(id) == Kind::WallTorch { opposite(facing_of(id)) } else { DOWN };
        self.emitted(p + vec(d), d) > 0
    }

    // ---------------- 到点了 ----------------

    /// 方块计划刻到点。`owner` 是排刻的方块（[`crate::level::Tick::owner`]）：记了方块的，这一格现在不是它就什么都不调
    /// （26.3 `LevelTicks.runCollectedTicks` 之前按 `state.is(tick.type())` 过滤）。
    pub(crate) fn block_tick(&mut self, p: IVec3, owner: u16) {
        let id = self.get(p);
        if owner < crate::level::TICK_UNKNOWN && world::blocks::reg().state(id).block != owner {
            return;
        }
        if crate::behavior::overridden(id, crate::behavior::over::TICK) {
            return self.mod_tick(p, id, owner);
        }
        match kind(id) {
            Kind::Mod => self.mod_tick(p, id, owner),
            Kind::KcTeapot => self.teapot_drip_fill(p),
            Kind::KtTap => self.kt_tap_done(p, id),
            Kind::Torch | Kind::WallTorch => {
                let off = self.torch_off(p, id);
                if on(id, "lit") == off {
                    self.set(p, withb(id, "lit", !off));
                }
            }
            Kind::Repeater => {
                if on(id, "locked") {
                    return;
                }
                let want = self.diode_input(p, id) > 0;
                if on(id, "powered") {
                    if !want {
                        self.set(p, withb(id, "powered", false));
                    }
                } else {
                    self.set(p, withb(id, "powered", true));
                    if !want {
                        self.lv.schedule(p, num(id, "delay") as u64 * 2, -2, false);
                    }
                }
            }
            Kind::Comparator => {
                let (out, want) = self.comparator_output(p, id);
                let old = std::mem::replace(&mut self.entity(p).data[0], out as u16) as u8;
                if on(id, "powered") != want {
                    self.set(p, withb(id, "powered", want));
                }
                if old != out {
                    let q = p + vec(opposite(facing_of(id)));
                    self.lv.mark(q);
                    for d in 0..6 {
                        self.lv.mark(q + vec(d));
                    }
                }
            }
            Kind::Lamp => {
                if on(id, "lit") && !self.powered(p) {
                    self.set(p, withb(id, "lit", false));
                }
            }
            Kind::Button => {
                if on(id, "powered") {
                    self.set(p, withb(id, "powered", false));
                    self.lv.sound(p, format!("{}.click_off", sound_set(id)), 1.0, 1.0);
                }
            }
            Kind::Plate | Kind::Weighted => self.check_plate(p, id, false),
            Kind::Tripwire => {
                if on(id, "powered") {
                    self.check_tripwire(p, id);
                }
            }
            Kind::Hook => self.update_hook(p, id),
            Kind::Observer => {
                if on(id, "powered") {
                    self.set(p, withb(id, "powered", false));
                } else {
                    self.set(p, withb(id, "powered", true));
                    self.lv.schedule(p, 2, 0, false);
                }
            }
            Kind::Target => {
                if num(id, "power") != 0 {
                    self.set(p, with(id, "power", "0"));
                }
            }
            Kind::Rod => self.set(p, withb(id, "powered", false)),
            Kind::Doorbell => self.set(p, withb(id, "enabled", false)),
            Kind::Toilet => self.flushed(p),
            Kind::Sculk | Kind::Calibrated => {
                if reg().is(id, "sculk_sensor_phase", "active") {
                    self.set(p, with(with(id, "sculk_sensor_phase", "cooldown"), "power", "0"));
                    self.lv.schedule(p, 10, 0, false);
                } else if reg().is(id, "sculk_sensor_phase", "cooldown") {
                    self.set(p, with(id, "sculk_sensor_phase", "inactive"));
                    self.lv.sound(p, "block.sculk_sensor.clicking_stop", 1.0, 1.0);
                }
            }
            Kind::Dispenser | Kind::Dropper => self.dispense(p, id),
            Kind::Crafter => {
                if on(id, "crafting") {
                    self.set(p, withb(id, "crafting", false));
                } else {
                    self.craft(p, id);
                }
            }
            Kind::BigDripleaf => {
                let next = match reg().get(id, "tilt") {
                    Some("unstable") if !self.powered(p) => Some(("partial", 10)),
                    Some("partial") if !self.powered(p) => Some(("full", 100)),
                    _ => None,
                };
                if let Some((t, d)) = next {
                    self.set(p, with(id, "tilt", t));
                    self.lv.schedule(p, d, 0, false);
                    self.lv.sound(p, "block.big_dripleaf.tilt_down", 1.0, 1.0);
                } else if !reg().is(id, "tilt", "none") {
                    self.set(p, with(id, "tilt", "none"));
                    self.lv.sound(p, "block.big_dripleaf.tilt_up", 1.0, 1.0);
                }
            }
            _ => self.grow_tick(p, id),
        }
    }

    // ---------------- 压力板、绊线 ----------------

    pub(crate) fn check_plate(&mut self, p: IVec3, id: BlockId, touched: bool) {
        let weighted = kind(id) == Kind::Weighted;
        let was = if weighted { num(id, "power") > 0 } else { on(id, "powered") };
        if touched && was {
            return;
        }
        let lo = p.as_dvec3() + DVec3::new(0.0625, 0.0, 0.0625);
        let bb = crate::Aabb::new(lo, lo + DVec3::new(0.875, 0.25, 0.875));
        let stone = reg().block(id).name.contains("stone");
        let mut n = self.lv.bodies.iter().filter(|b| (b.living || !stone) && b.bbox.intersects(&bb)).count();
        if !stone {
            n += self.lv.loose.iter().filter(|l| l.stack.is_some() && crate::Aabb::at_feet(l.pos, 0.25, 0.25).intersects(&bb)).count();
        }
        let (new, now, again) = if weighted {
            let max = if reg().block(id).name.starts_with("light") { 15 } else { 150 };
            let v = (n.min(max) as f32 / max as f32 * 15.0).ceil() as u32;
            (with(id, "power", &v.to_string()), v > 0, 10)
        } else {
            (withb(id, "powered", n > 0), n > 0, 20)
        };
        if new != id {
            self.set(p, new);
            if now != was {
                self.lv.sound(p, format!("{}.click_{}", sound_set(id), if now { "on" } else { "off" }), 1.0, 1.0);
            }
        }
        if now {
            self.lv.schedule(p, again, 0, false);
        }
    }

    pub(crate) fn check_tripwire(&mut self, p: IVec3, id: BlockId) {
        let bb = crate::Aabb::new(p.as_dvec3(), p.as_dvec3() + DVec3::new(1.0, if on(id, "attached") { 0.15625 } else { 0.5 }, 1.0));
        let now = self.lv.bodies.iter().any(|b| b.bbox.intersects(&bb)) || self.lv.loose.iter().any(|l| l.stack.is_some() && crate::Aabb::at_feet(l.pos, 0.25, 0.25).intersects(&bb));
        if now != on(id, "powered") {
            self.set(p, withb(id, "powered", now));
            self.wire_to_hooks(p);
        }
        if now {
            self.lv.schedule(p, 10, 0, false);
        }
    }

    /// 绊线变了：顺着四个方向找绊线钩。
    fn wire_to_hooks(&mut self, p: IVec3) {
        for d in [S, W, N, E] {
            for i in 1..42 {
                let q = p + vec(d) * i;
                let n = self.get(q);
                match kind(n) {
                    Kind::Hook => {
                        if facing_of(n) == opposite(d) {
                            self.update_hook(q, n);
                        }
                        break;
                    }
                    Kind::Tripwire => {}
                    _ => break,
                }
            }
        }
    }

    /// TripWireHookBlock.calculateState：两头都是钩子、中间全是线才算接上；有线被碰到就通电。
    fn update_hook(&mut self, p: IVec3, id: BlockId) {
        let f = facing_of(id);
        let (mut far, mut whole, mut hit) = (0, true, false);
        for i in 1..42 {
            let n = self.get(p + vec(f) * i);
            match kind(n) {
                Kind::Hook => {
                    if facing_of(n) == opposite(f) {
                        far = i;
                    }
                    break;
                }
                Kind::Tripwire => {
                    whole &= !on(n, "disarmed");
                    hit |= !on(n, "disarmed") && on(n, "powered");
                }
                _ => whole = false,
            }
        }
        let attached = whole && far > 1;
        let powered = attached && hit;
        let (was_a, was_p) = (on(id, "attached"), on(id, "powered"));
        if attached == was_a && powered == was_p {
            return;
        }
        let state = |s: BlockId| withb(withb(s, "attached", attached), "powered", powered);
        self.set(p, state(id));
        if far > 0 {
            let q = p + vec(f) * far;
            let o = self.get(q);
            self.set(q, state(o));
        }
        if attached != was_a {
            for i in 1..far.max(1) {
                let q = p + vec(f) * i;
                let n = self.get(q);
                if kind(n) == Kind::Tripwire {
                    self.set(q, withb(n, "attached", attached));
                }
            }
        }
        let name = match (powered, was_p, attached, was_a) {
            (true, false, ..) => "block.tripwire.click_on",
            (false, true, ..) => "block.tripwire.click_off",
            (_, _, true, false) => "block.tripwire.attach",
            _ => "block.tripwire.detach",
        };
        self.lv.sound(p, name, 0.4, 0.6);
    }

    // ---------------- 动力铁轨 ----------------

    fn rail_signal(&self, p: IVec3, id: BlockId, forward: bool, depth: u32) -> bool {
        if depth >= 8 {
            return false;
        }
        let shape = reg().get(id, "shape").unwrap_or("");
        // forward 走的方向；up = 哪头高一格
        let (f, up) = match shape {
            "north_south" => (S, None),
            "east_west" => (W, None),
            s => {
                let u = dir_named(s.trim_start_matches("ascending_"));
                (if axis(u) == 0 { W } else { S }, Some(u))
            }
        };
        let d = if forward { f } else { opposite(f) };
        let climb = up == Some(d);
        let q = p + vec(d) + if climb { vec(UP) } else { IVec3::ZERO };
        let ok = |q: IVec3| {
            let n = self.get(q);
            if !reg().same_block(n, id) || !on(n, "powered") {
                return false;
            }
            let s = reg().get(n, "shape").unwrap_or("");
            let east = s == "east_west" || s.ends_with("_east") || s.ends_with("ascending_west");
            east == (axis(f) == 0) && (self.powered(q) || self.rail_signal(q, n, forward, depth + 1))
        };
        ok(q) || !climb && ok(q + vec(DOWN))
    }

    // ---------------- 音符盒 ----------------

    pub(crate) fn note_state(&self, p: IVec3, id: BlockId) -> BlockId {
        let r = reg();
        let above = r.block(self.get(p + vec(UP))).instrument;
        if HEADS.contains(&above) {
            return with(id, "instrument", above);
        }
        let below = r.block(self.get(p + vec(DOWN))).instrument;
        with(id, "instrument", if HEADS.contains(&below) { "harp" } else { below })
    }

    pub(crate) fn play_note(&mut self, p: IVec3, id: BlockId) {
        let ins = reg().get(id, "instrument").unwrap_or("harp");
        let head = HEADS.contains(&ins);
        if !head && self.get(p + vec(UP)) != AIR {
            return;
        }
        let note = num(id, "note");
        let pitch = if head { 1.0 } else { 2f32.powf((note as f32 - 12.0) / 12.0) };
        let name = if head { format!("block.note_block.imitate.{ins}") } else { format!("block.note_block.{ins}") };
        self.lv.sound(p, name, 3.0, pitch);
        if !head {
            self.lv.puff("note", p.as_dvec3() + DVec3::new(0.5, 1.2, 0.5), DVec3::splat(note as f64 / 24.0), 1);
        }
    }

    // ---------------- 箱子 ----------------

    /// 双箱子两半的位置，原版顺序：右半在前。
    pub fn chest_halves(&self, p: IVec3, id: BlockId) -> (IVec3, Option<IVec3>) {
        let Some(d) = Self::chest_dir(id) else { return (p, None) };
        let q = p + vec(d);
        let n = self.get(q);
        if !reg().same_block(n, id) || facing_of(n) != facing_of(id) {
            return (p, None);
        }
        if reg().is(id, "type", "right") { (p, Some(q)) } else { (q, Some(p)) }
    }

    /// 漏斗、投掷器能存取的格子：[(位置, 第几格)]。`side` = 从哪一面碰它。
    pub(crate) fn ports(&self, p: IVec3, side: usize) -> Vec<(IVec3, usize)> {
        let id = self.get(p);
        match kind(id) {
            Kind::Chest | Kind::TrappedChest => {
                let (a, b) = self.chest_halves(p, id);
                [Some(a), b].into_iter().flatten().flat_map(|q| (0..27).map(move |i| (q, i))).collect()
            }
            Kind::Furnace => match side {
                UP => vec![(p, 0)],
                DOWN => vec![(p, 2), (p, 1)],
                _ => vec![(p, 1)],
            },
            Kind::Cage => if side == DOWN { vec![(p, 1), (p, 2)] } else { vec![(p, 0)] },
            Kind::Crafter => {
                let off = self.lv.entities.get(&p).map_or(0, |b| b.data[0]);
                (0..9).filter(|i| off >> i & 1 == 0).map(|i| (p, i)).collect()
            }
            Kind::Freezer | Kind::Microwave => vec![(p, (side == DOWN) as usize)],
            Kind::Stove => (0..3).map(|i| (p, i + if side == DOWN { 3 } else { 0 })).collect(),
            Kind::PostBox if side == DOWN => Vec::new(),
            Kind::Campfire | Kind::Pan | Kind::Grill | Kind::Toaster | Kind::Board | Kind::Dish | Kind::Backpack => Vec::new(),
            Kind::KgRack => (0..crate::food::kg::RACK).map(|i| (p, i)).collect(),
            Kind::IeMultiblock => self.mb_ports(p, side),
            Kind::Tech if crate::tech::crates::is_crate(id) => (0..crate::tech::crates::SLOTS).map(|i| (p, i)).collect(),
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::Cloche => self.cloche_ports(p, id, side),
            // CraftingTableBlockEntity.inventoryCap：只有存东西的 18 格
            Kind::Tech if crate::tech::tk(id) == crate::tech::Tk::CraftTable => (0..crate::tech::craftingtable::STORAGE).map(|i| (p, i)).collect(),
            // 分拣器的格子是过滤（幽灵格），不让碰
            Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Sorter | crate::tech::Tk::Batcher) => Vec::new(),
            Kind::Tech if matches!(crate::tech::tk(id), crate::tech::Tk::Mek(_)) => self.mek_ports(p, side, false),
            // 模组方块实体（mod-menus design.md D7）：Container 的格子每个面都能碰
            Kind::Mod => (0..crate::block_entity::slots_of(id)).map(|i| (p, i)).collect(),
            k => (0..slots(k)).map(|i| (p, i)).collect(),
        }
    }

    pub(crate) fn may_put(&self, p: IVec3, slot: usize, s: &Stack) -> bool {
        match kind(self.get(p)) {
            Kind::Furnace => slot == 0 || slot == 1 && (rules().fuel(s.id) > 0 || s.name() == "bucket"),
            Kind::Shulker => !s.name().ends_with("shulker_box"),
            Kind::Generator => rules().fuel(s.id) > 0,
            Kind::Freezer | Kind::Microwave => slot == 0,
            Kind::Stove => slot < 3,
            Kind::Jar => self.lv.entities.get(&p).is_some_and(|b| b.items[slot].is_none() && b.items.iter().flatten().all(|x| x.same(s))),
            Kind::Cage => slot == 0 && crate::farm::SEEDS.contains(&s.name()),
            Kind::Books => rules().tag("bookshelf_books").contains(&s.id),
            Kind::KgRack => self.lv.entities.get(&p).is_some_and(|b| crate::food::kg::rack_may(&b.items, slot, s.id)),
            Kind::IeMultiblock => self.mb_slot_ok(p, slot, s, true),
            // IESlot / IEInventoryHandler：玻璃罩只往肥料格放肥料
            Kind::Tech if crate::tech::tk(self.get(p)) == crate::tech::Tk::Cloche => slot == 2 && crate::tech::cloche::fertilizer(s) > 0.0,
            Kind::Tech if crate::tech::tk(self.get(p)) == crate::tech::Tk::CraftTable => true,
            Kind::Tech => crate::tech::crates::allowed(s),
            Kind::Crafter => {
                // 先放进同类里最少的那格
                let Some(be) = self.lv.entities.get(&p) else { return false };
                let n = be.items[slot].map_or(0, |x| x.count);
                n == 0 || !(slot + 1..9).any(|i| be.data[0] >> i & 1 == 0 && be.items[i].is_none_or(|x| x.same(s) && x.count < n))
            }
            _ => true,
        }
    }

    /// HopperBlockEntity.addItem：往 `p` 的 `side` 面放，返回没放下的。
    pub fn put_into(&mut self, p: IVec3, side: usize, mut s: Stack) -> Slot {
        if crate::tech::conveyor::conv(self.get(p)).is_some() {
            return self.conveyor_insert(p, s);
        }
        if crate::tech::tk(self.get(p)) == crate::tech::Tk::Chute {
            self.chute_insert(p, s);
            return None;
        }
        // SorterInventoryHandler.insertItem → routeItem
        if crate::tech::tk(self.get(p)) == crate::tech::Tk::Sorter {
            return self.sorter_route(p, side, s);
        }
        if crate::tech::tk(self.get(p)) == crate::tech::Tk::Batcher {
            return self.batcher_insert(p, side, s);
        }
        if kind(self.get(p)) == Kind::IeMultiblock {
            if let Some(r) = self.mb_put(p, side, s) {
                return r;
            }
        }
        if let Some(r) = self.mek_put(p, side, s) {
            return r;
        }
        for (q, i) in self.ports(p, side) {
            self.entity(q);
            if !self.may_put(q, i, &s) {
                continue;
            }
            let books = matches!(kind(self.get(q)), Kind::Books | Kind::Jar);
            let slot = &mut self.entity(q).items[i];
            if books && slot.is_some() {
                continue;
            }
            let left = crate::item::put(slot, if books { Stack { count: 1, ..s } } else { s }) + if books { s.count - 1 } else { 0 };
            if left < s.count {
                self.inventory_changed(q);
                match s.with(left) {
                    Some(r) => s = r,
                    None => return None,
                }
            }
        }
        Some(s)
    }

    pub(crate) fn is_container(&self, p: IVec3) -> bool {
        let k = kind(self.get(p));
        if k == Kind::IeMultiblock {
            return self.mb_has_items(p);
        }
        if k == Kind::Mod {
            return crate::block_entity::of_state(self.get(p)).is_some_and(|t| t.ty.container);
        }
        if k == Kind::Tech {
            return crate::tech::crates::is_crate(self.get(p)) || crate::tech::conveyor::touches(self.get(p)) || matches!(crate::tech::tk(self.get(p)), crate::tech::Tk::Sorter | crate::tech::Tk::Batcher | crate::tech::Tk::Cloche | crate::tech::Tk::CraftTable) || crate::tech::mek::kind(self.get(p)).is_some_and(|k| crate::tech::mek::slots(k) > 0 || crate::tech::mek::logistic::is_transporter(k));
        }
        slots(k) > 0 && !matches!(k, Kind::Campfire | Kind::Pan | Kind::Grill | Kind::Toaster | Kind::Board | Kind::Dish | Kind::Backpack)
    }

    /// 里面的东西变了：比较器重算、书架的样子跟着变。
    pub fn inventory_changed(&mut self, p: IVec3) {
        let id = self.get(p);
        if kind(id) == Kind::Books {
            let items = self.entity(p).items.clone();
            let s = (0..6).fold(id, |s, i| withb(s, &format!("slot_{i}_occupied"), items[i].is_some()));
            if s != id {
                self.set(p, s);
            }
        }
        if crate::tech::tk(id) == crate::tech::Tk::Batcher {
            self.batcher_changed(p);
        }
        if kind(id) == Kind::KgRack {
            self.rack_sync(p);
        }
        if crate::tech::tk(id) == crate::tech::Tk::CraftTable {
            self.craft_table_update(p);
        }
        self.analog_changed(p);
    }

    // ---------------- 漏斗 ----------------

    pub(crate) fn tick_hopper(&mut self, p: IVec3, id: BlockId) {
        let be = self.entity(p);
        if be.data[0] > 0 {
            be.data[0] -= 1;
            if be.data[0] > 0 {
                return;
            }
        }
        if self.lv.time % 8 == 0 && self.hopper_feed(p) {
            self.entity(p).data[0] = 8;
            return;
        }
        if !on(id, "enabled") {
            return;
        }
        // 自己或者两头的容器还没掷战利品表：先请命令引擎装好，这一刻不搬
        let near = [p, p + vec(facing_of(id)), p + vec(UP)];
        let wanted: Vec<IVec3> = near.into_iter().filter(|q| self.lv.entities.get(q).is_some_and(|b| b.loot.is_some())).collect();
        if !wanted.is_empty() {
            self.lv.loot_wanted.extend(wanted);
            return;
        }
        let be = self.entity(p);
        let empty = be.items.iter().all(|s| s.is_none());
        let full = be.items.iter().all(|s| s.is_some_and(|s| s.count >= s.max()));
        let mut moved = false;
        if !empty {
            moved |= self.hopper_push(p, facing_of(id));
        }
        if !full {
            moved |= self.hopper_pull(p);
        }
        if moved {
            self.entity(p).data[0] = 8;
            self.analog_changed(p);
        }
    }

    fn hopper_push(&mut self, p: IVec3, f: usize) -> bool {
        let q = p + vec(f);
        if !self.is_container(q) {
            return self.hopper_into_handler(p, q, opposite(f));
        }
        for i in 0..5 {
            let Some(s) = self.entity(p).items[i] else { continue };
            let was_empty = kind(self.get(q)) == Kind::Hopper && self.entity(q).items.iter().all(|s| s.is_none());
            if self.put_into(q, opposite(f), Stack { count: 1, ..s }).is_none() {
                self.entity(p).items[i] = s.with(s.count - 1);
                if was_empty {
                    // 空漏斗收到东西也要歇 8 刻，一串漏斗才是匀速的
                    self.entity(q).data[0] = 8;
                }
                return true;
            }
        }
        false
    }

    fn hopper_pull(&mut self, p: IVec3) -> bool {
        let q = p + vec(UP);
        if self.is_container(q) {
            // 分拣器：从别的面的箱子里抽（pullItem）
            if crate::tech::tk(self.get(q)) == crate::tech::Tk::Sorter {
                let Some(s) = self.sorter_pull(q, DOWN, false) else { return false };
                if crate::item::insert(&mut self.entity(p).items.clone(), s) == 0 {
                    if let Some(s) = self.sorter_pull(q, DOWN, true) {
                        crate::item::insert(&mut self.entity(p).items, s);
                    }
                    return true;
                }
                return false;
            }
            // 筒仓：没有格子，按数量抽（InventoryHandler.extractItem）
            if kind(self.get(q)) == Kind::IeMultiblock
                && let Some(got) = self.mb_pull(q, false)
            {
                let Some(s) = got else { return false };
                if crate::item::insert(&mut self.entity(p).items, Stack { count: 1, ..s }) == 0 {
                    self.mb_pull(q, true).map(|_| ());
                    self.inventory_changed(q);
                    return true;
                }
                return false;
            }
            // 通用机械：按面配置能出的格子；储物仓按数量
            if let Some(r) = self.mek_pull(q, DOWN) {
                let Some(s) = r else { return false };
                if crate::item::insert(&mut self.entity(p).items.clone(), Stack { count: 1, ..s }) == 0 && self.mek_take(q, DOWN, &s, 1) {
                    crate::item::insert(&mut self.entity(p).items, Stack { count: 1, ..s });
                    self.inventory_changed(q);
                    return true;
                }
                return false;
            }
            for (c, i) in self.ports(q, DOWN) {
                let Some(s) = self.entity(c).items[i] else { continue };
                // 熔炉的燃料格只能抽走桶
                if kind(self.get(c)) == Kind::Furnace && i == 1 && !matches!(s.name(), "bucket" | "water_bucket") {
                    continue;
                }
                if kind(self.get(c)) == Kind::IeMultiblock && !self.mb_slot_ok(c, i, &s, false) {
                    continue;
                }
                // 玻璃罩的肥料格只进不出
                if crate::tech::tk(self.get(c)) == crate::tech::Tk::Cloche && i < 3 {
                    continue;
                }
                if crate::item::insert(&mut self.entity(p).items, Stack { count: 1, ..s }) == 0 {
                    self.entity(c).items[i] = s.with(s.count - 1);
                    self.inventory_changed(c);
                    return true;
                }
            }
            return false;
        }
        // 不是容器、登记了物品能力：只从它抽，不吸掉落物（getSourceContainerOrHandler，mod-menus design.md D7）
        if let Some(h) = self.handler_above(q) {
            return self.hopper_from_handler(p, q, h);
        }
        if self.pull_compost(p, q) {
            return true;
        }
        let above = self.get(q);
        if reg().state(above).flag(flag::COLLISION_FULL) && !reg().tag(above, "does_not_block_hoppers") {
            return false;
        }
        // 吸上面一格里的掉落物
        let lo = p.as_dvec3() + DVec3::new(0.0, 0.6875, 0.0);
        let bb = crate::Aabb::new(lo, lo + DVec3::new(1.0, 1.3125, 1.0));
        for k in 0..self.lv.loose.len() {
            let l = self.lv.loose[k];
            let Some(s) = l.stack else { continue };
            if !crate::Aabb::at_feet(l.pos, 0.25, 0.25).intersects(&bb) {
                continue;
            }
            let left = crate::item::insert(&mut self.entity(p).items, s);
            if left < s.count {
                self.lv.loose[k].stack = s.with(left);
                return true;
            }
        }
        false
    }

    // ---------------- 发射器、投掷器、合成器 ----------------

    /// DefaultDispenseItemBehavior.spawnItem。
    fn spit(&mut self, p: IVec3, f: usize, s: Stack) {
        let v = vec(f).as_dvec3();
        let mut pos = p.as_dvec3() + 0.5 + v * 0.7;
        pos.y -= if axis(f) == 1 { 0.125 } else { 0.15625 };
        let pow = self.float() as f64 * 0.1 + 0.2;
        let mut tri = |mean: f64| mean + 0.0172275 * 6.0 * (self.lv.float() - self.lv.float()) as f64;
        let vel = DVec3::new(tri(v.x * pow), tri(0.2), tri(v.z * pow));
        self.lv.events.push(Event::Throw { pos, vel, stack: s });
        self.lv.puff("smoke", p.as_dvec3() + 0.5 + v * 0.6, DVec3::splat(0.1), 6);
    }

    fn dispense(&mut self, p: IVec3, id: BlockId) {
        let f = facing_of(id);
        let be = self.entity(p);
        let full: Vec<usize> = (0..9).filter(|&i| be.items[i].is_some()).collect();
        if full.is_empty() {
            self.lv.sound(p, "block.dispenser.fail", 1.0, 1.2);
            return;
        }
        let i = full[self.int(full.len() as i32) as usize];
        let Some(s) = self.entity(p).items[i] else { return };
        let one = Stack { count: 1, ..s };
        let rest = s.with(s.count - 1);
        let q = p + vec(f);
        if kind(id) == Kind::Dropper && self.is_container(q) {
            if self.put_into(q, opposite(f), one).is_none() {
                self.entity(p).items[i] = rest;
            }
            self.analog_changed(p);
            return;
        }
        // NeoForge 给 DropperBlock 的补丁：前面不是容器、有物品处理器时放 1 个进去，放不进就留着、不扔出来
        if kind(id) == Kind::Dropper && self.item_handler(q, Some(opposite(f))).is_some() {
            if self.handler_insert(q, Some(opposite(f)), &one) == 1 {
                self.entity(p).items[i] = rest;
                self.analog_changed(p);
            }
            return;
        }
        let used = if kind(id) == Kind::Dropper { None } else { self.dispense_use(p, f, one) };
        let ok = match used {
            // 成功：换成别的（桶 → 空桶），剩下的留着
            Some(Ok(back)) => {
                match (back, rest) {
                    (b, None) => self.entity(p).items[i] = b,
                    (None, r) => self.entity(p).items[i] = r,
                    (Some(b), r) => {
                        self.entity(p).items[i] = r;
                        let left = crate::item::insert(&mut self.entity(p).items, b);
                        if let Some(b) = b.with(left) {
                            self.spit(p, f, b);
                        }
                    }
                }
                true
            }
            Some(Err(())) => false,
            None => {
                self.entity(p).items[i] = rest;
                self.spit(p, f, one);
                true
            }
        };
        self.lv.sound(p, if ok { "block.dispenser.dispense" } else { "block.dispenser.fail" }, 1.0, if ok { 1.0 } else { 1.2 });
        self.analog_changed(p);
    }

    /// 发射器对特殊物品的做法：Some(Ok(换成什么))、Some(Err) = 没用成；None = 当普通东西吐出去。
    fn dispense_use(&mut self, p: IVec3, f: usize, s: Stack) -> Option<Result<Slot, ()>> {
        let q = p + vec(f);
        let here = self.get(q);
        match s.name() {
            n @ ("water_bucket" | "lava_bucket" | "powder_snow_bucket") => self.pour(q, n).then(|| Ok(Stack::named("bucket", 1))),
            "bucket" => self.scoop(q).map(|b| Ok(Some(b))),
            "flint_and_steel" => Some(if self.ignite(q) { Ok(s.wear(1)) } else { Err(()) }),
            "bone_meal" => Some(if self.bone_meal(q, f) { Ok(None) } else { Err(()) }),
            "firework_rocket" => {
                self.shoot_rocket(p, f, &s);
                Some(Ok(None))
            }
            // 规则 `tnt_explodes` 关着时发射失败，TNT 留在发射器里
            "tnt" => Some(if self.prime(q, reg().default_of("tnt").unwrap_or(AIR), 80) { Ok(None) } else { Err(()) }),
            "shears" => {
                if kind(here) != Kind::Beehive || num(here, "honey_level") < 5 {
                    return Some(Err(()));
                }
                if let Some(c) = Stack::named("honeycomb", 3) {
                    self.pop(q, c);
                }
                self.set(q, with(here, "honey_level", "0"));
                Some(Ok(s.wear(1)))
            }
            n if n.ends_with("shulker_box") => {
                if here != AIR && !reg().state(here).flag(flag::REPLACEABLE) {
                    return Some(Err(()));
                }
                let face = if self.get(q + vec(DOWN)) == AIR { f } else { UP };
                self.set(q, with(s.id, "facing", DIR_NAMES[face]));
                self.unpack(q, s);
                Some(Ok(None))
            }
            _ => None,
        }
    }

    /// 潜影盒放下去：东西装回来。起过名的容器记住名字。
    pub fn unpack(&mut self, p: IVec3, s: Stack) {
        if kind(self.get(p)) == Kind::Backpack {
            self.entity(p).items = vec![Some(s)];
            return;
        }
        if kind(self.get(p)) == Kind::Tech {
            return self.ie_unpack(p, s);
        }
        if kind(self.get(p)) == Kind::Cage {
            self.settle_cage(p, s.tag);
            self.tip("farm.msg.first_chicken_cage");
        }
        if kind(self.get(p)) == Kind::Mat {
            return self.home_placed(p, s);
        }
        if kind(self.get(p)) == Kind::KcSteamer {
            return self.steamer_unpack(p, s);
        }
        if kind(self.get(p)) == Kind::KcTeapot {
            return self.teapot_unpack(p, s);
        }
        if kind(self.get(p)) == Kind::KcBanner {
            return self.banner_unpack(p, s);
        }
        // 森罗酒馆 DrinkBlockItem.updateCustomBlockEntityTag：放下去的这一瓶（带等级）
        if kind(self.get(p)) == Kind::KtDrink {
            let b = self.entity(p);
            b.items = vec![s.with(1), None, None, None];
            return;
        }
        // SignatureCocktailBlock / ShakerBlock.setPlacedBy：物品里存的三样料（雪克杯还有摇出来的）
        if matches!(kind(self.get(p)), Kind::KtSignature | Kind::KtShaker) {
            let mut items = crate::food::kt::shaker_items(&self.lv.packs, s.tag);
            items.truncate(if kind(self.get(p)) == Kind::KtShaker { 4 } else { 3 });
            self.entity(p).items = items;
            return;
        }
        // RecipeBlock.setPlacedBy：把这张菜谱贴上去
        if kind(self.get(p)) == Kind::KcRecipe {
            self.entity(p).items = vec![s.with(1)];
            return;
        }
        // 大缸：BLOCK_ENTITY_DATA 带着缸里的东西
        if kind(self.get(p)) == Kind::KgVat {
            let b = self.entity(p);
            (b.data[0], b.data[1]) = ((s.tag as u16).min(8000), (s.tag >> 16) as u16);
            return;
        }
        // AdvancedRackBlock.setPlacedBy：BLOCK_ENTITY_DATA 里的东西和过滤放回去
        if kind(self.get(p)) == Kind::KgRack {
            if let Some(items) = (s.tag as usize).checked_sub(1).and_then(|i| self.lv.packs.get(i)).cloned() {
                self.entity(p).items = items;
            }
            return self.rack_sync(p);
        }
        // SeasoningBottleBlock.setPlacedBy：放下去的这一瓶就是第一个
        if kind(self.get(p)) == Kind::KgBottle {
            self.entity(p).items = vec![s.with(1), None, None, None];
            return;
        }
        // 森罗烧烤 OilPotBlockMixin.setPlacedBy：连油的种类一起放下
        if kind(self.get(p)) == Kind::KcOilPot {
            self.set_oil_type(p, crate::food::kg::oil_type(s.tag));
            return self.set_oil(p, crate::food::kg::oil_count(s.tag).min(256));
        }
        if s.title != 0 && (slots(kind(self.get(p))) > 0 || crate::furniture::has_entity(kind(self.get(p))) || crate::block_entity::of_state(self.get(p)).is_some()) {
            self.entity(p).title = s.title;
        }
        if let Some(items) = (s.tag as usize).checked_sub(1).and_then(|i| self.lv.packs.get(i)).cloned() {
            self.entity(p).items = items;
        }
    }

    fn craft(&mut self, p: IVec3, id: BlockId) {
        let o = reg().get(id, "orientation").unwrap_or("north_up");
        let f = dir_named(o.split('_').next().unwrap_or("north"));
        let be = self.entity(p);
        let Some(out) = rules().craft(&be.items, 3) else {
            self.lv.sound(p, "block.crafter.fail", 1.0, 1.0);
            return;
        };
        let mut all = vec![out];
        for s in be.items.iter_mut() {
            if let Some(x) = *s {
                all.extend(rules().remainder(x.id));
                *s = x.with(x.count - 1);
            }
        }
        self.set(p, withb(id, "crafting", true));
        self.lv.schedule(p, 6, 0, false);
        let q = p + vec(f);
        for s in all {
            let left = if self.is_container(q) { self.put_into(q, opposite(f), s) } else { Some(s) };
            if let Some(s) = left {
                self.spit(p, f, s);
            }
        }
        self.lv.sound(p, "block.crafter.craft", 1.0, 1.0);
        self.analog_changed(p);
    }

    // ---------------- 架子 ----------------

    /// 通电的架子跟旁边朝向一样、也通电的连成一排（最多三个）。
    fn update_shelf(&mut self, p: IVec3, id: BlockId) {
        let v = self.powered(p);
        if v != on(id, "powered") {
            self.lv.sound(p, if v { "block.shelf.activate" } else { "block.shelf.deactivate" }, 1.0, 1.0);
            self.set(p, with(withb(id, "powered", v), "side_chain", "unconnected"));
        }
        let f = facing_of(id);
        let left = cw(f);
        let like = |e: &Self, q: IVec3| {
            let n = e.get(q);
            kind(n) == Kind::Shelf && facing_of(n) == f && on(n, "powered")
        };
        if !like(self, p) {
            return;
        }
        // 从最左边开始每三个一组
        let mut a = p;
        while like(self, a + vec(left)) && (a - p).length_squared() < 900 {
            a += vec(left);
        }
        let mut run = vec![a];
        loop {
            let next = run[run.len() - 1] + vec(opposite(left));
            if run.len() >= 64 || !like(self, next) {
                break;
            }
            run.push(next);
        }
        for g in run.chunks(3) {
            for (i, &q) in g.iter().enumerate() {
                let part = match (i, g.len()) {
                    (_, 1) => "unconnected",
                    (0, _) => "left",
                    (i, n) if i + 1 == n => "right",
                    _ => "center",
                };
                let n = self.get(q);
                if !reg().is(n, "side_chain", part) {
                    self.put(q, with(n, "side_chain", part));
                }
            }
        }
    }

    /// 连成一排的架子，从左到右。
    pub(crate) fn shelf_row(&self, p: IVec3, id: BlockId) -> Vec<IVec3> {
        let left = cw(facing_of(id));
        let part = |q: IVec3| reg().get(self.get(q), "side_chain").unwrap_or("unconnected");
        let start = match part(p) {
            "left" => p,
            "center" => p + vec(left),
            "right" => {
                let m = p + vec(left);
                if part(m) == "center" { m + vec(left) } else { m }
            }
            _ => return vec![p],
        };
        let mut out = vec![start];
        while out.len() < 3 && part(out[out.len() - 1]) != "right" {
            out.push(out[out.len() - 1] + vec(opposite(left)));
        }
        out
    }

    // ---------------- 潜声传感器 ----------------

    /// 这里有动静：附近的潜声传感器听得到（频率照原版 VibrationSystem：脚步 1、放方块 13、破坏 12……）。
    pub fn vibrate(&mut self, at: DVec3, frequency: u32) {
        let near = |p: &IVec3| (p.as_dvec3() + 0.5).distance(at) <= 16.0;
        let found: Vec<IVec3> = self.lv.sensors.iter().copied().filter(near).collect();
        for p in found {
            let id = self.get(p);
            let cal = kind(id) == Kind::Calibrated;
            if !cal && kind(id) != Kind::Sculk {
                self.lv.sensors.remove(&p);
                continue;
            }
            let range = if cal { 16.0 } else { 8.0 };
            let dist = (p.as_dvec3() + 0.5).distance(at);
            if dist > range || !reg().is(id, "sculk_sensor_phase", "inactive") {
                continue;
            }
            if cal {
                let b = opposite(facing_of(id));
                let want = self.emitted(p + vec(b), b) as u32;
                if want != 0 && want != frequency {
                    continue;
                }
            }
            let power = (15.0 - dist / range * 15.0).floor().max(1.0) as u32;
            self.set(p, with(with(id, "sculk_sensor_phase", "active"), "power", &power.to_string()));
            self.lv.schedule(p, if cal { 10 } else { 30 }, 0, false);
            let pitch = self.float() * 0.2 + 0.8;
            self.lv.sound(p, "block.sculk_sensor.clicking", 1.0, pitch);
        }
        self.flush();
    }
}
