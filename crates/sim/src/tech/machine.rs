//! 沉浸工程的多方块机器（各个 *Logic）。机器的东西都存在主方块的方块实体里：
//! items = 物品格，tech.tanks = 储罐，tech.energy = 电，tech.v = 各自的整数字段（见各台机器）。
//!
//! 右键任意一格：有界面的开主方块的界面（MultiblockGui.click）。

use super::fluid::{self, Fs, Tank};
use super::recipe::{self, ALLOY, BLAST, COKE};
use crate::rules::rules;
use crate::item::Stack;
use crate::place::Edits;
use crate::uses::{Did, Hand, Menu};
use crate::place::Use;
use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// 机器种类（按成形后的方块名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mb {
    CokeOven,
    BlastFurnace,
    AdvBlastFurnace,
    AlloySmelter,
    MetalPress,
    Crusher,
    Sawmill,
    Squeezer,
    Fermenter,
    Refinery,
    Mixer,
    Bottling,
    ArcFurnace,
    Assembler,
    AutoWorkbench,
    Silo,
    Tank,
    DieselGenerator,
    LightningRod,
    ChunkLoader,
    RadioTower,
    /// 货架（24 个箱子）。
    Shelf,
    /// 工程师工作台（不是多方块，只借界面）。
    Workbench,
    /// 木箱、加固木箱（不是多方块，只借界面）。
    Crate,
    Sorter,
    FluidSorter,
    Batcher,
    Excavator,
    BucketWheel,
    /// 逻辑单元、电路台（不是多方块，只借界面）。
    LogicUnit,
    CircuitTable,
    /// 园艺玻璃罩（不是多方块，只借界面）。
    Cloche,
    /// 工具箱（不是多方块，只借界面）。
    Toolbox,
    /// 工作台（不是多方块，只借界面）。
    CraftTable,
    /// 沉浸原油：钻井架、抽油机。
    Derrick,
    Pumpjack,
    /// 沉浸原油：蒸馏塔、焦化装置、加氢处理器、储油罐。
    DistillationTower,
    Coker,
    Hydrotreater,
    OilTank,
}

pub fn mb_of(id: BlockId) -> Option<Mb> {
    Some(match reg().block(id).name {
        "coke_oven" => Mb::CokeOven,
        "ie_blast_furnace" => Mb::BlastFurnace,
        "advanced_blast_furnace" => Mb::AdvBlastFurnace,
        "alloy_smelter" => Mb::AlloySmelter,
        "metal_press" => Mb::MetalPress,
        "ie_crusher" => Mb::Crusher,
        "sawmill" => Mb::Sawmill,
        "squeezer" => Mb::Squeezer,
        "fermenter" => Mb::Fermenter,
        "refinery" => Mb::Refinery,
        "mixer" => Mb::Mixer,
        "bottling_machine" => Mb::Bottling,
        "arc_furnace" => Mb::ArcFurnace,
        "assembler" => Mb::Assembler,
        "auto_workbench" => Mb::AutoWorkbench,
        "silo" => Mb::Silo,
        "tank" => Mb::Tank,
        "diesel_generator" => Mb::DieselGenerator,
        "ie_lightning_rod" => Mb::LightningRod,
        "chunk_loader" => Mb::ChunkLoader,
        "radio_tower" => Mb::RadioTower,
        "shelf" => Mb::Shelf,
        "ie_workbench" => Mb::Workbench,
        "crate" | "reinforced_crate" => Mb::Crate,
        "sorter" => Mb::Sorter,
        "fluid_sorter" => Mb::FluidSorter,
        "item_batcher" => Mb::Batcher,
        "excavator" => Mb::Excavator,
        "bucket_wheel" => Mb::BucketWheel,
        "logic_unit" => Mb::LogicUnit,
        "circuit_table" => Mb::CircuitTable,
        "cloche" => Mb::Cloche,
        "toolbox_block" => Mb::Toolbox,
        "craftingtable" => Mb::CraftTable,
        "derrick" => Mb::Derrick,
        "pumpjack" => Mb::Pumpjack,
        "distillation_tower" => Mb::DistillationTower,
        "coker_unit" => Mb::Coker,
        "hydrotreater" => Mb::Hydrotreater,
        "oiltank" => Mb::OilTank,
        _ => return None,
    })
}

impl Mb {
    /// 物品格数。
    pub fn slots(self) -> usize {
        match self {
            Mb::CokeOven | Mb::BlastFurnace | Mb::AdvBlastFurnace | Mb::AlloySmelter => 4,
            // 金属压床：模具放在第 0 格（界面没有）
            Mb::MetalPress => 1,
            Mb::Crusher | Mb::Bottling => 0,
            // 锯片
            Mb::Sawmill => 1,
            // 8 原料、产物、空桶、满桶
            Mb::Squeezer | Mb::Fermenter => 11,
            // 催化剂、空桶、满桶
            Mb::Refinery => 3,
            Mb::Mixer => 8,
            Mb::ArcFurnace => super::arcfurnace::SLOTS,
            Mb::Assembler => super::assembler::SLOTS,
            Mb::Workbench => super::workbench::slots(),
            Mb::AutoWorkbench => super::autoworkbench::SLOTS,
            // 筒仓：存的那样东西（数量在 v[0]）
            Mb::Silo | Mb::ChunkLoader => 1,
            Mb::Shelf => super::crates::NUM_CRATES,
            Mb::Crate => super::crates::SLOTS,
            Mb::Sorter => super::sorter::FILTERS,
            Mb::FluidSorter => 0,
            Mb::Batcher => super::batcher::SLOTS,
            Mb::Tank | Mb::DieselGenerator | Mb::LightningRod | Mb::RadioTower | Mb::Excavator => 0,
            // 8 个斗
            Mb::BucketWheel => 8,
            Mb::LogicUnit => super::logic::UNIT_SLOTS,
            Mb::CircuitTable => super::logic::TABLE_SLOTS,
            Mb::Cloche => super::cloche::SLOTS,
            Mb::Toolbox => super::toolbox::SLOTS,
            Mb::CraftTable => super::craftingtable::SLOTS,
            // 管子
            Mb::Derrick => 1,
            Mb::Pumpjack => 0,
            // 满桶进、空桶出、空桶进、满桶出（焦化装置前面多一格原料）
            Mb::DistillationTower => 4,
            Mb::Coker => 5,
            Mb::Hydrotreater | Mb::OilTank => 0,
        }
    }

    /// 储罐的容量。
    pub fn tanks(self) -> &'static [i32] {
        match self {
            Mb::CokeOven => &[12000],
            Mb::Squeezer | Mb::Fermenter => &[super::squeezer::TANK],
            Mb::Refinery => &[super::refinery::TANK; 3],
            Mb::Bottling => &[super::bottling::TANK],
            Mb::Assembler => &[super::assembler::TANK; 3],
            Mb::Tank => &[super::storage::TANK_CAP],
            Mb::DieselGenerator => &[super::diesel::TANK],
            Mb::Cloche => &[super::cloche::TANK],
            Mb::Derrick => &[super::petroleum::DERRICK_TANK],
            // 蒸馏塔：原料罐；产物的多液体罐接在后面（个数不定）
            Mb::DistillationTower => &[super::refining::DT_TANK],
            Mb::Coker => {
                use super::refining::{CK_BUFFER, CK_CHAMBER_TANK};
                &[CK_BUFFER, CK_BUFFER, CK_CHAMBER_TANK, CK_CHAMBER_TANK]
            }
            Mb::Hydrotreater => &[super::refining::HT_TANK; 3],
            Mb::OilTank => &[super::refining::OT_TANK],
            _ => &[],
        }
    }

    /// 有没有界面（IEMultiblockBuilder.gui）。
    pub fn gui(self) -> bool {
        matches!(self, Mb::CokeOven | Mb::BlastFurnace | Mb::AdvBlastFurnace | Mb::AlloySmelter | Mb::Squeezer | Mb::Fermenter | Mb::Refinery | Mb::Mixer | Mb::ArcFurnace | Mb::Assembler | Mb::Workbench | Mb::AutoWorkbench | Mb::ChunkLoader | Mb::RadioTower | Mb::Shelf | Mb::Crate | Mb::Sorter | Mb::FluidSorter | Mb::Batcher | Mb::LogicUnit | Mb::CircuitTable | Mb::Cloche | Mb::Toolbox | Mb::CraftTable | Mb::Derrick | Mb::DistillationTower | Mb::Coker | Mb::Hydrotreater)
    }
}

/// 机器的格数（界面、存档用）；不是机器 = 0。
pub fn mb_slots(id: BlockId) -> usize {
    mb_of(id).map_or(0, |m| m.slots())
}

