//! 通用机械的界面（GuiEnergyCube、GuiFluidTank、GuiSolarGenerator 和它们共用的 GuiMekanismTile 元件）。
//! 底图、格子框、侧边栏、页签、表、面配置窗口都照原版的元件画；格子里的东西归 gui/screen.rs 管。

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::Instant;

use glam::IVec3;
use sim::place::Edits;
use sim::tech::fluid::Tank;
use sim::tech::mek::generator as gn;
use sim::tech::mek::io::{GuiAct, can_eject, shift_type};
use sim::tech::mek::storage::{CUBE, FLUID_TANK};
use sim::tech::mek::{self as mk, Kind, Mek, Tier, Trans, dt};
use world::BlockId;

use super::{Do, inside};

use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{SlotRef, tooltip};
use crate::inventory::Stack;

const WHITE: u32 = 0xFFFF_FFFF;
/// SpecialColors：标题、副标题、屏幕字。
const TITLE: u32 = 0xFF40_4040;
const SUBHEADING: u32 = 0xFF78_7878;
const SCREEN: u32 = 0xFF3C_FE9A;
/// 页签颜色（SpecialColors.TAB_*）。
const TAB_ARMOR: u32 = WHITE;
const TAB_REDSTONE: u32 = 0xFFC9_071F;
const TAB_SECURITY: u32 = 0xFFFF_A160;
const TAB_EDIT_MODE: u32 = 0xFF36_6BD0;
const TAB_CONFIG: u32 = WHITE;
/// TRANS 序的页签颜色（energy fluid chemical item heat）。
const TAB_TRANS: [u32; 5] = [0xFF59_C15F, 0xFF36_6BD0, 0xFFFF_DD4F, 0xFFCF_CFCF, 0xFFFF_A160];
const TRANS_ICON: [&str; 5] = ["energy", "fluid", "chemical", "items", "heat"];
const TRANS_KEY: [&str; 5] = ["energy", "fluids", "chemicals", "items", "heat"];
/// RelativeSide 的语言键（FRONT LEFT RIGHT BACK TOP BOTTOM）。
const SIDE_KEY: [&str; 6] = ["front", "left", "right", "back", "top", "bottom"];
/// GuiSideConfiguration.addSideDataButton。
const SIDE_BTN: [(usize, f32, f32); 6] = [(mk::rel::BOTTOM, 67.0, 92.0), (mk::rel::TOP, 67.0, 46.0), (mk::rel::FRONT, 67.0, 69.0), (mk::rel::BACK, 44.0, 92.0), (mk::rel::LEFT, 44.0, 69.0), (mk::rel::RIGHT, 90.0, 69.0)];
/// 面配置窗口大小。
const WIN_W: f32 = 156.0;
const WIN_H: f32 = 135.0;
/// 太阳能发电机的竖电量条（GuiVerticalPowerBar 164,15，52 高）。
const SOLAR_BAR: [f32; 3] = [164.0, 15.0, 52.0];

/// 客户端的能量单位（EnergyUnit.getConfigured）：0 = 焦耳，1 = FE（默认）。
static UNIT: AtomicU8 = AtomicU8::new(1);
static START: OnceLock<Instant> = OnceLock::new();

fn ms() -> u128 {
    START.get_or_init(Instant::now).elapsed().as_millis()
}

/// 格子：在哪、框的样子、上面的小图标。
struct SlotLook {
    x: f32,
    y: f32,
    kind: &'static str,
    overlay: Option<&'static str>,
}

/// 页签。
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    SideConfig,
    Redstone,
    Security,
    EditMode,
}

pub struct MekGui {
    pub pos: IVec3,
    k: Kind,
    block: &'static str,
    facing: usize,
    mek: Mek,
    tank: Tank,
    /// 每个相对面旁边的方块（面配置窗口按钮上画的）。
    near: [Option<Stack>; 6],
    /// 格子框的样子（开界面时定，原版 addSlots 只在 init 算一次）。
    looks: Vec<SlotLook>,
    /// 面配置窗口开着：现在看的传输种类。
    win: Option<Trans>,
    mouse: [f32; 2],
    ready: bool,
}

impl MekGui {
    pub fn new(pos: IVec3, id: BlockId) -> Option<Self> {
        let k = mk::kind(id)?;
        if !matches!(k, Kind::Cube(_) | Kind::FluidTank(_) | Kind::Solar) {
            return None;
        }
        Some(Self { pos, k, block: world::blocks::reg().block(id).name, facing: mk::facing(id), mek: Mek::default(), tank: Tank::default(), near: [None; 6], looks: Vec::new(), win: None, mouse: [-1.0; 2], ready: false })
    }

    fn tier(&self) -> Tier {
        match self.k {
            Kind::Cube(t) | Kind::FluidTank(t) => t,
            _ => Tier::Basic,
        }
    }

    fn solar(&self) -> bool {
        self.k == Kind::Solar
    }

    fn size(&self) -> (f32, f32) {
        (176.0, 166.0)
    }

    fn inv_at(&self) -> [f32; 2] {
        [8.0, 84.0]
    }

    /// “物品栏”字的位置。
    fn inv_label(&self) -> [f32; 2] {
        [8.0, 72.0]
    }

