//! 机器面板的格子：有哪些、按什么顺序、收什么、最多几个、Shift 点往哪搬（家具、农夫乐事、森罗、沉浸工程、沉浸原油、通用机械各个 *Menu）。
//! 每次用之前照方块现在的样子读一份。摆在哪、怎么画在 `client`。

use super::SlotRef;
use glam::IVec3;
use sim::item::{Slot, Stack};
use sim::level::{Kind, kind};
use sim::place::Edits;
use sim::rules::rules;
use sim::tech::fluid::{self, Tank};
use sim::tech::machine::{Mb, mb_of};
use sim::tech::mek::{self as mk, generator as gn};
use sim::tech::workbench as wb;
use world::BlockId;

#[derive(Clone)]
pub struct Device {
    pub pos: IVec3,
    pub kind: Kind,
    /// 沉浸工程、沉浸原油的机器。
    mb: Option<Mb>,
    /// 通用机械的机器。
    mek: Option<mk::Kind>,
    /// 自己的格子，不含玩家的。
    pub slots: Vec<SlotRef>,
    /// 工作站做得出来的东西。
    pub out: Slot,
    /// 厨锅现在配方要的容器。
    vessel: String,
    /// 厨具架里的东西和过滤。
    rack: Vec<Slot>,
    /// 搅拌机正在配的格子。
    busy: Vec<usize>,
    /// 钟罩：土、种子。
    cloche: [Slot; 2],
    /// 货架：主方块和这一格的 8 个箱子（ShelfLogic.getMenuItemHandler 的顺序）、哪几个有箱子、看的是不是背面。
    pub shelf: Option<(IVec3, [usize; 8])>,
    crates: [bool; 8],
    pub backside: bool,
    /// 工程师工作台的蓝图能做几样。
    bp: usize,
    tank: Tank,
}

/// 能装液体的物品（有 FluidHandler.ITEM 的）：桶。
fn container(id: BlockId) -> bool {
    sim::item::name(id) == "bucket" || fluid::bucket_fluid(id).is_some()
}

fn boxes(r: impl IntoIterator<Item = usize>) -> Vec<SlotRef> {
    r.into_iter().map(SlotRef::Box).collect()
}

impl Device {
    /// 照 `pos` 这台机器现在的样子读一份。`items` = 玩家的物品栏（工作站算材料要）。
    pub fn read(e: &Edits, pos: IVec3, id: BlockId, items: &[Slot], backside: bool) -> Self {
        use sim::tech::{Tk, tk};
        let has_ie = kind(id) == Kind::IeMultiblock
            || sim::tech::crates::is_crate(id)
            || matches!(tk(id), Tk::Desk | Tk::Sorter | Tk::FluidSorter | Tk::Batcher | Tk::LogicUnit | Tk::CircuitTable | Tk::Cloche | Tk::Toolbox | Tk::CraftTable);
        let mb = mb_of(id).filter(|m| has_ie && m.gui());
        let mek = mk::kind(id).filter(|k| matches!(k, mk::Kind::Cube(_) | mk::Kind::FluidTank(_) | mk::Kind::Solar));
        let be = e.lv.entities.get(&pos);
        let own = be.map_or(&[][..], |b| &b.items[..]);
        let at = |i: usize| own.get(i).copied().flatten();
        let tech = be.and_then(|b| b.tech.as_ref());
        let shelf = sim::tech::crates::shelf_menu(pos, id).filter(|_| mb.is_some());
        let mut d = Self {
            pos,
            kind: kind(id),
            mb,
            mek,
            slots: Vec::new(),
            out: None,
            vessel: String::new(),
            rack: Vec::new(),
            busy: Vec::new(),
            cloche: [at(0), at(1)],
            shelf,
            crates: [false; 8],
            backside,
            bp: 0,
            tank: tech.and_then(|t| t.tanks.first().copied()).unwrap_or_default(),
        };
        if let Some((m, list)) = shelf {
            let items = e.lv.entities.get(&m).map_or(&[][..], |b| &b.items[..]);
            d.crates = list.map(|i| items.get(i).copied().flatten().is_some());
        }
        match (mek, mb) {
            (Some(_), _) => {}
            (_, Some(Mb::Mixer)) => d.busy = tech.map_or_else(Vec::new, |t| t.procs.iter().flat_map(|p| p.slots.iter().map(|&s| s as usize)).collect()),
            (_, Some(Mb::Workbench)) => d.bp = at(0).as_ref().and_then(wb::category).map_or(0, |c| wb::recipes(c).len()),
            (_, Some(_)) => {}
            _ => match d.kind {
                Kind::Workbench => d.out = e.bench_result(pos, items),
                Kind::FdPot => d.vessel = e.lv.home_at(pos).vessel.clone(),
                Kind::KgRack => {
                    d.rack = own.to_vec();
                    d.rack.resize(2 * sim::food::kg::RACK, None);
                }
                _ => {}
            },
        }
        d.slots = d.list();
        d
    }