impl Edits<'_> {
    /// 主方块的物品格和储罐备齐（老存档、刚成形）。
    pub fn mb_prepare(&mut self, m: IVec3, k: Mb) {
        let be = self.entity(m);
        if be.items.len() < k.slots() {
            be.items.resize(k.slots(), None);
        }
        let fresh = be.tech.is_none();
        let t = be.tech.get_or_insert_with(Default::default);
        // RSState.disabledByDefault：要有红石信号才干活
        if fresh && matches!(k, Mb::Silo | Mb::Tank | Mb::OilTank) {
            t.v[7] = 1;
        }
        if fresh && k == Mb::OilTank {
            t.v[0] = super::refining::OT_DEFAULT_PORTS;
        }
        if t.tanks.len() < k.tanks().len() {
            t.tanks.resize(k.tanks().len(), Tank::default());
        }
    }

    /// 多方块的主方块每刻走一次（IServerTickableComponent.tickServer）。返回 false = 不用再走了。
    pub(crate) fn tick_mb(&mut self, p: IVec3, id: BlockId) -> bool {
        if reg().is(id, "multiblockslave", "true") {
            return false;
        }
        let Some(k) = mb_of(id) else { return false };
        self.mb_prepare(p, k);
        match k {
            Mb::CokeOven => self.coke_tick(p, id),
            Mb::BlastFurnace | Mb::AdvBlastFurnace | Mb::AlloySmelter => self.furnace_tick(p, id, k),
            Mb::Sawmill => self.sawmill_tick(p, id),
            Mb::Squeezer | Mb::Fermenter => self.squeeze_tick(p, id, k),
            Mb::Refinery => self.refinery_tick(p, id),
            Mb::Mixer => self.mixer_tick(p, id),
            Mb::Bottling => self.bottling_tick(p, id),
            Mb::ArcFurnace => self.arc_tick(p, id),
            Mb::Assembler => self.assembler_tick(p, id),
            Mb::Workbench | Mb::Shelf | Mb::Crate | Mb::Sorter | Mb::FluidSorter | Mb::Batcher | Mb::LogicUnit | Mb::CircuitTable | Mb::Cloche | Mb::Toolbox | Mb::CraftTable => return false,
            Mb::AutoWorkbench => self.auto_workbench_tick(p, id),
            Mb::Silo => self.silo_tick(p, id),
            Mb::Tank => self.tank_tick(p, id),
            Mb::DieselGenerator => self.diesel_tick(p, id),
            Mb::LightningRod => self.lightning_tick(p, id),
            Mb::ChunkLoader => self.chunk_loader_tick(p, id),
            Mb::RadioTower => self.radio_tick(p, id),
            Mb::Excavator => self.excavator_tick(p, id),
            Mb::BucketWheel => self.wheel_tick(p),
            Mb::Derrick => self.derrick_tick(p, id),
            Mb::Pumpjack => self.pumpjack_tick(p, id),
            Mb::DistillationTower => self.distill_tick(p, id),
            Mb::Coker => self.coker_tick(p, id),
            Mb::Hydrotreater => self.hydro_tick(p, id),
            Mb::OilTank => self.oiltank_tick(p, id),
            Mb::MetalPress | Mb::Crusher => self.press_tick(p, id, k),
        }
        // 沉浸原油：自动润滑器、润滑剂罐
        self.lube_tick(p, id, k);
        self.mb_comparator_tick(p, id, k);
        true
    }

    /// 金属压床、粉碎机：加工队列走一刻，在不在干活变了就同步。
    pub(crate) fn press_tick(&mut self, p: IVec3, id: BlockId, k: Mb) {
        let on = self.mb_rs_enabled(p, id, k.rs_ports());
        let active = self.proc_tick(p, id, k, on);
        let t = self.tech(p);
        if (t.v[0] != 0) != active {
            t.v[0] = active as i32;
            self.lv.mark(p);
        }
    }

    /// ComparatorManager.tickServer / LayeredComparatorOutput.update：读数变了的口通知旁边的比较器。
    fn mb_comparator_tick(&mut self, m: IVec3, id: BlockId, k: Mb) {
        let now = self.mb_comparators(m, k);
        if now.is_empty() {
            return;
        }
        let old = self.lv.mb_cmp.get(&m).cloned().unwrap_or_default();
        if old == now.iter().map(|x| x.1).collect::<Vec<_>>() {
            return;
        }
        for (i, &(here, v)) in now.iter().enumerate() {
            if old.get(i) != Some(&v)
                && let Some(q) = self.mb_abs(m, id, here)
            {
                self.analog_changed(q);
            }
        }
        self.lv.mb_cmp.insert(m, now.iter().map(|x| x.1).collect());
    }

    /// 各比较器口（模板坐标）和读数（IEMultiblockLogic 里登记的 comparator）。
    fn mb_comparators(&self, m: IVec3, k: Mb) -> Vec<(IVec3, u8)> {
        let Some(be) = self.lv.entities.get(&m) else { return Vec::new() };
        let items = &be.items;
        let t = be.tech.as_deref();
        // Utils.calcRedstoneFromInventory / SimpleComparatorValue.inventory：格子 from..from+n
        let inv = |from: usize, n: usize| crate::redstone::fullness((from..from + n).map(|i| items.get(i).unwrap_or(&None)));
        // 剩多少耐久（没有 = 0）
        let wear = |s: Option<Stack>| s.map_or(0.0, |s| if s.durability() == 0 { 1.0 } else { 1.0 - s.damage as f32 / s.durability() as f32 });
        let one = |at: IVec3, v: u8| vec![(at, v)];
        match k {
            Mb::Crusher => {
                let fill = t.map_or(0, |t| t.procs.len()) as f32 / k.ctx().max_queue as f32;
                one(IVec3::new(0, 1, 2), ((fill * 14.0).ceil() as i32 + (fill > 0.0) as i32) as u8)
            }
            Mb::Squeezer | Mb::Fermenter | Mb::Mixer => one(IVec3::new(2, 1, 2), inv(0, 8)),
            Mb::Assembler => {
                let v = inv(0, 18);
                vec![(IVec3::new(0, 0, 1), v), (IVec3::new(2, 0, 1), v)]
            }
            Mb::AutoWorkbench => one(IVec3::new(1, 0, 2), inv(1, 16)),
            Mb::Sawmill => one(IVec3::new(0, 1, 2), (wear(items.first().copied().flatten()) * 15.0).ceil() as u8),
            Mb::ArcFurnace => {
                let e = super::arcfurnace::ELECTRODES.map(|i| wear(items.get(i).copied().flatten()) as f64).fold(f64::INFINITY, f64::min);
                vec![(IVec3::new(0, 1, 4), inv(0, 12)), (IVec3::new(2, 4, 2), (e.max(0.0) as f32 * 15.0).ceil() as u8)]
            }
            // makeForSiloLike：主方块 (1,0,1) 按总量，每层一圈 8 格按这层装了多少
            // 储油罐：主方块 (2,0,3)，每层 5×5 一圈（不含中间）
            Mb::Silo | Mb::Tank | Mb::OilTank => {
                let (v, max, layers, c, r) = match k {
                    Mb::Silo => (t.map_or(0, |t| t.v[0]) as f64, super::storage::SILO_MAX as f64, 6, IVec3::new(1, 0, 1), 1),
                    Mb::Tank => (t.and_then(|t| t.tanks.first()).map_or(0, |x| x.amount) as f64, super::storage::TANK_CAP as f64, 4, IVec3::new(1, 0, 1), 1),
                    _ => (t.and_then(|t| t.tanks.first()).map_or(0, |x| x.amount) as f64, super::refining::OT_TANK as f64, 3, super::refining::OT_MASTER, 2),
                };
                let size = max / layers as f64;
                let mut out = vec![(c, (15.0 * v / max) as u8)];
                for l in 0..layers {
                    let lv = (15.0 * (v - l as f64 * size) / size).clamp(0.0, 15.0) as u8;
                    for x in -r..=r {
                        for z in -r..=r {
                            if x != 0 || z != 0 {
                                out.push((c + IVec3::new(x, l, z), lv));
                            }
                        }
                    }
                }
                out
            }
            Mb::Coker => one(super::refining::CK_REDSTONE, super::refining::coker_comparator(items)),
            _ => Vec::new(),
        }
    }

    /// 比较器读多方块的一格（MultiblockBEHelper.getComparatorValue）：不是比较器口 = 0。
    pub fn mb_analog(&self, p: IVec3, id: BlockId) -> u8 {
        let Some(k) = mb_of(id) else { return 0 };
        let Some((m, here)) = self.mb_master(p, id) else { return 0 };
        // 筒仓、储罐的主方块那格两样都算时以后写的为准（setComparatorOutputFor 覆盖）：层 0 那圈不含 (1,0,1)，不冲突
        self.mb_comparators(m, k).into_iter().rev().find(|x| x.0 == here).map_or(0, |x| x.1)
    }

    /// 右键多方块（MultiblockBEHelper.click）：红石口用螺丝刀反相；金属压床换模具；有界面的打开。
    pub(crate) fn ie_mb_use(&mut self, u: &Use, h: &mut Hand) -> Option<Did> {
        let id = self.get(u.pos);
        let k = mb_of(id)?;
        let (m, here) = self.mb_master(u.pos, id)?;
        self.mb_prepare(m, k);
        let held = h.held.map(|s| s.name()).unwrap_or("");
        // RedstoneControl.click
        if held == "screwdriver" && k.rs_ports().contains(&here) {
            let t = self.tech(m);
            t.v[7] ^= 1;
            let inv = t.v[7] != 0;
            h.say = Some((if inv { "chat.immersiveengineering.info.rsControl.invertedOn" } else { "chat.immersiveengineering.info.rsControl.invertedOff" }, Vec::new()));
            return Some(Did::Done);
        }
        // MetalPressLogic.click：潜行空手取下模具；拿着模具换上
        if k == Mb::MetalPress {
            let old = self.lv.entities[&m].items[0];
            let new = if h.shift && old.is_some() {
                Some(None)
            } else {
                h.held.filter(|s| recipe::is_mold(s.id)).map(|s| Some(Stack { count: 1, ..s }))
            };
            let Some(new) = new else { return Some(Did::Pass) };
            self.entity(m).items[0] = new;
            if new.is_some() {
                h.spend();
            }
            if let Some(o) = old {
                if h.held.is_none() {
                    *h.held = Some(o);
                } else {
                    h.give.push(o);
                }
            }
            self.lv.mark(m);
            return Some(Did::Done);
        }
        if k == Mb::Sawmill {
            return Some(self.sawmill_click(m, id, h).unwrap_or(Did::Pass));
        }
        if k == Mb::Refinery
            && let Some(d) = self.refinery_click(m, here, h)
        {
            return Some(d);
        }
        if k == Mb::Bottling {
            return Some(self.bottling_click(m, h).unwrap_or(Did::Pass));
        }
        if k == Mb::OilTank {
            return Some(self.oiltank_click(m, here, h));
        }
        if k == Mb::Shelf {
            return Some(self.shelf_click(m, here, u.pos, h));
        }
        // SheetmetalTankLogic.click：FluidUtils.interactWithFluidHandler（哪一格都行）
        if k == Mb::Tank {
            let t = self.tech(m);
            if fluid::bucket_use(&mut t.tanks[0], super::storage::TANK_CAP, h, true, true) {
                self.lv.mark(m);
                return Some(Did::Done);
            }
            return Some(Did::Pass);
        }
        if k.gui() {
            self.mb_prepare(m, k);
            return Some(Did::Open(Menu::Device(m)));
        }
        None
    }

    /// 拆了：主方块里的东西撒出来（dropExtraItems）。
    pub(crate) fn mb_spill(&mut self, master: IVec3, block: BlockId) {
        // 装配机的配方格只是样子，不掉
        // 这时主方块可能已经换掉了：按模板的方块认
        if mb_of(block) == Some(Mb::Silo) {
            for s in self.silo_spill(master) {
                self.lv.events.push(crate::level::Event::Pop { pos: master, stack: s });
            }
            if let Some(be) = self.lv.entities.get_mut(&master) {
                be.items.clear();
            }
            return;
        }
        // 斗轮斗里的东西不掉（BucketWheelLogic 没有 dropExtraItems）
        let keep = match mb_of(block) {
            Some(Mb::Assembler) => super::assembler::PATTERN0,
            Some(Mb::BucketWheel) => 0,
            _ => usize::MAX,
        };
        let Some(be) = self.lv.entities.get_mut(&master) else { return };
        let mut items = std::mem::take(&mut be.items);
        items.truncate(keep);
        // 粉碎机、灌装机：队列里正在走的东西也掉（inputItems）；别的机器在外面走的就没了
        if matches!(mb_of(block), Some(Mb::Crusher | Mb::Bottling))
            && let Some(t) = be.tech.as_mut()
        {
            items.extend(std::mem::take(&mut t.procs).into_iter().flat_map(|p| p.items).map(Some));
        }
        for s in items.into_iter().flatten() {
            self.lv.events.push(crate::level::Event::Pop { pos: master, stack: s });
        }
    }

    // ---------------- 焦炉（CokeOvenLogic） ----------------
    // 格子：0 原料、1 产物、2 空桶、3 装满的桶；储罐 12000（杂酚油）。v0 = processMax，v1 = process。

    /// getRecipe：原料有配方，产物放得下，杂酚油装得下。
    fn coke_recipe(&self, m: IVec3) -> Option<usize> {
        let be = self.lv.entities.get(&m)?;
        let input = be.items[0]?;
        let r = recipe::coke(&input)?;
        let rec = &COKE[r];
        let out_ok = match be.items[1] {
            None => true,
            Some(o) => o.id == rec.out.id && o.count as u32 + rec.out.count as u32 <= 64,
        };
        let tank = be.tech.as_ref()?.tanks[0];
        (out_ok && tank.amount + rec.creosote <= 12000).then_some(r)
    }

    fn coke_tick(&mut self, m: IVec3, id: BlockId) {
        let before = reg().is(id, "active", "true");
        let mut active = before;
        let v = self.tech(m).v;
        let (mut process, mut max) = (v[1], v[0]);
        if process > 0 {
            if self.lv.entities[&m].items[0].is_none() {
                (process, max, active) = (0, 0, false);
            } else {
                match self.coke_recipe(m) {
                    Some(r) if COKE[r].time == max => process -= 1,
                    _ => (process, max, active) = (0, 0, false),
                }
            }
        } else {
            if before {
                if let Some(r) = self.coke_recipe(m) {
                    let rec = &COKE[r];
                    let be = self.lv.entities.get_mut(&m).unwrap();
                    let item_space = be.items[1].map_or(64, |o| o.count as i32);
                    let tank = &mut be.tech.as_mut().unwrap().tanks[0];
                    let fluid_space = tank.space(12000);
                    let space = (item_space / rec.out.count as i32).min(if rec.creosote > 0 { fluid_space / rec.creosote } else { i32::MAX });
                    let input = be.items[0].unwrap();
                    let n = space.min((input.count as i32).min(rec.input.count as i32)).max(0);
                    be.items[0] = input.with(input.count - n as u8);
                    let made = rec.out.count as i32 * n;
                    be.items[1] = match be.items[1] {
                        Some(o) => o.with((o.count as i32 + made).min(255) as u8),
                        None => Stack::new(rec.out.id, 0).with(made as u8),
                    };
                    tank.fill(Fs::new(fluid::fluid("immersiveengineering:creosote"), rec.creosote * n), 12000, true);
                }
                max = 0;
                active = false;
            }
            if let Some(r) = self.coke_recipe(m) {
                process = COKE[r].time;
                max = process;
                active = true;
            }
        }
        {
            let be = self.lv.entities.get_mut(&m).unwrap();
            let t = be.tech.as_mut().unwrap();
            (t.v[1], t.v[0]) = (process, max);
            if t.tanks[0].amount > 0 {
                let mut tank = t.tanks[0];
                if fluid::fill_container(&mut tank, &mut be.items, 2, 3) {
                    be.tech.as_mut().unwrap().tanks[0] = tank;
                }
            }
        }
        // 着火的声音（1/24 的机会）
        if active && self.lv.float() < 1.0 / 24.0 {
            if let Some(at) = self.mb_abs(m, id, IVec3::ONE) {
                let (vol, pitch) = (0.5 + self.lv.float() * 0.5, self.lv.float() * 0.7 + 0.3);
                self.lv.sound_at(at.as_dvec3() + DVec3::splat(0.5), "block.fire.ambient", vol, pitch);
            }
        }
        if before != active {
            self.mb_set_active(m, id, active);
        }
    }

    // ---------------- 高炉、改良高炉、合金窑（FurnaceHandler） ----------------
    // 高炉：0 原料、1 燃料、2 钢、3 炉渣；合金窑：0、1 原料、2 燃料、3 产物。
    // v0 = process，v1 = processMax，v2 = burnTime，v3 = lastBurnTime。

    /// cachedRecipe → getRecipe：有配方并且产物放得下。
    fn furnace_recipe(&self, m: IVec3, k: Mb) -> Option<FRec> {
        let items = &self.lv.entities.get(&m)?.items;
        let r = match k {
            Mb::AlloySmelter => FRec::Alloy(recipe::alloy(&items[0]?, &items[1]?)?),
            _ => FRec::Blast(recipe::blast(&items[0]?)?),
        };
        for (out, slot) in r.outputs(k) {
            if let Some(cur) = items[slot]
                && (cur.id != out.id || cur.count as u32 + out.count as u32 > 64)
            {
                return None;
            }
        }
        Some(r)
    }

    fn furnace_tick(&mut self, m: IVec3, id: BlockId, k: Mb) {
        let was = reg().is(id, "active", "true");
        let v = self.tech(m).v;
        let (mut process, mut max, mut burn, mut last) = (v[0], v[1], v[2], v[3]);
        let mut active = false;
        let inputs: &[usize] = if k == Mb::AlloySmelter { &[0, 1] } else { &[0] };
        if burn > 0 {
            let mut speed = 1;
            if process > 0 {
                speed = self.furnace_speed(m, id, k);
            }
            burn -= speed;
            if process > 0 {
                let empty = inputs.iter().any(|&i| self.lv.entities[&m].items[i].is_none());
                if empty {
                    (process, max) = (0, 0);
                } else {
                    match self.furnace_recipe(m, k) {
                        Some(r) if r.time() != max => (max, process) = (0, 0),
                        _ => {
                            process -= speed;
                            speed = 0;
                            active = true;
                        }
                    }
                }
            }
            if process <= 0 {
                if max > 0 {
                    self.furnace_io(m, k, inputs);
                    max = 0;
                    burn -= process;
                }
                if let Some(r) = self.furnace_recipe(m, k) {
                    let time = r.time();
                    process = time - speed;
                    max = time;
                    active = true;
                }
            }
        }
        if burn <= 0 && self.furnace_recipe(m, k).is_some() {
            let fs = if k == Mb::AlloySmelter { 2 } else { 1 };
            let items = &mut self.lv.entities.get_mut(&m).unwrap().items;
            if let Some(fuel) = items[fs] {
                let added = if k == Mb::AlloySmelter { rules().fuel(fuel.id) as i32 } else { recipe::blast_fuel(&fuel) };
                if added > 0 {
                    last = added;
                    burn += last;
                    let rem = rules().remainder(fuel.id);
                    items[fs] = if rem.is_some() && fuel.count == 1 { rem } else { fuel.with(fuel.count - 1) };
                }
            }
        }
        if !active && k == Mb::AdvBlastFurnace {
            for h in HEATERS {
                if let Some(q) = self.mb_abs(m, id, h) {
                    self.preheater_off(q);
                }
            }
        }
        let t = self.tech(m);
        (t.v[0], t.v[1], t.v[2], t.v[3]) = (process, max, burn, last);
        if active != was {
            self.mb_set_active(m, id, active);
        }
        // 改良高炉：每 8 刻把钢和炉渣往前后的容器里推
        if k == Mb::AdvBlastFurnace && self.lv.time % 8 == 0 {
            for (slot, at, face) in [(2, IVec3::new(1, 0, -1), IVec3::NEG_Z), (3, IVec3::new(1, 0, 3), IVec3::Z)] {
                let Some(s) = self.lv.entities[&m].items[slot] else { continue };
                let (Some(q), Some(side)) = (self.mb_abs(m, id, at), self.mb_dir(m, id, face)) else { continue };
                if !self.is_container(q) {
                    continue;
                }
                let left = self.put_into(q, side, s);
                self.lv.entities.get_mut(&m).unwrap().items[slot] = left;
            }
        }
    }

    /// doRecipeIO：原料按配方要的数量扣掉，产物加上。
    fn furnace_io(&mut self, m: IVec3, k: Mb, inputs: &[usize]) {
        let Some(r) = self.furnace_recipe(m, k) else { return };
        let ings = r.inputs();
        let items = &mut self.lv.entities.get_mut(&m).unwrap().items;
        for &i in inputs {
            let Some(s) = items[i] else { continue };
            let need = ings.iter().find(|g| g.test_size(&s)).map_or(0, |g| g.count);
            items[i] = s.with(s.count.saturating_sub(need));
        }
        for (out, slot) in r.outputs(k) {
            items[slot] = match items[slot] {
                Some(c) => c.with(c.count + out.count),
                None => Some(out),
            };
        }
    }

    /// getProcessSpeed：改良高炉每台有电的预热器 +1。
    fn furnace_speed(&mut self, m: IVec3, id: BlockId, k: Mb) -> i32 {
        if k != Mb::AdvBlastFurnace {
            return 1;
        }
        let mut n = 1;
        for h in HEATERS {
            if let Some(q) = self.mb_abs(m, id, h) {
                n += self.preheater_speedup(q);
            }
        }
        n
    }

    /// BlastFurnacePreheaterBlockEntity.doSpeedup：有 32 FE 就吃掉、转起来。
    fn preheater_speedup(&mut self, q: IVec3) -> i32 {
        if super::tk(self.get(q)) != super::Tk::Preheater {
            return 0;
        }
        let t = self.tech(q);
        if t.energy >= PREHEATER_USE {
            t.energy -= PREHEATER_USE;
            if t.v[0] == 0 {
                t.v[0] = 1;
                self.lv.mark(q);
            }
            1
        } else {
            self.preheater_off(q);
            0
        }
    }

    pub(crate) fn preheater_off(&mut self, q: IVec3) {
        if super::tk(self.get(q)) == super::Tk::Preheater && self.tech_ref(q).is_some_and(|t| t.v[0] != 0) {
            self.tech(q).v[0] = 0;
            self.lv.mark(q);
        }
    }

    /// 改良高炉两边的预热器转不转（BlastFurnaceMenu.leftHeater / rightHeater）。
    pub fn heaters_active(&self, m: IVec3) -> [bool; 2] {
        let id = self.get(m);
        HEATERS.map(|h| self.mb_abs(m, id, h).is_some_and(|q| super::tk(self.get(q)) == super::Tk::Preheater && self.tech_ref(q).is_some_and(|t| t.v[0] != 0)))
    }
}

