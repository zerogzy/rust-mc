//! 沉浸原油蒸馏塔、焦化装置、加氢处理器的界面（IPContainerScreen_DistillationTower / _CokerUnit / _Hydrotreater）。
//! 都是 IPContainerScreen：先画底图，再按 addDisplay 的顺序画各部件（ip/gui/sprites/parts，128×128 的 TexCoords），
//! 提示是鼠标下各部件的 fillTooltip 拼起来。

use glam::IVec3;
use sim::place::Edits;
use sim::tech::fluid::{self, Tank};
use sim::tech::machine::Mb;
use sim::tech::refining::{self as rf, Chamber};
use world::BlockId;

use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{SlotRef, tooltip};

const WHITE: u32 = 0xFFFF_FFFF;

/// 一个部件。
#[derive(Clone, Copy)]
enum Part {
    /// FluidParts.SlotBucketIn / SlotBucketOut。
    BucketIn(f32, f32),
    BucketOut(f32, f32),
    /// FluidDisplay：(x, y, 罐的序号, 名字, 名字颜色 §?)。
    Fluid(f32, f32, usize, &'static str, char),
    /// MultiFluidDisplay：蒸馏塔的产物罐（tanks[1..]）。
    Multi(f32, f32, &'static str, char),
    /// EnergyDisplay.Normal / Small。
    Energy(f32, f32, bool),
    /// CokingChamberDisplay：第几个焦化室。
    Chamber(f32, f32, usize),
}

pub struct RefiningGui {
    pos: IVec3,
    mb: Mb,
    tanks: Vec<Tank>,
    energy: i64,
    chambers: [Chamber; 2],
    mouse: [f32; 2],
}

fn parts(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, [u, v, w, h]: [f32; 4]) {
    if let Some(r) = g.tex("ip/gui/sprites/parts") {
        cv.blit_sub(r, x, y, w, h, u, v, w, h, WHITE);
    }
}

/// EnergyDisplay / CokingChamberDisplay.drawBar：从下往上露出 f 那么多。
fn bar(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, [u, v, w, h]: [f32; 4], f: f32) {
    if f <= 0.0 {
        return;
    }
    let cut = (h * (1.0 - f)) as i32 as f32;
    parts(g, cv, x, y + cut, [u, v + cut, w, h - cut]);
}

impl RefiningGui {
    pub fn new(pos: IVec3, mb: Mb) -> Self {
        let c = Chamber::load(&[], 0);
        Self { pos, mb, tanks: Vec::new(), energy: 0, chambers: [c, c], mouse: [-1.0; 2] }
    }

    pub fn is(mb: Mb) -> bool {
        matches!(mb, Mb::DistillationTower | Mb::Coker | Mb::Hydrotreater)
    }

    fn size(&self) -> (f32, f32) {
        match self.mb {
            Mb::Coker => (200.0, 187.0),
            Mb::Hydrotreater => (140.0, 69.0),
            _ => (176.0, 166.0),
        }
    }

    fn cap(&self) -> i64 {
        match self.mb {
            Mb::Coker => rf::CK_ENERGY,
            Mb::Hydrotreater => rf::HT_ENERGY,
            _ => rf::DT_ENERGY,
        }
    }

    fn tank_cap(&self) -> i32 {
        match self.mb {
            Mb::Coker => rf::CK_BUFFER,
            Mb::Hydrotreater => rf::HT_TANK,
            _ => rf::DT_TANK,
        }
    }

    fn tex(&self) -> &'static str {
        match self.mb {
            Mb::Coker => "ip/gui/coker",
            Mb::Hydrotreater => "ip/gui/hydrotreater",
            _ => "ip/gui/distillation",
        }
    }

    /// init() 里 addDisplay 的顺序。
    fn displays(&self) -> Vec<Part> {
        use Part::*;
        match self.mb {
            Mb::Coker => vec![
                BucketIn(7.0, 9.0),
                BucketOut(7.0, 40.0),
                Fluid(30.0, 12.0, 0, "gui.immersivepetroleum.tank.input", 'b'),
                Fluid(150.0, 12.0, 1, "gui.immersivepetroleum.tank.output", '6'),
                BucketIn(173.0, 9.0),
                BucketOut(173.0, 40.0),
                Chamber(74.0, 24.0, 0),
                Chamber(120.0, 24.0, 1),
                Energy(166.0, 65.0, true),
            ],
            Mb::Hydrotreater => vec![
                Fluid(9.0, 9.0, 0, "gui.immersivepetroleum.hydrotreater.tank.primary", 'b'),
                Fluid(32.0, 9.0, 1, "gui.immersivepetroleum.hydrotreater.tank.secondary", 'b'),
                Fluid(90.0, 9.0, 2, "gui.immersivepetroleum.tank.output", '6'),
                Energy(120.0, 10.0, false),
            ],
            _ => vec![
                BucketIn(10.0, 12.0),
                BucketOut(10.0, 48.0),
                Fluid(50.0, 20.0, 0, "gui.immersivepetroleum.tank.input", 'b'),
                Multi(110.0, 19.0, "gui.immersivepetroleum.tank.output", '6'),
                BucketIn(132.0, 12.0),
                BucketOut(132.0, 48.0),
                Energy(156.0, 20.0, false),
            ],
        }
    }

    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        let (w, h) = self.size();
        match self.mb {
            Mb::Coker => (w, h, vec![(SlotRef::Box(0), 20.0, 71.0), (SlotRef::Box(1), 9.0, 14.0), (SlotRef::Box(2), 9.0, 45.0), (SlotRef::Box(3), 175.0, 14.0), (SlotRef::Box(4), 175.0, 45.0)], [20.0, 105.0]),
            Mb::Hydrotreater => (w, h, vec![], [-4000.0, -4000.0]),
            _ => (w, h, vec![(SlotRef::Box(0), 12.0, 17.0), (SlotRef::Box(1), 12.0, 53.0), (SlotRef::Box(2), 134.0, 17.0), (SlotRef::Box(3), 134.0, 53.0)], [8.0, 85.0]),
        }
    }