    /// 格子的先后（各个 *Menu 的 addSlot）。
    fn list(&self) -> Vec<SlotRef> {
        if let Some(k) = self.mek {
            let mut v = boxes(0..Self::mek_slots(k));
            v.extend((0..4).map(|i| SlotRef::Armor(3 - i)));
            v.push(SlotRef::Offhand);
            return v;
        }
        let Some(mb) = self.mb else {
            return match self.kind {
                Kind::Generator => boxes(0..1),
                Kind::Stove | Kind::PostBox => boxes(0..6),
                Kind::Recycle => boxes(0..3),
                Kind::Workbench => [boxes(0..12), vec![SlotRef::Result]].concat(),
                // CookingPotMenu：六格原料、盛好的饭、容器、出口
                Kind::FdPot => boxes(0..9),
                Kind::KgRack => boxes(0..sim::food::kg::RACK),
                _ => boxes(0..2),
            };
        };
        match mb {
            Mb::Derrick => boxes(0..1),
            Mb::Coker => boxes(0..5),
            Mb::Hydrotreater | Mb::RadioTower | Mb::FluidSorter => vec![],
            Mb::Squeezer | Mb::Fermenter => boxes(0..11),
            Mb::Mixer => boxes(0..8),
            Mb::Refinery => boxes(0..3),
            // ArcFurnaceMenu：12 原料、4 添加剂、6 产物、炉渣、3 电极
            Mb::ArcFurnace => boxes(0..26),
            // AssemblerMenu：三组 3×3 幽灵格 + 产物、18 格缓冲
            Mb::Assembler => boxes((0..3).flat_map(|i| (21 + i * 9..30 + i * 9).chain([18 + i])).chain(0..18)),
            // ModWorkbenchContainer.rebindSlots：0 蓝图，蓝图能做的，6 格原料
            Mb::Workbench => boxes([0].into_iter().chain(wb::OUT0..wb::OUT0 + self.bp).chain(1..7)),
            Mb::AutoWorkbench => boxes(0..17),
            Mb::ChunkLoader => boxes(0..1),
            Mb::Crate => boxes(0..27),
            Mb::Sorter => boxes(0..48),
            Mb::Cloche => boxes([0, 1, 2, 3, 4, 5, 6]),
            Mb::Toolbox => boxes(0..23),
            // CraftingTableMenu：产物、合成格、存的 18 格
            Mb::CraftTable => boxes([sim::tech::craftingtable::OUT].into_iter().chain(sim::tech::craftingtable::GRID0..sim::tech::craftingtable::GRID0 + 9).chain(0..18)),
            Mb::LogicUnit => boxes(0..10),
            Mb::CircuitTable => boxes(0..5),
            Mb::Batcher => boxes(0..18),
            // ShelfMenu：前面 4 个箱子和背面 4 个叠在一起
            Mb::Shelf => boxes((0..4).flat_map(|c| [c, 4 + c]).flat_map(|k| k * 27..(k + 1) * 27)),
            _ => boxes(0..4),
        }
    }

    fn mek_slots(k: mk::Kind) -> usize {
        match k {
            mk::Kind::Solar => 1,
            _ => 2,
        }
    }