/// AdvBlastFurnaceLogic.HEATER_OFFSETS。
const HEATERS: [IVec3; 2] = [IVec3::new(-1, 0, 1), IVec3::new(3, 0, 1)];

/// IEServerConfig.MACHINES.preheater_consumption。
pub const PREHEATER_USE: i64 = 32;

/// 预热器存电（MutableEnergyStorage(8000)）。
pub const PREHEATER_CAP: i64 = 8000;

#[derive(Clone, Copy)]
enum FRec {
    Blast(usize),
    Alloy(usize),
}

impl FRec {
    fn time(self) -> i32 {
        match self {
            FRec::Blast(i) => BLAST[i].time,
            FRec::Alloy(i) => ALLOY[i].time,
        }
    }

    fn inputs(self) -> Vec<&'static recipe::Ing> {
        match self {
            FRec::Blast(i) => vec![&BLAST[i].input],
            FRec::Alloy(i) => vec![&ALLOY[i].input0, &ALLOY[i].input1],
        }
    }

    /// 产物和放到第几格。
    fn outputs(self, k: Mb) -> Vec<(Stack, usize)> {
        match self {
            FRec::Blast(i) => [Some((BLAST[i].out, 2)), BLAST[i].slag.map(|s| (s, 3))].into_iter().flatten().collect(),
            FRec::Alloy(i) => vec![(ALLOY[i].out, if k == Mb::AlloySmelter { 3 } else { 2 })],
        }
    }
}