    /// Slot.mayPlace：满桶格（液体对得上）、空桶格、焦化原料格；出来的格子不能放。
    pub fn may_place(&self, k: usize, id: BlockId) -> bool {
        let filled = |tank: &Tank, ok: &dyn Fn(u16) -> bool| fluid::bucket_fluid(id).is_some_and(|f| ok(f) && (tank.amount <= 0 || tank.fluid == f));
        let empty = sim::item::name(id) == "bucket";
        let t0 = self.tanks.first().copied().unwrap_or_default();
        match (self.mb, k) {
            (Mb::DistillationTower, 0) => filled(&t0, &|f| sim::tech::recipe::distill(fluid::Fs::new(f, 1)).is_some()),
            (Mb::DistillationTower, 2) | (Mb::Coker, 3) => empty,
            (Mb::Coker, 0) => sim::tech::recipe::coking_item(&sim::item::Stack::new(id, 1)),
            (Mb::Coker, 1) => filled(&t0, &|_| true),
            _ => false,
        }
    }

    pub fn sync(&mut self, e: &Edits) {
        let t = e.lv.entities.get(&self.pos).and_then(|b| b.tech.as_ref());
        self.tanks = t.map_or_else(Vec::new, |t| t.tanks.clone());
        self.energy = t.map_or(0, |t| t.energy);
        if let Some(t) = t {
            self.chambers = [Chamber::load(&t.ext, 0), Chamber::load(&t.ext, 1)];
        }
    }

    pub fn hover(&mut self, x: f32, y: f32) {
        self.mouse = [x, y];
    }

    fn tank(&self, i: usize) -> Tank {
        self.tanks.get(i).copied().unwrap_or_default()
    }