    /// 现在的警告（太阳能发电机只会有红石的）。
    fn warnings(&self) -> Vec<&'static str> {
        if !self.solar() {
            return vec![];
        }
        let r = match self.mek.rs {
            mk::RS_HIGH => (!self.mek.powered).then_some("gui.mekanism.issues.redstone_signal_absent"),
            mk::RS_LOW => self.mek.powered.then_some("gui.mekanism.issues.redstone_signal_present"),
            _ => None,
        };
        r.into_iter().collect()
    }

    /// 发电机没有面配置（getEnergySides 写死）。
    fn configurable(&self) -> bool {
        !self.solar() && !mk::transmissions(self.k).is_empty()
    }

    /// 机器自己的格子：位置、ContainerSlotType 退回的框、小图标。
    fn machine_slots(&self) -> Vec<(usize, f32, f32, &'static str, Option<&'static str>)> {
        match self.k {
            // TileEntityEnergyCube：放电格 (17,35) 减号、充电格 (143,35) 加号
            Kind::Cube(_) => vec![(0, 17.0, 35.0, "power", Some("minus")), (1, 143.0, 35.0, "power", Some("plus"))],
            // TileEntityFluidTank：进 (146,19)、出 (146,51)
            Kind::FluidTank(_) => vec![(0, 146.0, 19.0, "normal", Some("input")), (1, 146.0, 51.0, "normal", Some("output"))],
            // TileEntitySolarGenerator：电池格 (143,35)
            Kind::Solar => vec![(0, gn::CHARGE_AT[0], gn::CHARGE_AT[1], "power", Some("power"))],
            _ => vec![],
        }
    }

    /// 盔甲栏的位置（能量立方在右边；发电机 GuiSideHolder (-26,6)、格子 (-20,11)）。
    fn armor_at(&self) -> (f32, f32) {
        match self.k {
            Kind::Cube(_) => (180.0, 41.0),
            Kind::Solar => (-20.0, 11.0),
            _ => (-20.0, 67.0),
        }
    }

    /// 盔甲栏的侧边栏：x、y、左边。
    fn holder_at(&self) -> (f32, f32, bool) {
        match self.k {
            Kind::Cube(_) => (176.0, 36.0, false),
            Kind::Solar => (-26.0, 6.0, true),
            _ => (-26.0, 62.0, true),
        }
    }

    /// ISideConfiguration.getActiveDataType：这一格对应的数据种类（数得出来、又不是全都有才算）。
    fn active_type(&self, t: Trans, slot: usize) -> Option<u8> {
        if !self.configurable() || !mk::transmissions(self.k).contains(&t) {
            return None;
        }
        let sup = mk::supported_types(self.k, t);
        let types: Vec<u8> = sup.iter().copied().filter(|&d| mk::slot_info(self.k, t, d).is_some_and(|i| i.slots.contains(&slot))).collect();
        (!types.is_empty() && types.len() < sup.len()).then(|| types[0])
    }

    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        let mut v: Vec<(SlotRef, f32, f32)> = self.machine_slots().into_iter().map(|(i, x, y, _, _)| (SlotRef::Box(i), x, y)).collect();
        let (ax, ay) = self.armor_at();
        for i in 0..4 {
            v.push((SlotRef::Armor(3 - i), ax, ay + i as f32 * 18.0));
        }
        v.push((SlotRef::Offhand, ax, ay + 72.0));
        let (w, h) = self.size();
        (w, h, v, self.inv_at())
    }

    pub fn sync(&mut self, e: &Edits) {
        let t = e.lv.entities.get(&self.pos).and_then(|b| b.tech.as_ref());
        self.mek = t.and_then(|t| t.mek.as_deref()).cloned().unwrap_or_default();
        self.tank = t.and_then(|t| t.tanks.first().copied()).unwrap_or_default();
        if self.mek.cfg.iter().all(Option::is_none) {
            for &tr in mk::transmissions(self.k) {
                self.mek.cfg[tr as usize] = Some(mk::default_cfg(self.k, tr));
            }
        }
        if !self.ready {
            self.ready = true;
            let reg = world::blocks::reg();
            for r in 0..6 {
                let q = self.pos + sim::place::vec(mk::dir_of(self.facing, r));
                let id = e.get(q);
                self.near[r] = (id != 0).then(|| reg.item_id(id)).flatten().map(|i| Stack::new(i, 1));
            }
            // GuiMekanism.addSlots
            let mut looks = Vec::new();
            for (i, x, y, fallback, overlay) in self.machine_slots() {
                let kind = match self.active_type(Trans::Item, i) {
                    Some(dt::INPUT | dt::INPUT_1) => "input",
                    Some(dt::INPUT_2) => "input_2",
                    Some(dt::OUTPUT | dt::OUTPUT_1) => "output",
                    Some(dt::OUTPUT_2) => "output_2",
                    Some(dt::ENERGY) => "power",
                    Some(dt::EXTRA) => "extra",
                    Some(_) => "normal",
                    None => fallback,
                };
                looks.push(SlotLook { x, y, kind, overlay });
            }
            let (ax, ay) = self.armor_at();
            for i in 0..5 {
                looks.push(SlotLook { x: ax, y: ay + i as f32 * 18.0, kind: "normal", overlay: None });
            }
            let [ix, iy] = self.inv_at();
            for k in 0..36 {
                let (x, y) = if k < 27 { (ix + (k % 9) as f32 * 18.0, iy + (k / 9) as f32 * 18.0) } else { (ix + (k - 27) as f32 * 18.0, iy + 58.0) };
                looks.push(SlotLook { x, y, kind: "normal", overlay: None });
            }
            self.looks = looks;
        }
    }

    /// 键盘。返回 true = 吃掉了（这几台没有输入框）。
    pub fn key(&mut self, _code: winit::keyboard::KeyCode, _text: Option<&str>) -> bool {
        false
    }

    pub fn flush(&mut self, _out: &mut Vec<Do>) {}

    /// 滚轮。返回 true = 吃掉了。
    pub fn wheel(&mut self, _dy: f32) -> bool {
        false
    }

    pub fn hover(&mut self, x: f32, y: f32) {
        self.mouse = [x, y];
    }

    pub fn open_side(&mut self) {
        if self.configurable() {
            self.win = mk::transmissions(self.k).first().copied();
        }
    }

    /// 布局里第 k 格（机器格在前，按 machine_slots 的顺序）收不收这件东西。
    pub fn may_place(&self, k: usize, id: BlockId) -> bool {
        let s = sim::item::Stack::new(id, 1);
        match self.machine_slots().get(k) {
            Some(_) if self.solar() => gn::charge_accepts(&s),
            Some(_) => true,
            None => false,
        }
    }

    pub fn goes(&self, _id: BlockId) -> Option<(usize, usize)> {
        Some((0, self.machine_slots().len()))
    }

    // ---------------- 元件位置 ----------------

    /// 有的页签：种类、左边 / 右边、y。
    fn tabs(&self) -> Vec<(Tab, bool, f32)> {
        let mut v = Vec::new();
        if self.configurable() {
            v.push((Tab::SideConfig, true, 6.0));
        }
        if mk::supports_redstone(self.k) {
            v.push((Tab::Redstone, false, 137.0));
        }
        // 能量立方的安全页签往上挪，给盔甲栏让地方
        v.push((Tab::Security, false, if matches!(self.k, Kind::Cube(_)) { 6.0 } else { 34.0 }));
        if matches!(self.k, Kind::FluidTank(_)) {
            v.push((Tab::EditMode, false, 138.0));
        }
        v
    }

    fn tab_x(&self, left: bool) -> f32 {
        if left { -26.0 } else { self.size().0 }
    }

    /// GuiInsetElement.isMouseOver：去掉边框的 18×18。
    fn tab_hit(&self, left: bool, y: f32) -> [f32; 4] {
        [self.tab_x(left) + 4.0, y + 4.0, 18.0, 18.0]
    }

    fn energy_tab(&self) -> Option<[f32; 4]> {
        matches!(self.k, Kind::Cube(_) | Kind::Solar).then_some([-26.0, 137.0, 26.0, 26.0])
    }

    /// GuiWarningTab（左边 y 109），有警告才有。
    fn warning_tab(&self) -> Option<[f32; 4]> {
        (!self.warnings().is_empty()).then_some([-26.0, 109.0, 26.0, 26.0])
    }

    fn win_at(&self) -> [f32; 2] {
        [((176.0 - WIN_W) / 2.0).floor(), 15.0]
    }

    /// 面配置窗口的传输页签：哪种、在窗口哪（相对窗口）、左边。
    fn win_tabs(&self) -> Vec<(Trans, f32, f32, bool)> {
        mk::transmissions(self.k).iter().enumerate().map(|(i, &t)| (t, if i < 4 { -26.0 } else { WIN_W }, 2.0 + 28.0 * (i % 4) as f32, i < 4)).collect()
    }

    /// 界面外面也算界面的地方（侧边栏、页签、窗口）。点在这里不扔东西。
    pub fn covers(&self, x: f32, y: f32) -> bool {
        let at = [x, y];
        if self.window_covers(x, y) {
            return true;
        }
        let (hx, hy, _) = self.holder_at();
        inside([hx, hy, 26.0, 98.0], at) || self.tabs().iter().any(|&(_, l, ty)| inside([self.tab_x(l), ty, 26.0, 26.0], at)) || self.energy_tab().is_some_and(|r| inside(r, at)) || self.warning_tab().is_some_and(|r| inside(r, at))
    }

    /// 鼠标在窗口上（下面的格子不算）。
    pub fn window_covers(&self, x: f32, y: f32) -> bool {
        let Some(_) = self.win else { return false };
        let [wx, wy] = self.win_at();
        let at = [x - wx, y - wy];
        inside([0.0, 0.0, WIN_W, WIN_H], at) || self.win_tabs().iter().any(|&(_, tx, ty, _)| inside([tx, ty, 26.0, 26.0], at))
    }

    // ---------------- 点 ----------------

    pub fn click(&mut self, _g: &Gui, x: f32, y: f32, shift: bool, right: bool, out: &mut Vec<Do>) -> bool {
        let at = [x, y];
        let p = self.pos;
        if let Some(cur) = self.win {
            let [wx, wy] = self.win_at();
            let w = [x - wx, y - wy];
            // 关闭按钮
            if inside([6.0, 6.0, 8.0, 8.0], w) && !right {
                self.win = None;
                return true;
            }
            for (t, tx, ty, l) in self.win_tabs() {
                if t != cur && inside([tx + 4.0 + if l { 1.0 } else { -1.0 }, ty + 4.0, 18.0, 18.0], w) {
                    if !right {
                        self.win = Some(t);
                    }
                    return true;
                }
            }
            if inside([136.0, 6.0, 14.0, 14.0], w) {
                if can_eject(self.k, cur) {
                    out.push(Do::Mek(p, GuiAct::Eject(cur)));
                }
                return true;
            }
            if inside([136.0, 95.0, 14.0, 14.0], w) {
                let target = self.batch_target(cur, !right, shift);
                out.push(Do::Mek(p, GuiAct::Batch((!shift).then_some(cur), target)));
                return true;
            }
            for (r, bx, by) in SIDE_BTN {
                if inside([bx, by, 22.0, 22.0], w) {
                    let c = if right { 1 } else if shift { 2 } else { 0 };
                    out.push(Do::Mek(p, GuiAct::Side(cur, r, c)));
                    return true;
                }
            }
            if self.window_covers(x, y) {
                return true;
            }
        }
        for (tab, l, ty) in self.tabs() {
            if inside(self.tab_hit(l, ty), at) {
                match tab {
                    Tab::SideConfig if !right => self.open_side(),
                    Tab::Redstone => out.push(Do::Mek(p, GuiAct::Redstone(!right))),
                    Tab::EditMode => out.push(Do::Mek(p, GuiAct::EditMode(!right))),
                    _ => {}
                }
                return true;
            }
        }
        if let Some(r) = self.energy_tab()
            && inside(r, at)
        {
            // 只开了焦耳和 FE 两种：左右键都是换到另一种
            UNIT.fetch_xor(1, Relaxed);
            return true;
        }
        false
    }

    /// GuiSideConfiguration.getTargetType：Shift = 全清；六个面都一样就转到下一个 / 上一个，不一样就清。
    fn batch_target(&self, t: Trans, next: bool, shift: bool) -> u8 {
        if shift {
            return dt::NONE;
        }
        let Some(c) = self.mek.cfg(t) else { return dt::NONE };
        if c.sides.iter().any(|&s| s != c.sides[0]) {
            return dt::NONE;
        }
        shift_type(self.k, t, c.sides[0], next)
    }

    // ---------------- 画 ----------------

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        // 底：base.png 九宫格（renderBackgroundTexture，边 4）
        let (gw, gh) = self.size();
        if let Some(r) = g.tex("mek/gui/base") {
            cv.nine_slice(r, l, t, gw, gh, [4.0; 4], WHITE, false);
        }
        // 盔甲栏的侧边栏（slotHolder，画在格子下面）
        let (hx, hy, hl) = self.holder_at();
        holder(g, cv, l + hx, t + hy, 98.0, hl, TAB_ARMOR);
        // 格子框
        for s in &self.looks {
            if let Some(r) = g.tex(&format!("mek/gui/slot/{}", s.kind)) {
                cv.blit(r, l + s.x - 1.0, t + s.y - 1.0, 18.0, 18.0);
            }
            if let Some(o) = s.overlay
                && let Some(r) = g.tex(&format!("mek/gui/slot/overlay_{o}"))
            {
                cv.blit(r, l + s.x - 1.0, t + s.y - 1.0, 18.0, 18.0);
            }
        }
        // 页签
        let m = self.mouse;
        for (tab, left, ty) in self.tabs() {
            let (color, icon) = match tab {
                Tab::SideConfig => (TAB_CONFIG, "configuration"),
                Tab::Redstone => (TAB_REDSTONE, ["redstone_control_disabled", "redstone_control_high", "redstone_control_low", "redstone_control_pulse"][self.mek.rs.min(3) as usize]),
                Tab::Security => (TAB_SECURITY, "public"),
                Tab::EditMode => (TAB_EDIT_MODE, ["container_edit_mode_both", "container_edit_mode_fill", "container_edit_mode_empty"][self.mek.n(2).clamp(0, 2) as usize]),
            };
            let hovered = inside(self.tab_hit(left, ty), m) && !self.window_covers(m[0], m[1]);
            inset(g, cv, l + self.tab_x(left), t + ty, left, color, &format!("mek/gui/{icon}"), hovered);
        }
        if let Some([x, y, _, _]) = self.energy_tab() {
            let n = if UNIT.load(Relaxed) == 0 { "j" } else { "fe" };
            if let Some(r) = g.tex(&format!("mek/gui/tabs/energy_info_{n}")) {
                cv.blit(r, l + x, t + y, 26.0, 26.0);
            }
        }
        match self.k {
            Kind::Cube(tier) => {
                let max = CUBE[tier.i()].0;
                let e = self.mek.energy;
                // GuiEnergyGauge WIDE (55,18)：64×48 的外框 + 2
                let (gw, gh) = (66.0, 50.0);
                let scale = if e <= 0 { 0 } else if e >= max { (gh - 2.0) as i32 } else { (((gh - 2.0) as f64 * e as f64 / max as f64) as i32).max(1) };
                gauge(g, cv, l + 55.0, t + 18.0, gw, gh, "wide", "mek/liquid/energy", WHITE, scale);
            }
            Kind::FluidTank(tier) => {
                let cap = FLUID_TANK[tier.i()].0;
                let a = self.tank.amount;
                let (gw, gh) = (66.0, 50.0);
                let scale = if a <= 0 { 0 } else if a >= cap { (gh - 2.0) as i32 } else { ((a as f64 / cap as f64 * (gh - 2.0) as f64).round() as i32).max(1) };
                let (tex, c) = super::ie::fluid_tex(self.tank.fluid);
                gauge(g, cv, l + 48.0, t + 18.0, gw, gh, "wide", &tex, c, scale);
            }
            Kind::Solar => self.draw_solar(g, cv, l, t),
            _ => {}
        }
        if let Some([x, y, w, h]) = self.warning_tab()
            && let Some(r) = g.tex("mek/gui/tabs/warning_info_left")
        {
            cv.blit(r, l + x, t + y, w, h);
        }
        // 标题、背包字
        let key = if self.solar() {
            "block.mekanismgenerators.solar_generator".to_string()
        } else {
            format!("block.mekanism.{}", self.block.strip_prefix("mek_").unwrap_or(self.block))
        };
        let title = g.tr(&key);
        let w = g.text_width(&title);
        g.text(cv, &title, l + ((gw - w) / 2.0).floor(), t + 6.0, TITLE, false);
        let inv = g.tr("container.inventory");
        let [ix, iy] = self.inv_label();
        g.text(cv, &inv, l + ix, t + iy, TITLE, false);
    }

    /// GuiSolarGenerator：屏幕 (40,23,96,40)、看不看得见太阳 (18,35)、竖电量条 (164,15)。
    fn draw_solar(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        screen(g, cv, l + 40.0, t + 23.0, 96.0, 40.0);
        let lines = [
            g.fill("generic.mekanism.fraction", &[&energy_text(g, self.mek.energy), &energy_text(g, gn::SOLAR_CAP)]),
            g.fill("gui.mekanismgenerators.producing.amount", &[&energy_text(g, self.mek.n(gn::N_USED_ENERGY))]),
            g.fill("gui.mekanismgenerators.output_rate.short", &[&energy_text(g, self.mek.n(gn::GN_MAX_OUT))]),
        ];
        screen_text(g, cv, l + 40.0, t + 23.0, 96.0, 40.0, &lines);
        // GuiStateTexture：state_holder 16×16，里面 12×12 的开 / 关图
        if let Some(r) = g.tex("mekgen/gui/state_holder") {
            cv.blit(r, l + 18.0, t + 35.0, 16.0, 16.0);
        }
        let sun = if self.mek.n(gn::N_SEE) != 0 { "sees_sun" } else { "no_sun" };
        if let Some(r) = g.tex(&format!("mekgen/gui/{sun}")) {
            cv.blit(r, l + 20.0, t + 37.0, 12.0, 12.0);
        }
        // 电量条：底 bar/base 外框 + 从下往上
        let [x, y, h] = SOLAR_BAR;
        if let Some(r) = g.tex("mek/gui/bar/base") {
            extended(cv, r, l + x, t + y, 6.0, h + 2.0, 2.0);
        }
        let level = (self.mek.energy as f64 / gn::SOLAR_CAP as f64).clamp(0.0, 1.0);
        let display = (level * 52.0) as i32;
        if display > 0
            && let Some(r) = g.tex("mek/gui/bar/vertical_power")
        {
            let d = display as f32;
            let k = r.h as f32 / 52.0;
            cv.blit_sub(r, l + x + 1.0, t + y + h + 1.0 - d, 4.0, d, 0.0, 0.0, r.w as f32, d * k, WHITE);
        }
    }

    /// 窗口在格子里的东西上面（GuiWindow 是 z 更高的一层）。
    pub fn draw_over(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let Some(cur) = self.win else { return };
        let [wx, wy] = self.win_at();
        let (x0, y0) = (l + wx, t + wy);
        let m = [self.mouse[0] - wx, self.mouse[1] - wy];
        // 传输种类页签（在窗口后面）
        for (tt, tx, ty, left) in self.win_tabs() {
            if tt == cur {
                continue;
            }
            let hov = inside([tx + 4.0, ty + 4.0, 18.0, 18.0], m);
            inset(g, cv, x0 + tx, y0 + ty, left, TAB_TRANS[tt as usize], &format!("mek/gui/{}", TRANS_ICON[tt as usize]), hov);
        }
        // 影子、底
        if let Some(r) = g.tex("mek/gui/shadow") {
            cv.nine_slice(r, x0 - 3.0, y0 - 3.0, WIN_W + 6.0, WIN_H + 6.0, [4.0; 4], 0xBFFF_FFFF, false);
        }
        if let Some(r) = g.tex("mek/gui/base") {
            cv.nine_slice(r, x0, y0, WIN_W, WIN_H, [4.0; 4], WHITE, false);
        }
        // 关闭按钮（8×8，close.png 12×12）
        button_bg(g, cv, x0 + 6.0, y0 + 6.0, 8.0, 8.0, if inside([6.0, 6.0, 8.0, 8.0], m) { 2 } else { 1 }, WHITE);
        if let Some(r) = g.tex("mek/gui/button/close") {
            cv.blit(r, x0 + 6.0, y0 + 6.0, 8.0, 8.0);
        }
        // 标题
        let name = g.tr(&format!("transmission.mekanism.{}", TRANS_KEY[cur as usize]));
        let title = g.fill("configuration.mekanism.config_type", &[&name]);
        let w = g.text_width(&title);
        g.text(cv, &title, x0 + ((WIN_W - w) / 2.0).floor(), y0 + 5.0, TITLE, false);
        // 自动输出的小屏幕
        screen(g, cv, x0 + 38.0, y0 + 25.0, 80.0, 12.0);
        let cfg = self.mek.cfg(cur).copied();
        let eject_on = can_eject(self.k, cur);
        let line = if eject_on {
            let on = g.tr(if cfg.is_some_and(|c| c.eject) { "boolean.mekanism.on" } else { "boolean.mekanism.off" });
            g.fill("gui.mekanism.eject", &[&on])
        } else {
            g.tr("configuration.mekanism.no_eject")
        };
        screen_text(g, cv, x0 + 38.0, y0 + 25.0, 80.0, 12.0, &[line]);
        // 自动输出、清空按钮
        button_bg(g, cv, x0 + 136.0, y0 + 6.0, 14.0, 14.0, if !eject_on { 0 } else if inside([136.0, 6.0, 14.0, 14.0], m) { 2 } else { 1 }, WHITE);
        if let Some(r) = g.tex("mek/gui/button/auto_eject") {
            cv.blit(r, x0 + 136.0, y0 + 6.0, 14.0, 14.0);
        }
        button_bg(g, cv, x0 + 136.0, y0 + 95.0, 14.0, 14.0, if inside([136.0, 95.0, 14.0, 14.0], m) { 2 } else { 1 }, WHITE);
        if let Some(r) = g.tex("mek/gui/button/clear_sides") {
            cv.blit(r, x0 + 136.0, y0 + 95.0, 14.0, 14.0);
        }
        // 六个面
        for (r, bx, by) in SIDE_BTN {
            let d = cfg.map_or(dt::NONE, |c| c.sides[r]);
            let state = if inside([bx, by, 22.0, 22.0], m) { 2 } else { 1 };
            button_bg(g, cv, x0 + bx, y0 + by, 22.0, 22.0, state, button_tint(dt::COLOR[d as usize]));
            if let Some(s) = self.near[r] {
                g.item(cv, s, x0 + bx + 3.0, y0 + by + 3.0, 0.0);
            }
        }
        let s = g.tr("configuration.mekanism.slots");
        let w = g.text_width(&s);
        g.text(cv, &s, x0 + ((WIN_W - w) / 2.0).floor(), y0 + 120.0, SUBHEADING, false);
    }

    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) {
        let lines = self.tip(g, [mx - l, my - t]);
        if !lines.is_empty() {
            tooltip(g, cv, &lines, mx, my, false);
        }
    }

    fn tip(&self, g: &mut Gui, at: [f32; 2]) -> Vec<(String, u32)> {
        let w = |s: String| vec![(s, WHITE)];
        if let Some(cur) = self.win {
            let [wx, wy] = self.win_at();
            let m = [at[0] - wx, at[1] - wy];
            for (tt, tx, ty, _) in self.win_tabs() {
                if tt != cur && inside([tx + 4.0, ty + 4.0, 18.0, 18.0], m) {
                    return w(g.tr(&format!("transmission.mekanism.{}", TRANS_KEY[tt as usize])));
                }
            }
            if inside([6.0, 6.0, 8.0, 8.0], m) {
                return w(g.tr("gui.mekanism.close"));
            }
            if inside([38.0, 25.0, 80.0, 12.0], m) && !can_eject(self.k, cur) {
                return g.wrap(&g.tr("configuration.mekanism.no_eject.tooltip"), 200.0).into_iter().map(|s| (s, WHITE)).collect();
            }
            if inside([136.0, 6.0, 14.0, 14.0], m) {
                return w(g.tr("auto.mekanism.eject"));
            }
            if inside([136.0, 95.0, 14.0, 14.0], m) {
                // TooltipToggleButton：全一样（目标是 NONE）时说清空，不然说转一下
                let keys: &[&str] = if self.batch_target(cur, true, false) == dt::NONE { &["configuration.mekanism.side.clear", "configuration.mekanism.side.clear.all"] } else { &["configuration.mekanism.side.increment"] };
                return keys.iter().flat_map(|k| g.wrap(&g.tr(k), 200.0)).map(|s| (s, WHITE)).collect();
            }
            for (r, bx, by) in SIDE_BTN {
                if inside([bx, by, 22.0, 22.0], m) {
                    let d = self.mek.cfg(cur).map_or(dt::NONE, |c| c.sides[r]);
                    let mut v = vec![(g.tr(&format!("side.mekanism.{}", SIDE_KEY[r])), WHITE), (g.tr(&format!("side_data.mekanism.{}", dt::KEYS[d as usize])), 0xFF00_0000 | dt::COLOR[d as usize])];
                    if let Some(s) = self.near[r] {
                        v.push((g.item_name(s.id), WHITE));
                    }
                    return v;
                }
            }
            if self.window_covers(at[0], at[1]) {
                return vec![];
            }
        }
        for (tab, l, ty) in self.tabs() {
            if inside(self.tab_hit(l, ty), at) {
                return match tab {
                    Tab::SideConfig => w(g.tr("configuration.mekanism.side")),
                    Tab::Redstone => w(g.tr(["redstone_control.mekanism.disabled", "redstone_control.mekanism.high", "redstone_control.mekanism.low", "redstone_control.mekanism.pulse"][self.mek.rs.min(3) as usize])),
                    Tab::Security => {
                        let mode = g.tr("security.mekanism.public");
                        vec![(g.fill("tooltip.mekanism.security", &[&mode]), 0xFFAA_AAAA), (g.tr("owner.mekanism.none"), WHITE)]
                    }
                    Tab::EditMode => w(g.tr(["fluid_container.mekanism.both", "fluid_container.mekanism.fill", "fluid_container.mekanism.empty"][self.mek.n(2).clamp(0, 2) as usize])),
                };
            }
        }
        if let Some(r) = self.warning_tab()
            && inside(r, at)
        {
            let mut v = vec![(g.tr("gui.mekanism.issues"), 0xFFFF_FF55)];
            v.extend(self.warnings().into_iter().map(|k| (g.tr(k), WHITE)));
            return v;
        }
        if let Some(r) = self.energy_tab()
            && inside(r, at)
        {
            return match self.k {
                Kind::Cube(t) => {
                    let input = energy_text(g, self.mek.received);
                    let output = energy_text(g, CUBE[t.i()].1);
                    let unit = g.tr(if UNIT.load(Relaxed) == 0 { "energy.mekanism.joules" } else { "energy.mekanism.forge" });
                    vec![(g.fill("matrix.mekanism.input_rate", &[&input]), WHITE), (g.fill("gui.mekanism.max_output", &[&output]), WHITE), (g.fill("gui.mekanism.unit", &[&unit]), WHITE)]
                }
                _ => vec![
                    (g.fill("gui.mekanismgenerators.producing.amount", &[&energy_text(g, self.mek.n(gn::N_USED_ENERGY))]), WHITE),
                    (g.fill("gui.mekanism.max_output", &[&energy_text(g, self.mek.n(gn::GN_MAX_OUT))]), WHITE),
                ],
            };
        }
        match self.k {
            Kind::Cube(t) if inside([55.0, 18.0, 66.0, 50.0], at) => {
                let e = self.mek.energy;
                if e <= 0 {
                    return w(g.tr("gui.mekanism.empty"));
                }
                if e == i64::MAX {
                    return w(g.tr("gui.mekanism.infinite"));
                }
                w(g.fill("generic.mekanism.fraction", &[&energy_text(g, e), &energy_text(g, CUBE[t.i()].0)]))
            }
            Kind::FluidTank(_) if inside([48.0, 18.0, 66.0, 50.0], at) => {
                if self.tank.amount <= 0 {
                    return w(g.tr("gui.mekanism.empty"));
                }
                let name = super::ie::fluid_title(g, self.tank.fluid);
                if self.tier() == Tier::Creative {
                    return w(g.fill("generic.mekanism.stored", &[&name, &g.tr("gui.mekanism.infinite")]));
                }
                w(g.fill("generic.mekanism.stored.mb", &[&name, &grouped(self.tank.amount as i64)]))
            }
            Kind::Solar if inside([SOLAR_BAR[0], SOLAR_BAR[1], 6.0, SOLAR_BAR[2] + 2.0], at) => w(g.fill("generic.mekanism.fraction", &[&energy_text(g, self.mek.energy), &energy_text(g, gn::SOLAR_CAP)])),
            _ => vec![],
        }
    }
}