// ---------------- 带电的（加工队列） ----------------

use super::process::{Ctx, MRec, Proc};
use std::borrow::Cow;

/// MetalPressLogic.getTransportTime / getPressTime。
pub fn press_transport(max: f32) -> f32 {
    if max >= 60.0 { 20.0 } else { max * 20.0 / 60.0 }
}

pub fn press_time(max: f32) -> f32 {
    if max >= 60.0 { 3.75 } else { max * 3.75 / 60.0 }
}

impl Mb {
    /// 红石控制口（RedstoneControl 的位置，模板坐标）。
    pub fn rs_ports(self) -> &'static [IVec3] {
        match self {
            Mb::MetalPress => {
                const P: &[IVec3] = &[IVec3::new(1, 0, 0)];
                P
            }
            Mb::Crusher | Mb::Sawmill => {
                const P: &[IVec3] = &[IVec3::new(0, 1, 2)];
                P
            }
            Mb::Squeezer | Mb::Fermenter | Mb::Mixer => {
                const P: &[IVec3] = &[IVec3::new(2, 1, 2)];
                P
            }
            Mb::Refinery => {
                const P: &[IVec3] = &[IVec3::new(4, 1, 2)];
                P
            }
            Mb::Bottling => {
                const P: &[IVec3] = &[IVec3::new(1, 0, 1)];
                P
            }
            Mb::ArcFurnace => {
                const P: &[IVec3] = &[IVec3::new(0, 1, 4)];
                P
            }
            Mb::Assembler => {
                const P: &[IVec3] = &[IVec3::new(0, 0, 1), IVec3::new(2, 0, 1)];
                P
            }
            Mb::AutoWorkbench => {
                const P: &[IVec3] = &[IVec3::new(1, 0, 2)];
                P
            }
            Mb::Silo | Mb::Tank => {
                const P: &[IVec3] = &[super::storage::BOTTOM];
                P
            }
            Mb::DieselGenerator => {
                const P: &[IVec3] = &[super::diesel::REDSTONE];
                P
            }
            Mb::ChunkLoader => {
                const P: &[IVec3] = &[super::chunkloader::REDSTONE];
                P
            }
            Mb::Excavator => {
                const P: &[IVec3] = &[super::excavator::REDSTONE];
                P
            }
            Mb::Derrick => {
                const P: &[IVec3] = &[super::petroleum::DERRICK_REDSTONE];
                P
            }
            Mb::Pumpjack => {
                const P: &[IVec3] = &[super::petroleum::PUMPJACK_REDSTONE];
                P
            }
            Mb::DistillationTower => {
                const P: &[IVec3] = &[super::refining::DT_REDSTONE];
                P
            }
            Mb::Coker => {
                const P: &[IVec3] = &[super::refining::CK_REDSTONE];
                P
            }
            Mb::Hydrotreater => {
                const P: &[IVec3] = &[super::refining::HT_REDSTONE];
                P
            }
            Mb::OilTank => &super::refining::OT_REDSTONE,
            _ => &[],
        }
    }

    /// 电口（registerAtBlockPos：哪一面都行）和电池容量。
    pub fn energy(self) -> Option<(&'static [IVec3], i64)> {
        match self {
            Mb::MetalPress => {
                const P: &[IVec3] = &[IVec3::new(1, 2, 0)];
                Some((P, 16000))
            }
            Mb::Crusher => {
                const P: &[IVec3] = &[IVec3::new(4, 1, 1)];
                Some((P, 32000))
            }
            Mb::Sawmill => {
                const P: &[IVec3] = &[IVec3::new(2, 1, 0)];
                Some((P, 32000))
            }
            Mb::Squeezer | Mb::Fermenter | Mb::Mixer => {
                const P: &[IVec3] = &[IVec3::new(0, 1, 2)];
                Some((P, 16000))
            }
            Mb::Refinery | Mb::Bottling => {
                const P: &[IVec3] = &[IVec3::new(2, 1, 0)];
                Some((P, 16000))
            }
            Mb::ArcFurnace => {
                const P: &[IVec3] = &[IVec3::new(1, 1, 0), IVec3::new(2, 1, 0), IVec3::new(3, 1, 0)];
                Some((P, super::arcfurnace::ENERGY))
            }
            Mb::Assembler => {
                const P: &[IVec3] = &[IVec3::new(1, 2, 1)];
                Some((P, super::assembler::ENERGY))
            }
            // ENERGY_POS (0,1,2) UP
            Mb::AutoWorkbench => {
                const P: &[IVec3] = &[IVec3::new(0, 1, 2)];
                Some((P, super::autoworkbench::ENERGY))
            }
            Mb::ChunkLoader => {
                const P: &[IVec3] = &[super::chunkloader::ENERGY_INPUT];
                Some((P, super::chunkloader::ENERGY))
            }
            Mb::RadioTower => {
                const P: &[IVec3] = &[super::radio::ENERGY_INPUT];
                Some((P, super::radio::ENERGY))
            }
            Mb::Excavator => Some((&super::excavator::ENERGY_INPUTS, super::excavator::ENERGY)),
            Mb::Derrick => Some((&super::petroleum::DERRICK_ENERGY, super::petroleum::ENERGY)),
            Mb::Pumpjack => Some((&super::petroleum::PUMPJACK_ENERGY, super::petroleum::ENERGY)),
            Mb::DistillationTower => Some((&super::refining::DT_ENERGY_IN, super::refining::DT_ENERGY)),
            Mb::Coker => Some((&super::refining::CK_ENERGY_IN, super::refining::CK_ENERGY)),
            Mb::Hydrotreater => Some((&super::refining::HT_ENERGY_IN, super::refining::HT_ENERGY)),
            _ => None,
        }
    }

    pub(crate) fn ctx(self) -> Ctx {
        let (_cap, drop, max_queue, min_delay, per_tick): (i64, _, usize, fn(i32) -> f32, usize) = match self {
            Mb::MetalPress => (16000, Some((IVec3::new(3, 1, 0), IVec3::NEG_X)), 3, |m| 1.0 - (press_transport(m as f32) + press_time(m as f32)) / m as f32, 3),
            Mb::Crusher => (32000, Some((IVec3::new(2, 0, 3), IVec3::NEG_Z)), 2048, |_| 0.0, 1),
            Mb::AutoWorkbench => (32000, Some(super::autoworkbench::OUTPUT), 3, |_| 0.4375, 3),
            Mb::Bottling => (16000, Some((IVec3::new(3, 1, 1), IVec3::NEG_X)), 2, |m| 1.0 - (super::bottling::transport(m as f32) + super::bottling::lift(m as f32)) / m as f32, 2),
            Mb::Squeezer | Mb::Fermenter => {
                return Ctx { drop: None, out_slots: &[8], out_tanks: &[0], tank_caps: &[super::squeezer::TANK], max_queue: 8, min_delay: |_| 0.0, per_tick: 8 };
            }
            Mb::Refinery => {
                return Ctx { drop: None, out_slots: &[], out_tanks: &[2], tank_caps: &[super::refinery::TANK; 3], max_queue: 1, min_delay: |_| 0.0, per_tick: 1 };
            }
            Mb::Mixer => {
                return Ctx { drop: None, out_slots: &[], out_tanks: &[], tank_caps: &[], max_queue: 8, min_delay: |_| 0.0, per_tick: 8 };
            }
            Mb::ArcFurnace => {
                return Ctx { drop: None, out_slots: &[16, 17, 18, 19, 20, 21], out_tanks: &[], tank_caps: &[], max_queue: 12, min_delay: |_| 0.0, per_tick: 12 };
            }
            _ => (0, None, 0, |_| 0.0, 0),
        };
        Ctx { drop, out_slots: &[], out_tanks: &[], tank_caps: &[], max_queue, min_delay, per_tick }
    }

    /// 这条加工的配方（getLevelData）。
    pub fn recipe(self, p: &Proc) -> Option<Cow<'static, MRec>> {
        if p.r < 0 && self == Mb::Bottling {
            // BottlingProcess 灌容器（DUMMY 配方）：产物是 p.out 里的容器
            return Some(Cow::Owned(MRec { out: p.out.clone(), time: 60, energy: 480, ..Default::default() }));
        }
        if p.r < 0 {
            // 打包/拆包（RecipeDelegate）：原料 n 个、产物、能量 3200
            let s = p.items.first()?;
            let n = p.amounts.first().copied().unwrap_or(1);
            return Some(Cow::Owned(MRec { inputs: vec![recipe::Ing { items: vec![s.id], count: n }], out: p.out.clone(), time: 60, energy: 3200, ..Default::default() }));
        }
        let i = p.r as usize;
        Some(Cow::Borrowed(match self {
            Mb::MetalPress => &recipe::PRESS.get(i)?.0,
            Mb::Crusher => recipe::CRUSHER.get(i)?,
            Mb::Squeezer => recipe::SQUEEZER.get(i)?,
            Mb::Fermenter => recipe::FERMENTER.get(i)?,
            Mb::Refinery => &recipe::REFINERY.get(i)?.rec,
            Mb::Mixer => &recipe::MIXER.get(i)?.rec,
            Mb::Bottling => &recipe::BOTTLING.get(i)?.rec,
            Mb::ArcFurnace => &recipe::ARC.get(i)?.rec,
            Mb::AutoWorkbench => super::workbench::BP_REC.get(i)?,
            _ => return None,
        }))
    }

    /// shouldCheckItemAvailability（只有搅拌机不看）。
    pub fn check_items(self) -> bool {
        self != Mb::Mixer
    }

    /// 渲染用：(getMaxTicks, getDisplayItem)。过了 transformationPoint 显示成产物；灌装机灌容器的一直显示 p.out。
    pub fn shown(self, p: &super::process::Proc) -> (f32, Vec<Stack>) {
        let r = self.recipe(p);
        let max = r.as_ref().map_or(1, |r| r.ticks().0) as f32;
        if self == Mb::Bottling && p.r < 0 {
            return (max, p.out.clone());
        }
        let tp = match self {
            Mb::AutoWorkbench => super::autoworkbench::TRANSFORM,
            Mb::Bottling => super::bottling::TRANSFORM,
            _ => 0.5,
        };
        if p.tick as f32 / max > tp
            && let Some(r) = &r
            && !r.out.is_empty()
        {
            return (max, r.out.clone());
        }
        (max, p.items.clone())
    }
}