    /// 第 `k` 格收不收 `id`（Slot.mayPlace）。
    pub fn may_place(&self, k: usize, id: BlockId) -> bool {
        let s = Stack::new(id, 1);
        if let Some(m) = self.mek {
            return k < Self::mek_slots(m) && (m != mk::Kind::Solar || gn::charge_accepts(&s));
        }
        let Some(mb) = self.mb else {
            return match self.kind {
                Kind::Generator => rules().fuel(id) > 0,
                Kind::Freezer | Kind::Microwave => k == 0,
                Kind::Stove => k < 3,
                Kind::PostBox => Some(id) != world::blocks::reg().item("package"),
                Kind::FdPot => k < 6 || k == 7,
                Kind::KgRack => sim::food::kg::rack_may(&self.rack, k, id),
                _ => true,
            };
        };
        let n = sim::item::name(id);
        // 沉浸原油的满桶格：液体对得上
        let filled = |ok: &dyn Fn(u16) -> bool| fluid::bucket_fluid(id).is_some_and(|f| ok(f) && (self.tank.amount <= 0 || self.tank.fluid == f));
        match (mb, k) {
            (Mb::Derrick, _) => n == "fluid_pipe",
            // 沉浸原油的炼油设备：满桶格、空桶格、焦化原料格；出来的格子不能放
            (Mb::DistillationTower, 0) => filled(&|f| sim::tech::recipe::distill(fluid::Fs::new(f, 1)).is_some()),
            (Mb::DistillationTower, 2) | (Mb::Coker, 3) => n == "bucket",
            (Mb::Coker, 0) => sim::tech::recipe::coking_item(&s),
            (Mb::Coker, 1) => filled(&|_| true),
            (Mb::CokeOven, 0) => sim::tech::recipe::coke(&s).is_some(),
            // IESlot.NewFluidContainer(ANY)：能装液体的东西
            (Mb::CokeOven, 2) => container(id),
            (Mb::BlastFurnace | Mb::AdvBlastFurnace, 0) => sim::tech::recipe::blast(&s).is_some(),
            // IESlot.BlastFuel
            (Mb::BlastFurnace | Mb::AdvBlastFurnace, 1) => sim::tech::recipe::blast_fuel(&s) > 0,
            (Mb::AlloySmelter, 0 | 1) => true,
            // IESlot.IEFurnaceSFuelSlot：AbstractFurnaceBlockEntity.isFuel 或者桶
            (Mb::AlloySmelter, 2) => rules().fuel(id) > 0 || n == "bucket",
            (Mb::Squeezer | Mb::Fermenter, 0..=7) => true,
            (Mb::Squeezer | Mb::Fermenter, 9) => container(id),
            (Mb::Refinery, 0) => true,
            // MixerMenu.canInsert：正在配的格子不让动
            (Mb::Mixer, 0..=7) => !self.busy.contains(&k),
            (Mb::Refinery, 1) => container(id),
            // IESlot.ArcInput / ArcAdditive / ArcElectrode
            (Mb::ArcFurnace, 0..=11) => sim::tech::recipe::arc_input_ok(&s),
            (Mb::ArcFurnace, 12..=15) => sim::tech::recipe::arc_additive_ok(&s),
            (Mb::ArcFurnace, 23..=25) => n == "graphite_electrode",
            (Mb::Assembler, 0..=17) => true,
            // IESlot.ModWorkbench：蓝图（会改的工具、可调的工具咱们没有）；原料格什么都行，产物格不能放
            (Mb::Workbench, 0) => n == "blueprint",
            (Mb::Workbench, 1..=6) => true,
            // IESlot.AutoBlueprint
            (Mb::AutoWorkbench, 0) => n == "blueprint",
            (Mb::AutoWorkbench, 1..=16) => true,
            (Mb::ChunkLoader, 0) => sim::tech::chunkloader::is_paper(&s),
            (Mb::Crate, _) => sim::tech::crates::allowed(&s),
            (Mb::Toolbox, _) => sim::tech::toolbox::can_insert(&s, k),
            (Mb::CraftTable, _) => k < sim::tech::craftingtable::OUT,
            (Mb::Sorter, 0..48) => true,
            // 过滤格什么都记；缓冲格（界面里是普通 ItemStackHandler）什么都能放
            (Mb::Batcher, 0..18) => true,
            // IESlot.LogicCircuit；IESlot.Tagged（circuits/pcb、logic、solder）
            (Mb::LogicUnit, _) | (Mb::CircuitTable, 3) => n == "logic_circuit",
            (Mb::CircuitTable, 0) => n == "circuit_board",
            (Mb::CircuitTable, 1) => n == "electron_tube",
            (Mb::CircuitTable, 2) => sim::tech::logic::is_solder(&s),
            // ClocheMenu：土和种子要凑得成配方；肥料格只放肥料；产物格不能放
            (Mb::Cloche, 0) => sim::tech::cloche::valid_combination(self.cloche[1], Some(s)),
            (Mb::Cloche, 1) => sim::tech::cloche::valid_combination(Some(s), self.cloche[0]),
            (Mb::Cloche, 2) => sim::tech::cloche::fertilizer(&s) > 0.0,
            // ShelfSlot.mayPlace：那一面、有箱子
            (Mb::Shelf, _) => k / 27 < 8 && (k / 27 >= 4) == self.backside && self.crates[k / 27] && sim::tech::crates::allowed(&s),
            _ => false,
        }
    }