// ---------------- 元件 ----------------

/// BasicColorButton：颜色的 HSV 饱和度 −0.1、亮度 +0.1。
fn button_tint(rgb: u32) -> u32 {
    let (r, g, b) = (((rgb >> 16) & 255) as f32 / 255.0, ((rgb >> 8) & 255) as f32 / 255.0, (rgb & 255) as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    let (s, v) = ((s - 0.1).max(0.0), (max + 0.1).min(1.0));
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let q = |f: f32| (((f + m) * 255.0).round() as u32).min(255);
    0xFF00_0000 | q(r1) << 16 | q(g1) << 8 | q(b1)
}

/// button.png（200×60，三种状态各 20 高），九宫格切边 20×4（AbstractButton 的）。
fn button_bg(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, state: u32, c: u32) {
    let Some(r) = g.tex("mek/gui/button") else { return };
    if r.w == 0 {
        return;
    }
    let sub = Rect { x: r.x, y: r.y + state * 20, w: 200, h: 20 };
    let (sw, sh) = ((w / 2.0).min(20.0), (h / 2.0).min(4.0));
    cv.nine_slice(sub, x, y, w, h, [sw, sh, sw, sh], c, false);
}

/// GuiSideHolder：holder_left / holder_right（26×9，切边 4），按页签色染。
fn holder(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, h: f32, left: bool, c: u32) {
    if let Some(r) = g.tex(if left { "mek/gui/holder_left" } else { "mek/gui/holder_right" }) {
        cv.nine_slice(r, x, y, 26.0, h, [4.0; 4], c, false);
    }
}

/// GuiInsetElement：侧边栏 26×26 + 按钮底 + 图标（18×18，左边的往右挪 1，右边的往左挪 1）。
fn inset(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, left: bool, color: u32, icon: &str, hovered: bool) {
    holder(g, cv, x, y, 26.0, left, color);
    let bx = x + 4.0 + if left { 1.0 } else { -1.0 };
    button_bg(g, cv, bx, y + 4.0, 18.0, 18.0, if hovered { 2 } else { 1 }, WHITE);
    if let Some(r) = g.tex(icon) {
        cv.blit(r, bx, y + 4.0, 18.0, 18.0);
    }
}

/// renderExtendedTexture：(2s+1)² 的小图九宫格铺开。
fn extended(cv: &mut Canvas, r: Rect, x: f32, y: f32, w: f32, h: f32, side: f32) {
    cv.nine_slice(r, x, y, w, h, [side; 4], WHITE, false);
}

/// GuiInnerScreen 的底（inner_screen.png，切边 32）。
fn screen(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    if let Some(r) = g.tex("mek/gui/inner_screen") {
        let (sw, sh) = ((w / 2.0).min(32.0).floor(), (h / 2.0).min(32.0).floor());
        cv.nine_slice(r, x, y, w, h, [sw, sh, sw, sh], WHITE, false);
    }
}

/// GuiInnerScreen 的字：缩到 0.8、左边空 5、行距 2、整体竖直居中。
fn screen_text(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, lines: &[String]) {
    const K: f32 = 0.8;
    let lh = 8.0 * K;
    let total = lines.len() as f32 * lh + (lines.len().saturating_sub(1)) as f32 * 2.0;
    let mut yy = y + (h - total) / 2.0;
    let old = cv.clip(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0);
    for s in lines {
        let p = glam::Vec2::new(x + 5.0, yy) * cv.scale;
        let prev = cv.xf;
        cv.xf = Some(prev.unwrap_or(glam::Affine2::IDENTITY) * glam::Affine2::from_translation(p) * glam::Affine2::from_scale(glam::Vec2::splat(K)) * glam::Affine2::from_translation(-p));
        g.text(cv, s, x + 5.0, yy, SCREEN, false);
        cv.xf = prev;
        yy += lh + 2.0;
    }
    cv.unclip(old);
}

/// 动画贴图（竖着一条）现在这一帧的 v 起点；frametime 按刻。
fn frame(r: Rect, frametime: u128) -> f32 {
    let frames = (r.h / r.w.max(1)).max(1);
    ((ms() / (50 * frametime)) as u32 % frames * r.w) as f32
}

/// drawTiledSprite：16×16 一块地从下往上铺（UP_RIGHT：最上面的零头取图的下半截）。
fn tiled(cv: &mut Canvas, r: Rect, x: f32, y: f32, w: f32, h: f32, c: u32) {
    if r.w == 0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let v0 = frame(r, 2);
    let s = 16.0;
    let ts = r.w as f32;
    let mut yy = 0.0;
    while yy < h {
        let ch = (h - yy).min(s);
        let mut xx = 0.0;
        while xx < w {
            let cw = (w - xx).min(s);
            cv.blit_sub(r, x + xx, y + h - yy - ch, cw, ch, 0.0, v0 + (s - ch) / s * ts, cw / s * ts, ch / s * ts, c);
            xx += s;
        }
        yy += s;
    }
}

/// GuiGauge：外框（normal.png 九宫格）、从下往上铺的内容、刻度盖子。
#[allow(clippy::too_many_arguments)]
fn gauge(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32, overlay: &str, icon: &str, c: u32, scale: i32) {
    if let Some(r) = g.tex("mek/gui/gauge/normal") {
        extended(cv, r, x, y, w, h, 2.0);
    }
    if scale > 0
        && !icon.is_empty()
        && let Some(r) = g.tex(icon)
    {
        let s = scale as f32;
        tiled(cv, r, x + 1.0, y + 1.0 + (h - 2.0 - s), w - 2.0, s, c);
    }
    if let Some(r) = g.tex(&format!("mek/gui/gauge/{overlay}")) {
        cv.blit(r, x + 1.0, y + 1.0, w - 2.0, h - 2.0);
    }
}

/// TextUtils.format：千位逗号。
fn grouped(n: i64) -> String {
    let s = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// EnergyDisplay.of：按客户端单位换算，UnitDisplayUtils.getDisplayShort（截到两位小数，Java 的 double 写法）。
pub fn energy_text(g: &Gui, joules: i64) -> String {
    if joules == i64::MAX {
        return g.tr("gui.mekanism.infinite");
    }
    let fe = UNIT.load(Relaxed) == 1;
    let sym = g.tr(if fe { "energy.mekanism.forge.short" } else { "energy.mekanism.joules.short" });
    let v = if fe { joules as f64 / mk::FE_RATE } else { joules as f64 };
    short_unit(v, &sym)
}

/// UnitDisplayUtils.getDisplayShort：k/M/G… 前缀、截到两位小数。
pub fn short_unit(v: f64, sym: &str) -> String {
    if v == 0.0 {
        return format!("0.0 {sym}");
    }
    const PRE: [&str; 9] = ["", "k", "M", "G", "T", "P", "E", "Z", "Y"];
    let mut i = 0;
    let mut x = v.abs();
    while i + 1 < PRE.len() && x >= 1000.0 {
        x /= 1000.0;
        i += 1;
    }
    // 不到 1 的：m、µ … 这里的能量最少 1/2.5 FE，到 m 就够了
    let (x, pre) = if v.abs() < 1.0 { (v.abs() * 1000.0, "m") } else { (x, PRE[i]) };
    let r = (x * 100.0).trunc() / 100.0;
    let num = if r.fract() == 0.0 { format!("{r:.1}") } else { format!("{r}") };
    format!("{}{num} {pre}{sym}", if v < 0.0 { "-" } else { "" })
}