impl Edits<'_> {
    /// additionalCanProcessCheck。
    pub(crate) fn mb_can_extra(&mut self, m: IVec3, k: Mb, p: &Proc) -> bool {
        k != Mb::ArcFurnace || self.arc_can(m, p)
    }

    /// onProcessFinish。
    pub(crate) fn mb_on_finish(&mut self, m: IVec3, k: Mb, p: &Proc) {
        if k == Mb::ArcFurnace {
            self.arc_finish(m, p);
        }
    }

    /// 这一格这一面有没有电口；有就是主方块和容量。
    pub(crate) fn mb_energy_port(&self, p: IVec3, id: BlockId) -> Option<(IVec3, i64)> {
        let k = mb_of(id)?;
        let (ports, cap) = k.energy()?;
        let (m, here) = self.mb_master(p, id)?;
        ports.contains(&here).then_some((m, cap))
    }

    /// 活物碰到机器（onEntityCollision 的 LivingEntity 分支）：粉碎机口子扣最多 80 FE、伤 扣的/20；锯木机锯片伤 7。
    pub fn mb_hurt(&mut self, body: &crate::Aabb) -> Option<(crate::vitals::Cause, f32)> {
        let b = body.deflate(1.0e-5);
        let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
        for x in lo.x..=hi.x {
            for y in lo.y..=hi.y {
                for z in lo.z..=hi.z {
                    let p = IVec3::new(x, y, z);
                    let id = self.get(p);
                    let Some(k @ (Mb::Crusher | Mb::Sawmill)) = mb_of(id) else { continue };
                    let Some((m, here)) = self.mb_master(p, id) else { continue };
                    self.mb_prepare(m, k);
                    if k == Mb::Sawmill {
                        let d = self.sawmill_hurt(m, id, body);
                        if d > 0.0 {
                            return Some((crate::vitals::Cause::Sawmill, d));
                        }
                        continue;
                    }
                    if !((here.y == 2 || here.y == 1) && here.x > 0 && here.x < 4) || !self.mb_rs_enabled(m, id, Mb::Crusher.rs_ports()) {
                        continue;
                    }
                    let (Some(a), Some(c)) = (self.mb_abs_f(m, id, DVec3::new(1.4375, 1.25, 0.4375)), self.mb_abs_f(m, id, DVec3::new(3.5625, 2.5, 2.5625))) else { continue };
                    if !body.intersects(&crate::Aabb::new(a.min(c), a.max(c))) {
                        continue;
                    }
                    let got = self.mb_extract(m, 80, false);
                    if got > 0 {
                        return Some((crate::vitals::Cause::Crushed, got as f32 / 20.0));
                    }
                }
            }
        }
        None
    }

    /// 机器的液体接口：灌（ArrayFluidHandler allowFill）。
    pub fn mb_fluid_fill(&mut self, p: IVec3, side: usize, f: Fs, exec: bool) -> i32 {
        let id = self.get(p);
        let (Some(k), Some((m, here))) = (mb_of(id), self.mb_master(p, id)) else { return 0 };
        match k {
            Mb::Refinery if super::refinery::INPUT_CAPS.iter().any(|&(c, face)| c == here && self.mb_dir(m, id, face) == Some(side)) => {
                self.mb_prepare(m, k);
                self.refinery_fill(m, f, exec)
            }
            // FLUID_INPUT_POS_BACK（不分面也算）/ FLUID_INPUT_POS_SIDE
            Mb::Bottling if here == super::bottling::FLUID_IN && [IVec3::NEG_Z, IVec3::NEG_X].iter().any(|&f| self.mb_dir(m, id, f) == Some(side)) => {
                self.mb_prepare(m, k);
                self.bottling_fill(m, f, exec)
            }
            Mb::Assembler if here == super::assembler::FLUID_INPUT.0 && self.mb_dir(m, id, super::assembler::FLUID_INPUT.1) == Some(side) => {
                self.mb_prepare(m, k);
                self.assembler_fill(m, f, exec)
            }
            // ArrayFluidHandler：底口能灌能抽，顶口只能灌（哪一面都行）
            Mb::Tank if here == super::storage::BOTTOM || here == super::storage::TANK_TOP => {
                self.mb_prepare(m, k);
                let got = self.tech(m).tanks[0].fill(f, super::storage::TANK_CAP, exec);
                if exec && got > 0 {
                    self.lv.mark(m);
                }
                got
            }
            Mb::DieselGenerator if super::diesel::FLUID_INPUTS.iter().any(|&(c, face)| c == here && self.mb_dir(m, id, face) == Some(side)) => {
                self.mb_prepare(m, k);
                self.diesel_fill(m, f, exec)
            }
            // DerrickLogic.FLUID_IN (2,0,4) BACK：fillOnly
            Mb::Derrick if here == super::petroleum::DERRICK_FLUID_IN && self.mb_dir(m, id, IVec3::Z) == Some(side) => {
                self.mb_prepare(m, k);
                self.derrick_fill(m, f, exec)
            }
            Mb::DistillationTower if here == super::refining::DT_FLUID_IN.0 && self.mb_dir(m, id, super::refining::DT_FLUID_IN.1) == Some(side) => {
                self.mb_prepare(m, k);
                self.distill_fill(m, f, exec)
            }
            Mb::Coker if here == super::refining::CK_FLUID_IN.0 && self.mb_dir(m, id, super::refining::CK_FLUID_IN.1) == Some(side) => {
                self.mb_prepare(m, k);
                let got = self.tech(m).tanks[0].fill(f, super::refining::CK_BUFFER, exec);
                if exec && got > 0 {
                    self.lv.mark(m);
                }
                got
            }
            Mb::Hydrotreater if here == super::refining::HT_FLUID_IN_A.0 && self.mb_dir(m, id, super::refining::HT_FLUID_IN_A.1) == Some(side) => {
                self.mb_prepare(m, k);
                self.hydro_fill(m, 0, f, exec)
            }
            Mb::Hydrotreater if here == super::refining::HT_FLUID_IN_B.0 && self.mb_dir(m, id, super::refining::HT_FLUID_IN_B.1) == Some(side) => {
                self.mb_prepare(m, k);
                self.hydro_fill(m, 1, f, exec)
            }
            // 储油罐：哪一面都算，看这个口现在是进还是出
            Mb::OilTank if Self::oiltank_port(here).is_some_and(|i| { self.mb_prepare(m, k); !super::refining::ot_port_out(self.tech(m).v[0], i) }) => self.oiltank_fill(m, f, exec),
            Mb::Mixer if here == super::mixer::FLUID_INPUT.0 && self.mb_dir(m, id, super::mixer::FLUID_INPUT.1) == Some(side) => {
                self.mb_prepare(m, k);
                let got = super::mixer::fill(&mut self.tech(m).tanks, f, exec, false);
                if exec && got > 0 {
                    self.lv.mark(m);
                }
                got
            }
            _ => 0,
        }
    }

    /// 抽（allowDrain）：焦炉哪里都能抽；榨汁机、发酵机在 (2,0,1) 的 LEFT 面。
    pub fn mb_fluid_drain(&mut self, p: IVec3, side: usize, max: i32, exec: bool) -> Fs {
        let id = self.get(p);
        let (Some(k), Some((m, here))) = (mb_of(id), self.mb_master(p, id)) else { return Fs::default() };
        let ok = match k {
            Mb::CokeOven => true,
            Mb::Tank => here == super::storage::BOTTOM,
            Mb::Squeezer | Mb::Fermenter => here == super::squeezer::FLUID_CAP && self.mb_dir(m, id, IVec3::X) == Some(side),
            Mb::Refinery => here == super::refinery::OUTPUT_CAP && self.mb_dir(m, id, IVec3::Z) == Some(side),
            Mb::DistillationTower => {
                if here != super::refining::DT_FLUID_OUT.0 || self.mb_dir(m, id, super::refining::DT_FLUID_OUT.1) != Some(side) {
                    return Fs::default();
                }
                self.mb_prepare(m, k);
                let got = super::refining::multi_drain_last(&mut self.tech(m).tanks, 1, max, exec);
                if exec && got.amount > 0 {
                    self.lv.mark(m);
                }
                return got;
            }
            Mb::Coker => here == super::refining::CK_FLUID_OUT.0 && self.mb_dir(m, id, super::refining::CK_FLUID_OUT.1) == Some(side),
            Mb::Hydrotreater => here == super::refining::HT_FLUID_OUT.0 && self.mb_dir(m, id, super::refining::HT_FLUID_OUT.1) == Some(side),
            Mb::OilTank => Self::oiltank_port(here).is_some_and(|i| super::refining::ot_port_out(self.tech_ref(m).map_or(super::refining::OT_DEFAULT_PORTS, |t| t.v[0]), i)),
            Mb::Mixer => {
                if here != super::mixer::FLUID_OUTPUT.0 || self.mb_dir(m, id, super::mixer::FLUID_OUTPUT.1) != Some(side) {
                    return Fs::default();
                }
                let got = super::mixer::drain_last(&mut self.tech(m).tanks, max, exec);
                if exec && got.amount > 0 {
                    self.lv.mark(m);
                }
                return got;
            }
            _ => false,
        };
        if !ok {
            return Fs::default();
        }
        self.mb_prepare(m, k);
        let tank = match k {
            Mb::Refinery | Mb::Hydrotreater => 2,
            Mb::Coker => 1,
            _ => 0,
        };
        let got = self.tech(m).tanks[tank].drain(max, exec);
        if exec && got.amount > 0 {
            self.lv.mark(m);
        }
        got
    }

    /// 这一格这一面有没有液体接口（上面 fill / drain 认的口）。
    pub(crate) fn mb_fluid_port(&self, p: IVec3, side: usize) -> bool {
        let id = self.get(p);
        let (Some(k), Some((m, here))) = (mb_of(id), self.mb_master(p, id)) else { return false };
        let dir = |f: IVec3| self.mb_dir(m, id, f) == Some(side);
        match k {
            Mb::Refinery => super::refinery::INPUT_CAPS.iter().any(|&(c, face)| c == here && dir(face)) || (here == super::refinery::OUTPUT_CAP && dir(IVec3::Z)),
            Mb::Bottling => here == super::bottling::FLUID_IN && (dir(IVec3::NEG_Z) || dir(IVec3::NEG_X)),
            Mb::Assembler => here == super::assembler::FLUID_INPUT.0 && dir(super::assembler::FLUID_INPUT.1),
            Mb::Tank => here == super::storage::BOTTOM || here == super::storage::TANK_TOP,
            Mb::DieselGenerator => super::diesel::FLUID_INPUTS.iter().any(|&(c, face)| c == here && dir(face)),
            Mb::Mixer => (here == super::mixer::FLUID_INPUT.0 && dir(super::mixer::FLUID_INPUT.1)) || (here == super::mixer::FLUID_OUTPUT.0 && dir(super::mixer::FLUID_OUTPUT.1)),
            Mb::CokeOven => true,
            Mb::Squeezer | Mb::Fermenter => here == super::squeezer::FLUID_CAP && dir(IVec3::X),
            // 钻井架：入口 + 出口（drainOnly 空罐，只为了管子接上）；抽油机：东西两口（假的空罐）
            Mb::Derrick => (here == super::petroleum::DERRICK_FLUID_IN && dir(IVec3::Z)) || (here == super::petroleum::DERRICK_FLUID_OUT && dir(IVec3::X)),
            Mb::Pumpjack => (here == super::petroleum::PUMPJACK_EAST && dir(IVec3::X)) || (here == super::petroleum::PUMPJACK_WEST && dir(IVec3::NEG_X)),
            Mb::DistillationTower => {
                use super::refining::{DT_FLUID_IN as a, DT_FLUID_OUT as b};
                (here == a.0 && dir(a.1)) || (here == b.0 && dir(b.1))
            }
            Mb::Coker => {
                use super::refining::{CK_FLUID_IN as a, CK_FLUID_OUT as b};
                (here == a.0 && dir(a.1)) || (here == b.0 && dir(b.1))
            }
            Mb::Hydrotreater => {
                use super::refining::{HT_FLUID_IN_A as a, HT_FLUID_IN_B as b, HT_FLUID_OUT as c};
                [a, b, c].iter().any(|p| here == p.0 && dir(p.1))
            }
            Mb::OilTank => Self::oiltank_port(here).is_some(),
            _ => false,
        }
    }

    /// 这一格有没有物品接口（registerCapabilities 里的 ItemHandler，哪一面都算）。
    /// 高炉、合金窑原版没注册；改良高炉的出料口 CapabilityPosition.opposing 算到了机器外面，原版就够不着，也不做。
    pub(crate) fn mb_has_items(&self, p: IVec3) -> bool {
        let id = self.get(p);
        let Some(k) = mb_of(id) else { return false };
        let Some((_, here)) = self.mb_master(p, id) else { return false };
        match k {
            Mb::CokeOven => true,
            Mb::AdvBlastFurnace => here == IVec3::new(1, 3, 1),
            Mb::MetalPress => here == IVec3::new(0, 1, 0),
            Mb::Crusher => here.y == 2 && here.x > 0 && here.x < 4,
            Mb::Sawmill => here == super::sawmill::INPUT,
            Mb::Squeezer | Mb::Fermenter => here == super::squeezer::ITEM_INPUT || here == super::squeezer::ITEM_OUTPUT_CAP,
            Mb::Mixer => here == super::mixer::ITEM_INPUT,
            Mb::Bottling => here == super::bottling::INPUT,
            Mb::ArcFurnace => {
                use super::arcfurnace as a;
                here == a::INSERT || here == a::ADDITIVE || here == a::MAIN_CAP.0 || here == a::SLAG_CAP.0
            }
            Mb::Assembler => here == super::assembler::ITEM_INPUT.0,
            Mb::AutoWorkbench => here == super::autoworkbench::INPUT,
            Mb::Silo => here == super::storage::BOTTOM || here == super::storage::SILO_TOP,
            Mb::ChunkLoader => here == super::chunkloader::INPUT.0,
            Mb::Shelf => here.y >= 1,
            Mb::Coker => here == super::refining::CK_ITEM_IN.0,
            _ => false,
        }
    }

    /// 按格子走的物品接口：(主方块, 格子)。`side` = 被碰的那一面（世界方向）。
    pub(crate) fn mb_ports(&self, p: IVec3, side: usize) -> Vec<(IVec3, usize)> {
        let id = self.get(p);
        let Some(k) = mb_of(id) else { return vec![] };
        let Some((m, here)) = self.mb_master(p, id) else { return vec![] };
        let n = self.lv.entities.get(&m).map_or(0, |b| b.items.len());
        let v: &[usize] = match k {
            Mb::CokeOven => &[0, 1, 2, 3],
            // INPUT_CAP (1,3,1) UP：WrappingItemHandler 0..2，只进不出
            Mb::AdvBlastFurnace if here == IVec3::new(1, 3, 1) && side == crate::place::UP => &[0, 1],
            // 原料口 0..8 只进；出料口（榨汁机只认 LEFT 面）8 只出
            Mb::Squeezer | Mb::Fermenter if here == super::squeezer::ITEM_INPUT => &[0, 1, 2, 3, 4, 5, 6, 7],
            Mb::Squeezer if here == super::squeezer::ITEM_OUTPUT_CAP && self.mb_dir(m, id, IVec3::X) == Some(side) => &[8],
            Mb::Fermenter if here == super::squeezer::ITEM_OUTPUT_CAP => &[8],
            Mb::Mixer if here == super::mixer::ITEM_INPUT => &[0, 1, 2, 3, 4, 5, 6, 7],
            // 添加剂口 12..16 只进；出料口 16..22、炉渣口 22 只出
            Mb::ArcFurnace if here == super::arcfurnace::ADDITIVE => &[12, 13, 14, 15],
            // WrappingItemHandler(inventory, 只进)：21 格都能塞
            Mb::Assembler if here == super::assembler::ITEM_INPUT.0 && self.mb_dir(m, id, super::assembler::ITEM_INPUT.1) == Some(side) => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20],
            // WrappingItemHandler(inventory, 只进, 1..17)
            // INPUT_POS (0,1,1) RIGHT：只进
            Mb::ChunkLoader if here == super::chunkloader::INPUT.0 && self.mb_dir(m, id, super::chunkloader::INPUT.1) == Some(side) => &[0],
            Mb::AutoWorkbench if here == super::autoworkbench::INPUT => &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
            // Item_IN (3,0,4) BACK：整个物品栏（只有原料格能放）
            Mb::Coker if here == super::refining::CK_ITEM_IN.0 && self.mb_dir(m, id, super::refining::CK_ITEM_IN.1) == Some(side) => &[0, 1, 2, 3, 4],
            Mb::ArcFurnace if here == super::arcfurnace::MAIN_CAP.0 && self.mb_dir(m, id, super::arcfurnace::MAIN_CAP.1) == Some(side) => &[16, 17, 18, 19, 20, 21],
            Mb::ArcFurnace if here == super::arcfurnace::SLAG_CAP.0 && self.mb_dir(m, id, super::arcfurnace::SLAG_CAP.1) == Some(side) => &[22],
            _ => &[],
        };
        v.iter().filter(|&&i| i < n).map(|&i| (m, i)).collect()
    }

    /// SlotwiseItemHandler 的 IOConstraint：能不能放进 / 拿出这一格。
    pub(crate) fn mb_slot_ok(&self, m: IVec3, slot: usize, s: &Stack, insert: bool) -> bool {
        let Some(k) = mb_of(self.get(m)) else { return false };
        match (k, slot, insert) {
            (Mb::CokeOven, 0, true) => recipe::coke(s).is_some(),
            (Mb::CokeOven, 2, true) => s.name() == "bucket" || fluid::bucket_fluid(s.id).is_some(),
            (Mb::CokeOven, 1 | 3, false) => true,
            (Mb::AdvBlastFurnace, 0, true) => recipe::blast(s).is_some(),
            (Mb::AdvBlastFurnace, 1, true) => recipe::blast_fuel(s) > 0,
            (Mb::Squeezer | Mb::Fermenter, 0..=7, true) => true,
            (Mb::Squeezer | Mb::Fermenter, 8, false) => true,
            // 原料格两头都行（NO_CONSTRAINT），正在配的格子例外（MixerMenu.canInsert 只管界面，这里照原版不管）
            (Mb::Mixer, 0..=7, _) => true,
            (Mb::ArcFurnace, 12..=15, true) => true,
            (Mb::Assembler, 0..=20, true) => true,
            (Mb::AutoWorkbench, 1..=16, true) => true,
            (Mb::ChunkLoader, 0, true) => super::chunkloader::is_paper(s),
            (Mb::Derrick, 0, true) => s.name() == "fluid_pipe",
            // FilteredItemStackhandler：原料格放同样的或者有配方的；哪一格都能抽
            (Mb::Coker, 0, true) => self.lv.entities.get(&m).and_then(|b| b.items.first().copied().flatten()).is_some_and(|c| c.same(s)) || recipe::coking_item(s),
            (Mb::Coker, _, false) => true,
            (Mb::ArcFurnace, 16..=22, false) => true,
            _ => false,
        }
    }

    /// 不按格子的接口（冲压机入口、粉碎机顶）：漏斗从 `side` 面塞。None = 这里没有这种接口。
    pub(crate) fn mb_put(&mut self, p: IVec3, side: usize, s: Stack) -> Option<Option<Stack>> {
        let id = self.get(p);
        let k = mb_of(id)?;
        let (m, here) = self.mb_master(p, id)?;
        match k {
            // INPUT_POS (0,1,0) RIGHT
            Mb::MetalPress if here == IVec3::new(0, 1, 0) => {
                Some(if self.mb_dir(m, id, IVec3::NEG_X) == Some(side) { self.mb_insert(p, id, s, false) } else { Some(s) })
            }
            Mb::Crusher if here.y == 2 && here.x > 0 && here.x < 4 => Some(self.mb_insert(p, id, s, false)),
            // ITEM_INPUT_POS (0,1,1) RIGHT
            Mb::Bottling if here == super::bottling::INPUT => {
                if self.mb_dir(m, id, IVec3::NEG_X) != Some(side) {
                    return Some(Some(s));
                }
                self.mb_prepare(m, k);
                let took = self.bottling_insert(m, &[s], false).map_or(0, |t| t[0]);
                Some(s.with(s.count - took))
            }
            Mb::Shelf => self.shelf_put(p, side, s),
            Mb::Silo if here == super::storage::BOTTOM || here == super::storage::SILO_TOP => {
                self.mb_prepare(m, k);
                Some(self.silo_insert(m, s))
            }
            // ArcFurnaceInputHandler（哪一面都行）
            Mb::ArcFurnace if here == super::arcfurnace::INSERT => {
                self.mb_prepare(m, k);
                Some(self.arc_insert(m, s, false))
            }
            // INPUT (0,1,1) RIGHT
            Mb::Sawmill if here == super::sawmill::INPUT => {
                Some(if self.mb_dir(m, id, IVec3::NEG_X) == Some(side) { self.mb_insert(p, id, s, false) } else { Some(s) })
            }
            _ => None,
        }
    }

    /// 东西从这一格塞进机器（物品接口 / DirectProcessingItemHandler.insert）。返回没收下的。
    pub fn mb_insert(&mut self, p: IVec3, id: BlockId, s: Stack, simulate: bool) -> Option<Stack> {
        let Some(k) = mb_of(id) else { return Some(s) };
        let Some((m, here)) = self.mb_master(p, id) else { return Some(s) };
        self.mb_prepare(m, k);
        match k {
            // INPUT_POS (0,1,0)
            Mb::MetalPress if here == IVec3::new(0, 1, 0) => {
                let Some(mold) = self.lv.entities[&m].items[0] else { return Some(s) };
                let Some(r) = recipe::press(mold.id, &s) else { return Some(s) };
                let p = match r {
                    recipe::Press::Std(i) => {
                        let g = &recipe::PRESS[i].0.inputs[0];
                        Proc::in_world(i as i32, vec![Stack { count: g.count, ..s }])
                    }
                    recipe::Press::Pack(input, n, out) => {
                        let mut p = Proc::in_world(-1, vec![Stack { count: n, ..input }]);
                        p.out = vec![out];
                        p.amounts = vec![n];
                        p
                    }
                };
                let n = p.items[0].count;
                if self.proc_add(m, k, p, simulate, false) { s.with(s.count - n) } else { Some(s) }
            }
            // isInInput(pos, false)：顶层中间三格；整叠一起（setProcessStacking）
            Mb::Crusher if here.y == 2 && here.x > 0 && here.x < 4 => {
                let Some(i) = recipe::crusher(&s) else { return Some(s) };
                if self.proc_add(m, k, Proc::in_world(i as i32, vec![s]), simulate, true) { None } else { Some(s) }
            }
            // InsertOnlyInventory：一次一根
            Mb::Sawmill if here == super::sawmill::INPUT => {
                let mut s = s;
                self.sawmill_insert(m, &mut s, simulate);
                s.with(s.count)
            }
            _ => Some(s),
        }
    }

    /// 掉在机器上的东西，`items[0]` 是碰到的那个，后面是同一格里别的掉落物（灌装机一起看）。改了数量就返回 true（0 个 = 收完了）。
    pub fn mb_collide_items(&mut self, p: IVec3, items: &mut [Stack], body: &crate::Aabb) -> bool {
        let id = self.get(p);
        if mb_of(id) == Some(Mb::Bottling)
            && let Some((m, here)) = self.mb_master(p, id)
        {
            if here != super::bottling::INPUT {
                return false;
            }
            self.mb_prepare(m, Mb::Bottling);
            let Some(take) = self.bottling_insert(m, items, false) else { return false };
            for (s, t) in items.iter_mut().zip(take) {
                s.count -= t;
            }
            return true;
        }
        let Some(&first) = items.first() else { return false };
        let left = self.mb_collide_item(p, first, body);
        items[0].count = left.map_or(0, |x| x.count);
        left.is_none_or(|x| x.count != first.count)
    }

    /// 掉在机器上的东西（onEntityCollision）。`body` = 物品的碰撞箱。返回剩下的（None = 全收了）。
    pub fn mb_collide_item(&mut self, p: IVec3, s: Stack, body: &crate::Aabb) -> Option<Stack> {
        let id = self.get(p);
        let k = mb_of(id)?;
        let (m, here) = self.mb_master(p, id)?;
        match k {
            // MetalPressLogic.onEntityCollision：INPUT_POS 上，按配方要的数量拿（getDisplayStack）
            Mb::MetalPress if here == IVec3::new(0, 1, 0) => {
                self.mb_prepare(m, k);
                let mold = self.lv.entities[&m].items[0]?;
                let r = recipe::press(mold.id, &s)?;
                let (p, n) = match r {
                    recipe::Press::Std(i) => {
                        let g = &recipe::PRESS[i].0.inputs[0];
                        (Proc::in_world(i as i32, vec![Stack::new(g.items[0], g.count)]), g.count)
                    }
                    recipe::Press::Pack(input, n, out) => {
                        let mut p = Proc::in_world(-1, vec![Stack { count: n, ..input }]);
                        p.out = vec![out];
                        p.amounts = vec![n];
                        (p, n)
                    }
                };
                if self.proc_add(m, k, p, false, false) { s.with(s.count - n) } else { Some(s) }
            }
            // CrusherLogic.onEntityCollision：口子里那块（internalBB）碰到了、机器没被红石关掉
            Mb::Crusher if (here.y == 2 || here.y == 1) && here.x > 0 && here.x < 4 => {
                if !self.mb_rs_enabled(m, id, k.rs_ports()) {
                    return Some(s);
                }
                let (a, b) = (self.mb_abs_f(m, id, glam::DVec3::new(1.4375, 1.25, 0.4375))?, self.mb_abs_f(m, id, glam::DVec3::new(3.5625, 2.5, 2.5625))?);
                let inner = crate::Aabb::new(a.min(b), a.max(b));
                if !inner.intersects(body) {
                    return Some(s);
                }
                self.mb_insert(p, id, s, false)
            }
            // SawmillLogic.onEntityCollision：送料口 (0,1,1) 上
            Mb::Sawmill if here == super::sawmill::INPUT => {
                self.mb_prepare(m, k);
                if !self.mb_rs_enabled(m, id, k.rs_ports()) {
                    return Some(s);
                }
                self.mb_insert(p, id, s, false)
            }
            _ => Some(s),
        }
    }
}