    /// 这一格最多放几个（Slot.getMaxStackSize；None = 照物品）。
    pub fn slot_max(&self, k: usize) -> Option<u8> {
        let mb = self.mb?;
        (mb == Mb::ArcFurnace && (23..=25).contains(&k)
            || matches!(mb, Mb::Workbench | Mb::AutoWorkbench) && k == 0
            || self.bp_out(k).is_some()
            || mb == Mb::LogicUnit
            || mb == Mb::CircuitTable && k == 3
            || mb == Mb::Cloche && k < 2)
            .then_some(1)
    }

    /// 幽灵格：装配机的配方格、分拣器和计量分配器的过滤格，只记样子；产物格也拿不走，见 [`Device::bp_out`]。
    pub fn ghost(&self, k: usize) -> bool {
        self.mb == Some(Mb::Assembler) && (21..48).contains(&k) || self.mb == Some(Mb::Sorter) && k < 48 || self.mb == Some(Mb::Batcher) && k < 9 || self.bp_out(k).is_some()
    }

    /// 工程师工作台的蓝图产物格：第几个（IESlot.BlueprintOutput；拿走才扣料，归 sim 管）。
    pub fn bp_out(&self, k: usize) -> Option<usize> {
        match self.mb? {
            Mb::CircuitTable => (k == sim::tech::logic::TABLE_OUT).then_some(0),
            Mb::CraftTable => (k == sim::tech::craftingtable::OUT).then_some(0),
            Mb::Workbench => (k >= wb::OUT0 && k - wb::OUT0 < self.bp).then(|| k - wb::OUT0),
            _ => None,
        }
    }

    /// Shift 点背包里的东西，往哪几格放（左闭右开）。
    pub fn goes(&self, id: BlockId) -> Option<(usize, usize)> {
        if let Some(m) = self.mek {
            return Some((0, Self::mek_slots(m)));
        }
        if self.mb.is_some() {
            // IEContainerMenu.quickMoveStack：moveItemStackToWithMayPlace(0, ownSlotCount)，逐格看能不能放；
            // 幽灵格不收（ItemBatcherMenu 只往缓冲格送、分拣器什么都不送）
            let first = self.slots.iter().position(|r| matches!(r, SlotRef::Box(k) if !self.ghost(*k) && self.may_place(*k, id)))?;
            return Some((first, self.slots.len()));
        }
        let way = match self.kind {
            Kind::Generator => return (rules().fuel(id) > 0).then_some((0, 1)),
            Kind::Freezer => "freeze",
            Kind::Microwave => "microwave",
            Kind::Stove => return rules().bake("oven", id).map(|_| (0, 3)),
            Kind::Recycle => return Some((0, 3)),
            Kind::Workbench => return Some((0, 12)),
            Kind::FdPot => return Some(if sim::item::name(id) == self.vessel { (7, 8) } else { (0, 6) }),
            Kind::KgRack => return Some((0, sim::food::kg::RACK)),
            _ => return self.may_place(0, id).then_some((0, 6)),
        };
        rules().bake(way, id).map(|_| (0, 1))
    }
}