    /// 蒸馏塔产物罐各液体占的高度（forEachFluid：从最后一种往前，从底下往上摞）：(液体, 多少, 起, 止)。
    fn segments(&self) -> Vec<(u16, i32, i32, i32)> {
        let mut out = Vec::new();
        let (mut cur, mut last) = (0, 0);
        for t in self.tanks.iter().skip(1).rev() {
            if t.amount <= 0 {
                continue;
            }
            cur += t.amount;
            let next = (47.0 * (cur as f32 / rf::DT_TANK as f32)) as i32;
            out.push((t.fluid, t.amount, last, next));
            last = next;
        }
        out
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let (w, h) = self.size();
        if let Some(bg) = g.tex(self.tex()) {
            cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
        }
        let at = [self.mouse[0] - l, self.mouse[1] - t];
        for p in self.displays() {
            match p {
                Part::BucketIn(x, y) => parts(g, cv, l + x, t + y, [40.0, 0.0, 20.0, 23.0]),
                Part::BucketOut(x, y) => parts(g, cv, l + x, t + y, [40.0, 23.0, 20.0, 23.0]),
                Part::Fluid(x, y, i, _, _) => {
                    parts(g, cv, l + x, t + y, [0.0, 0.0, 20.0, 51.0]);
                    let tk = self.tank(i);
                    if tk.amount > 0 {
                        let ph = (47.0 * (tk.amount as f32 / self.tank_cap() as f32)) as i32;
                        super::ie::ip_fluid(g, cv, tk.fluid, l + x + 2.0, t + y + 2.0 + 47.0, 16.0, ph, 1.0);
                    }
                    parts(g, cv, l + x, t + y, [20.0, 0.0, 20.0, 51.0]);
                }
                Part::Multi(x, y, _, _) => {
                    parts(g, cv, l + x, t + y, [0.0, 0.0, 20.0, 51.0]);
                    let bottom = t + y + 2.0 + 47.0;
                    let segs = self.segments();
                    for &(f, _, s, e) in &segs {
                        super::ie::ip_fluid(g, cv, f, l + x + 2.0, bottom - s as f32, 16.0, e - s, 1.0);
                    }
                    if inside([x + 2.0, y + 2.0, 16.0, 47.0], at) {
                        let rel = (y + 2.0 + 47.0 - at[1]) as i32 - 1;
                        if rel >= 0
                            && let Some(&(_, _, s, e)) = segs.iter().find(|x| rel >= x.2 && rel < x.3)
                        {
                            cv.fill(l + x + 2.0, bottom - e as f32, l + x + 18.0, bottom - s as f32, 0x7FFF_FFFF);
                        }
                    }
                    parts(g, cv, l + x, t + y, [20.0, 0.0, 20.0, 51.0]);
                }
                Part::Energy(x, y, small) => {
                    let (bg, fg) = if small { ([96.0, 26.0, 11.0, 25.0], [107.0, 28.0, 7.0, 21.0]) } else { ([78.0, 1.0, 11.0, 50.0], [89.0, 3.0, 7.0, 46.0]) };
                    parts(g, cv, l + x, t + y, bg);
                    bar(g, cv, l + x + 2.0, t + y + 2.0, fg, self.energy as f32 / self.cap() as f32);
                }
                Part::Chamber(x, y, i) => {
                    let c = self.chambers[i];
                    if c.total() == 0 {
                        continue;
                    }
                    let cap = rf::CK_CHAMBER_CAP as f32;
                    bar(g, cv, l + x, t + y, [114.0, 13.0, 6.0, 38.0], c.total() as f32 / cap);
                    bar(g, cv, l + x, t + y, [120.0, 13.0, 6.0, 38.0], c.output as f32 / cap);
                    let tk = self.tank(2 + i);
                    if tk.amount > 0 {
                        let ph = (38.0 * (tk.amount as f32 / rf::CK_CHAMBER_TANK as f32)) as i32;
                        super::ie::ip_fluid(g, cv, tk.fluid, l + x, t + y + 38.0, 6.0, ph, 0.375);
                    }
                }
            }
        }
    }

    /// FluidDisplay.fluidTooltip：名字（空的写“空”）、多少 / 容量（容量 0 只写多少）。
    fn fluid_lines(g: &mut Gui, tk: Tank, cap: i32, v: &mut Vec<(String, u32)>) {
        if tk.amount <= 0 {
            v.push((g.tr("gui.immersivepetroleum.empty"), WHITE));
        } else {
            v.push((super::ie::fluid_title(g, tk.fluid), WHITE));
        }
        let amount = tk.amount.max(0);
        v.push((if cap > 0 { format!("§7{amount}/{cap} mB") } else { format!("§7{amount} mB") }, WHITE));
    }

    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) -> bool {
        let at = [mx - l, my - t];
        let mut v: Vec<(String, u32)> = Vec::new();
        for p in self.displays() {
            match p {
                Part::Fluid(x, y, i, name, c) if inside([x + 2.0, y + 2.0, 16.0, 47.0], at) => {
                    v.push((format!("§{c}{}", g.tr(name)), WHITE));
                    Self::fluid_lines(g, self.tank(i), self.tank_cap(), &mut v);
                }
                Part::Multi(x, y, name, c) if inside([x + 2.0, y + 2.0, 16.0, 47.0], at) => {
                    v.push((format!("§{c}{}", g.tr(name)), WHITE));
                    let total = rf::multi_total(&self.tanks, 1);
                    if total == 0 {
                        v.push((g.tr("gui.immersivepetroleum.empty"), WHITE));
                    }
                    v.push((format!("§7{total}/{} mB", rf::DT_TANK), WHITE));
                    let rel = (y + 2.0 + 47.0 - at[1]) as i32 - 1;
                    if rel >= 0
                        && let Some(&(f, n, _, _)) = self.segments().iter().find(|x| rel >= x.2 && rel < x.3)
                    {
                        v.push(("§8§m                    ".into(), WHITE));
                        Self::fluid_lines(g, Tank { fluid: f, amount: n }, 0, &mut v);
                    }
                }
                Part::Energy(x, y, small) if inside([x, y, 11.0, if small { 25.0 } else { 50.0 }], at) => {
                    v.push((format!("{}/{} IF", self.energy, self.cap()), WHITE));
                }
                Part::Chamber(x, y, i) if inside([x, y, 6.0, 38.0], at) => {
                    Self::fluid_lines(g, self.tank(2 + i), rf::CK_CHAMBER_TANK, &mut v);
                }
                _ => {}
            }
        }
        if v.is_empty() {
            return false;
        }
        tooltip(g, cv, &v, mx, my, false);
        true
    }
}
