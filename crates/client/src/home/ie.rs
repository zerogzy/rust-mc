//! 沉浸工程多方块机器的界面（各个 *Screen）。格子归 gui/screen.rs 管，这里管底图、进度、储罐和提示。
//! 机器的数据每帧从主方块的方块实体抄一份（sync）。

use std::sync::OnceLock;
use std::time::Instant;

use glam::IVec3;
use sim::place::Edits;
use sim::tech::fluid::{self, Tank};
use sim::tech::machine::{Mb, mb_of};
use sim::tech::workbench as wb;
use world::BlockId;

use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{SlotRef, tooltip};
use crate::gui::menu::edit::Edit;
use crate::inventory::Stack;

/// IEContainerScreen.renderLabels 的字色。
const LABEL: u32 = 0xFFF7_7F34;
const GRAY: u32 = 0xFFAA_AAAA;
const WHITE: u32 = 0xFFFF_FFFF;
/// 区块加载器的列表框、一页几行（(86 - 0) / 9）。
const NEAR: [f32; 4] = [6.0, 52.0, 100.0, 86.0];
const NEAR_PER_PAGE: usize = 9;
/// 无线电塔的频率条（FrequencySlider：(8,8) 204×48）和频率范围。
const SLIDER: [f32; 4] = [8.0, 8.0, 204.0, 48.0];
const FREQ: (i32, i32) = (sim::tech::radio::FREQ_MIN, sim::tech::radio::FREQ_MAX);
const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
/// DyeColor.getTextureDiffuseColor。
pub(crate) const DYE_RGB: [u32; 16] = [0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21];

/// Utils.formatDouble(.., "##,###")。
fn thousands(n: i32) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub struct IeGui {
    pub pos: IVec3,
    mb: Mb,
    tanks: Vec<Tank>,
    v: [i32; 8],
    /// 改良高炉两边的预热器转不转。
    heaters: [bool; 2],
    energy: i64,
    /// 精炼厂的催化剂格空着（空着时鼠标放上去有提示）。
    cat_empty: bool,
    /// 搅拌机：正在配的格子和剩下的进度（MixerMenu.SlotProgress）；电弧炉：原料格和走了几成（ArcFurnaceMenu.ProcessSlot）。
    progress: Vec<(usize, f32)>,
    /// 电弧炉“分开”按钮鼠标在上面（手上没东西时才算）。
    hover_btn: bool,
    /// 手上拿着东西。
    pub carrying: bool,
    /// 装配机：三个配方合出来的东西、产物格空着没有。
    pattern_out: [Option<Stack>; 3],
    out_empty: [bool; 3],
    /// 鼠标在界面上的位置（按钮高亮）。
    mouse: [f32; 2],
    /// 工程师工作台：蓝图的配方（BLUEPRINT 下标）、各产物格有没有东西、第几页（ModWorkbenchContainer.currentPage）。
    bp: Vec<usize>,
    bp_has: Vec<bool>,
    page: usize,
    /// 区块加载器：范围里会走刻的方块（名字、位置）、列表滚到哪、水晶在哪、鼠标停在哪一行多久（GuiReactiveList）。
    near: Vec<(&'static str, Vec<IVec3>)>,
    near_off: usize,
    crystal: glam::DVec3,
    hover_row: Option<usize>,
    hover_t: u32,
    /// 无线电塔：按着频率条在拖、存的 16 个频率、界面上的点（别的塔的方向）。
    pub dragging: bool,
    saved: [i32; 16],
    radio_near: Vec<glam::DVec3>,
    /// 木箱：名字框（CrateScreen.nameField，开界面时填上现在的名字）、开界面时的名字、在打字、方块实体的名字。
    name: Option<Edit>,
    name0: String,
    pub naming: bool,
    title: u32,
    /// 货架：主方块和这一格的 8 个箱子（ShelfLogic.getMenuItemHandler 的顺序）、看背面、8 个箱子。
    pub shelf: Option<(IVec3, [usize; 8])>,
    pub backside: bool,
    crates: [Option<Stack>; 8],
    /// 方块名（木箱 / 加固木箱的默认名字）。
    block: &'static str,
    /// 分拣器：48 个过滤格、各格选的标签；手上拿的东西（流体分拣器点格子用）。
    filters: Vec<Option<Stack>>,
    tags: Vec<String>,
    pub carried: Option<Stack>,
    /// 计量分配器各格的红石颜色。
    colors: Vec<i32>,
    /// 电路台的界面状态。
    pub circuit: Option<super::circuit::Circuit>,
    /// 空着的格子（电路台的格子提示用）。
    empty: Vec<bool>,
    /// 钟罩：土、种子（凑配方用）。
    cloche_items: [Option<Stack>; 2],
    /// 沉浸原油钻井架（自己一套界面）。
    derrick: Option<Box<super::derrick::DerrickGui>>,
    /// 沉浸原油的炼油设备。
    refining: Option<Box<super::refining::RefiningGui>>,
}

/// SorterMenu / FluidSorterMenu：第 side 面第 i 个过滤格的左上角。
fn sorter_slot(side: usize, i: usize) -> [f32; 2] {
    let x = 4 + side / 2 * 58 + if i < 3 { i * 18 } else if i > 4 { (i - 5) * 18 } else if i == 3 { 0 } else { 36 };
    let y = 22 + side % 2 * 76 + if i < 3 { 0 } else if i > 4 { 36 } else { 18 };
    [x as f32, y as f32]
}

/// SorterScreen.FilterBit：TAG、DAMAGE、COMPONENTS 的名字和在设置里的位。
const FILTER_BITS: [(&str, i32); 3] = [("tag", sim::tech::sorter::TAGS), ("damage", sim::tech::sorter::IGNORE_DAMAGE), ("components", sim::tech::sorter::COMPONENTS)];

/// FilterBit 按钮的框。
fn sorter_button(side: usize, bit: usize) -> [f32; 4] {
    [(3 + side / 2 * 58 + bit * 18) as f32, (3 + side % 2 * 76) as f32, 18.0, 18.0]
}

/// FluidSorterScreen 的组件按钮。
fn fsorter_button(side: usize) -> [f32; 4] {
    [(21 + side / 2 * 58) as f32, (3 + side % 2 * 76) as f32, 18.0, 18.0]
}

/// Utils.getModName：模组显示名。
fn mod_name(ns: &str) -> &str {
    match ns {
        "minecraft" => "Minecraft",
        "c" => "Common",
        "immersiveengineering" => "Immersive Engineering",
        "immersivepetroleum" => "Immersive Petroleum",
        "mekanism" => "Mekanism",
        "mekanismgenerators" => "Mekanism: Generators",
        "computercraft" => "CC: Tweaked",
        "farmersdelight" => "Farmer's Delight",
        "pointblank" => "Point Blank",
        "refurbished_furniture" => "MrCrayfish's Furniture Mod: Refurbished",
        "sophisticatedbackpacks" => "Sophisticated Backpacks",
        _ => ns,
    }
}

/// FilterTag.getComponent：标签的名字（tag.item.命名空间.路径，没有就 #标签），模组的写“物品由谁添加”。
fn tag_label(g: &Gui, tag: &str) -> String {
    if let Some(m) = tag.strip_prefix("modid:") {
        return g.fill("desc.immersiveengineering.info.filter.tag.from_mod", &[mod_name(m)]);
    }
    let (ns, path) = tag.split_once(':').unwrap_or(("minecraft", tag));
    let k = format!("tag.item.{ns}.{}", path.replace('/', "."));
    let s = g.tr(&k);
    if s == k { format!("#{tag}") } else { s }
}

/// FluidInfoArea：储罐在界面上的框、外框贴图和大小。
struct TankArea {
    tank: usize,
    rect: [f32; 4],
    overlay: &'static str,
    ow: f32,
    oh: f32,
}

impl IeGui {
    pub fn new(pos: IVec3, id: BlockId) -> Option<Self> {
        Some(Self { pos, mb: mb_of(id).filter(|m| m.gui())?, tanks: Vec::new(), v: [0; 8], heaters: [false; 2], energy: 0, cat_empty: false, progress: Vec::new(), hover_btn: false, carrying: false, pattern_out: [None; 3], out_empty: [true; 3], mouse: [-1.0; 2], bp: Vec::new(), bp_has: Vec::new(), page: 0, near: Vec::new(), near_off: 0, crystal: glam::DVec3::ZERO, hover_row: None, hover_t: 0, dragging: false, saved: [0; 16], radio_near: Vec::new(), name: None, name0: String::new(), naming: false, title: 0, shelf: sim::tech::crates::shelf_menu(pos, id), backside: false, crates: [None; 8], block: world::blocks::reg().block(id).name, filters: Vec::new(), tags: Vec::new(), carried: None, colors: Vec::new(), circuit: (mb_of(id) == Some(Mb::CircuitTable)).then(super::circuit::Circuit::new), empty: Vec::new(), cloche_items: [None; 2], derrick: (mb_of(id) == Some(Mb::Derrick)).then(|| Box::new(super::derrick::DerrickGui::new(pos))), refining: mb_of(id).filter(|&k| super::refining::RefiningGui::is(k)).map(|k| Box::new(super::refining::RefiningGui::new(pos, k))) })
    }

    fn tex(&self) -> &'static str {
        match self.mb {
            Mb::CokeOven => "coke_oven",
            Mb::BlastFurnace | Mb::AdvBlastFurnace => "blast_furnace",
            Mb::AlloySmelter => "alloy_smelter",
            Mb::Squeezer => "squeezer",
            Mb::Fermenter => "fermenter",
            Mb::Refinery => "refinery",
            Mb::Mixer => "mixer",
            Mb::ArcFurnace => "arc_furnace",
            Mb::Assembler => "assembler",
            Mb::Workbench => "workbench",
            Mb::AutoWorkbench => "auto_workbench",
            Mb::ChunkLoader => "chunk_loader",
            Mb::RadioTower => "radio_tower",
            Mb::Crate => "crate",
            Mb::Shelf => "shelf",
            Mb::Sorter | Mb::FluidSorter => "sorter",
            Mb::Batcher => "item_batcher",
            Mb::LogicUnit => "logic_unit",
            Mb::CircuitTable => "circuit_table",
            Mb::Cloche => "cloche",
            Mb::Toolbox => "toolbox",
            Mb::CraftTable => "craftingtable",
            _ => unreachable!(),
        }
    }

    /// 宽、高、自己的格子、背包左上角（各个 *Menu 的 addSlot）。
    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        if let Some(d) = &self.derrick {
            return d.layout();
        }
        if let Some(r) = &self.refining {
            return r.layout();
        }
        match self.mb {
            Mb::CokeOven => (176.0, 166.0, vec![(SlotRef::Box(0), 30.0, 35.0), (SlotRef::Box(1), 85.0, 35.0), (SlotRef::Box(2), 152.0, 17.0), (SlotRef::Box(3), 152.0, 53.0)], [8.0, 84.0]),
            // BlastFurnaceMenu；改良的界面宽 210（右边多一块预热器）
            Mb::BlastFurnace | Mb::AdvBlastFurnace => (
                if self.mb == Mb::AdvBlastFurnace { 210.0 } else { 176.0 },
                166.0,
                vec![(SlotRef::Box(0), 52.0, 17.0), (SlotRef::Box(1), 52.0, 53.0), (SlotRef::Box(2), 112.0, 17.0), (SlotRef::Box(3), 112.0, 53.0)],
                [8.0, 84.0],
            ),
            // SqueezerMenu / FermenterMenu：8 格原料（发酵机靠上 16）、产物、空桶、满桶；背包在 85
            Mb::Squeezer | Mb::Fermenter => {
                let y0 = if self.mb == Mb::Squeezer { 35.0 } else { 19.0 };
                let mut v: Vec<_> = (0..8).map(|i| (SlotRef::Box(i), 8.0 + (i % 4) as f32 * 18.0, y0 + (i / 4) as f32 * 18.0)).collect();
                v.extend([(SlotRef::Box(8), 91.0, 53.0), (SlotRef::Box(9), 134.0, 17.0), (SlotRef::Box(10), 134.0, 53.0)]);
                (176.0, 166.0, v, [8.0, 85.0])
            }
            // RefineryMenu：催化剂、空桶、满桶
            // MixerMenu：8 格两列；界面高 167，背包在 86
            Mb::Mixer => (176.0, 167.0, (0..8).map(|i| (SlotRef::Box(i), 7.0 + (i % 2) as f32 * 21.0, 7.0 + (i / 2) as f32 * 18.0)).collect(), [8.0, 86.0]),
            Mb::Refinery => (176.0, 166.0, vec![(SlotRef::Box(0), 73.0, 26.0), (SlotRef::Box(1), 133.0, 15.0), (SlotRef::Box(2), 133.0, 54.0)], [8.0, 85.0]),
            // ArcFurnaceMenu：12 原料、4 添加剂、6 产物、炉渣、3 电极；界面高 207，背包在 126
            Mb::ArcFurnace => {
                let mut v: Vec<_> = (0..12).map(|i| (SlotRef::Box(i), 10.0 + (i % 3) as f32 * 21.0, 34.0 + (i / 3) as f32 * 18.0)).collect();
                v.extend((0..4).map(|i| (SlotRef::Box(12 + i), 114.0 + (i % 2) as f32 * 18.0, 34.0 + (i / 2) as f32 * 18.0)));
                v.extend((0..6).map(|i| (SlotRef::Box(16 + i), 78.0 + (i % 3) as f32 * 18.0, 80.0 + (i / 3) as f32 * 18.0)));
                v.push((SlotRef::Box(22), 132.0, 98.0));
                v.extend([(SlotRef::Box(23), 62.0, 10.0), (SlotRef::Box(24), 80.0, 10.0), (SlotRef::Box(25), 98.0, 10.0)]);
                (176.0, 207.0, v, [8.0, 126.0])
            }
            // AssemblerMenu：三组 3×3 幽灵格 + 产物、18 格缓冲；界面 230×218，背包在 (13, 137)
            Mb::Assembler => {
                let mut v = Vec::new();
                for i in 0..3 {
                    for j in 0..9 {
                        v.push((SlotRef::Box(21 + i * 9 + j), 9.0 + (i * 58) as f32 + (j % 3 * 18) as f32, 7.0 + (j / 3 * 18) as f32));
                    }
                    v.push((SlotRef::Box(18 + i), 27.0 + (i * 58) as f32, 64.0));
                }
                v.extend((0..18).map(|i| (SlotRef::Box(i), 13.0 + (i % 9 * 18) as f32, 87.0 + (i / 9 * 18) as f32)));
                (230.0, 218.0, v, [13.0, 137.0])
            }
            // ModWorkbenchContainer.rebindSlots：0 蓝图，蓝图能做的（这一页的，每页 9 个），6 格原料；界面高 168，背包在 87
            Mb::Workbench => {
                let mut v = vec![(SlotRef::Box(0), 24.0, 22.0)];
                for i in 0..self.bp.len() {
                    let (x, y) = if i / 9 == self.page { (118.0 + (i % 3 * 18) as f32, 21.0 + (i % 9 / 3 * 18) as f32) } else { (-2000.0, -2000.0) };
                    v.push((SlotRef::Box(wb::OUT0 + i), x, y));
                }
                v.extend((0..6).map(|i| (SlotRef::Box(1 + i), if i % 2 == 0 { 74.0 } else { 92.0 }, 21.0 + (i / 2 * 18) as f32)));
                (176.0, 168.0, v, [8.0, 87.0])
            }
            // AutoWorkbenchMenu：蓝图 (102,69)，16 格原料 4×4；界面高 184，背包在 103
            Mb::AutoWorkbench => {
                let mut v = vec![(SlotRef::Box(0), 102.0, 69.0)];
                v.extend((0..16).map(|i| (SlotRef::Box(1 + i), 7.0 + (i % 4 * 18) as f32, 24.0 + (i / 4 * 18) as f32)));
                (176.0, 184.0, v, [8.0, 103.0])
            }
            // ChunkLoaderMenu：纸 (124,94)；界面高 241，背包在 160
            Mb::ChunkLoader => (176.0, 241.0, vec![(SlotRef::Box(0), 124.0, 94.0)], [8.0, 160.0]),
            // RadioTowerMenu：没有格子，也没有背包
            Mb::RadioTower => (240.0, 150.0, vec![], [-4000.0, -4000.0]),
            // CrateMenu：27 格；界面高 168，背包在 87
            Mb::Crate => (176.0, 168.0, (0..27).map(|i| (SlotRef::Box(i), 8.0 + (i % 9 * 18) as f32, 18.0 + (i / 9 * 18) as f32)).collect(), [8.0, 87.0]),
            // SorterMenu：48 个幽灵格；界面高 244，背包在 163
            Mb::Sorter => (176.0, 244.0, (0..48).map(|k| { let [x, y] = sorter_slot(k / 8, k % 8); (SlotRef::Box(k), x, y) }).collect(), [8.0, 163.0]),
            Mb::FluidSorter => (176.0, 244.0, vec![], [8.0, 163.0]),
            // ItemBatcherMenu：过滤 9 格 (8+i*18, 30)、缓冲 9 格 (8+i*18, 59)；界面高 199，背包在 118
            // LogicUnitMenu：10 格 (44+i%5*18, 19+i/5*18)；CircuitTableMenu：电路板 / 电子管 / 焊料 (8, 14/34/54)、改写 (175, 24)、产物 (194, 56)；背包都在 85
            // ClocheMenu：土、种子、肥料、四个产物
            Mb::Cloche => (
                176.0,
                166.0,
                [(0, 62.0, 54.0), (1, 62.0, 34.0), (2, 8.0, 59.0)].into_iter().chain((0..4).map(|i| (3 + i, 116.0 + (i % 2 * 18) as f32, 34.0 + (i / 2 * 18) as f32))).map(|(k, x, y)| (SlotRef::Box(k), x, y)).collect(),
                [8.0, 85.0],
            ),
            // ToolboxMenu：吃的 3、工具 7、接线 6、随便 7；界面高 238（底图往上多画 17），背包在 157
            Mb::Toolbox => {
                let mut v: Vec<(usize, f32, f32)> = vec![(0, 48.0, 24.0), (1, 30.0, 42.0), (2, 48.0, 42.0), (3, 75.0, 24.0), (4, 93.0, 24.0), (5, 111.0, 24.0), (6, 75.0, 42.0), (7, 93.0, 42.0), (8, 111.0, 42.0), (9, 129.0, 42.0)];
                v.extend((0..6).map(|j| (10 + j, 35.0 + (j * 18) as f32, 77.0)));
                v.extend((0..7).map(|j| (16 + j, 26.0 + (j * 18) as f32, 112.0)));
                (176.0, 238.0, v.into_iter().map(|(k, x, y)| (SlotRef::Box(k), x, y)).collect(), [8.0, 157.0])
            }
            // CraftingTableMenu：产物 (124,35)、合成格 (30+i%3*18, 17+i/3*18)、存的 18 格 (8+i%9*18, 79+i/9*18)；界面高 210，背包在 129
            Mb::CraftTable => {
                let mut v = vec![(SlotRef::Box(sim::tech::craftingtable::OUT), 124.0, 35.0)];
                v.extend((0..9).map(|i| (SlotRef::Box(sim::tech::craftingtable::GRID0 + i), 30.0 + (i % 3 * 18) as f32, 17.0 + (i / 3 * 18) as f32)));
                v.extend((0..18).map(|i| (SlotRef::Box(i), 8.0 + (i % 9 * 18) as f32, 79.0 + (i / 9 * 18) as f32)));
                (176.0, 210.0, v, [8.0, 129.0])
            }
            Mb::LogicUnit => (176.0, 166.0, (0..10).map(|i| (SlotRef::Box(i), 44.0 + (i % 5 * 18) as f32, 19.0 + (i / 5 * 18) as f32)).collect(), [8.0, 85.0]),
            Mb::CircuitTable => (234.0, 182.0, vec![(SlotRef::Box(0), 8.0, 14.0), (SlotRef::Box(1), 8.0, 34.0), (SlotRef::Box(2), 8.0, 54.0), (SlotRef::Box(3), 175.0, 24.0), (SlotRef::Box(4), 194.0, 56.0)], [8.0, 85.0]),
            Mb::Batcher => (176.0, 199.0, (0..18).map(|k| (SlotRef::Box(k), 8.0 + (k % 9 * 18) as f32, if k < 9 { 30.0 } else { 59.0 })).collect(), [8.0, 118.0]),
            // ShelfMenu：4 个箱子两两一排（176 宽、69 高），前面 4 个和背面 4 个叠在一起，只显示一面、有箱子的；背包在 (88+8, 138+13)
            Mb::Shelf => {
                let mut v = Vec::new();
                for c in 0..4 {
                    let (x, y) = ((c % 2 * 176) as f32, (c / 2 * 69) as f32);
                    for (side, k) in [(false, c), (true, 4 + c)] {
                        let on = side == self.backside && self.crates[k].is_some();
                        for i in 0..27 {
                            let (sx, sy) = if on { (8.0 + x + (i % 9 * 18) as f32, 13.0 + y + (i / 9 * 18) as f32) } else { (-4000.0, -4000.0) };
                            v.push((SlotRef::Box(k * 27 + i), sx, sy));
                        }
                    }
                }
                (352.0, 232.0, v, [96.0, 151.0])
            }
            _ => (176.0, 166.0, vec![(SlotRef::Box(0), 38.0, 17.0), (SlotRef::Box(1), 66.0, 17.0), (SlotRef::Box(2), 52.0, 53.0), (SlotRef::Box(3), 120.0, 35.0)], [8.0, 84.0]),
        }
    }

    /// 这一格放得进 id 吗（Slot.mayPlace）。
    pub fn may_place(&self, k: usize, id: BlockId) -> bool {
        if self.derrick.is_some() {
            return world::blocks::reg().block(id).name == "fluid_pipe";
        }
        if let Some(r) = &self.refining {
            return r.may_place(k, id);
        }
        let s = Stack::new(id, 1);
        match (self.mb, k) {
            (Mb::CokeOven, 0) => sim::tech::recipe::coke(&s).is_some(),
            // IESlot.NewFluidContainer(ANY)：能装液体的东西
            (Mb::CokeOven, 2) => container(id),
            (Mb::BlastFurnace | Mb::AdvBlastFurnace, 0) => sim::tech::recipe::blast(&s).is_some(),
            // IESlot.BlastFuel
            (Mb::BlastFurnace | Mb::AdvBlastFurnace, 1) => sim::tech::recipe::blast_fuel(&s) > 0,
            (Mb::AlloySmelter, 0 | 1) => true,
            // IESlot.IEFurnaceSFuelSlot：AbstractFurnaceBlockEntity.isFuel 或者桶
            (Mb::AlloySmelter, 2) => sim::rules::rules().fuel(id) > 0 || sim::item::name(id) == "bucket",
            (Mb::Squeezer | Mb::Fermenter, 0..=7) => true,
            (Mb::Squeezer | Mb::Fermenter, 9) => container(id),
            (Mb::Refinery, 0) => true,
            // MixerMenu.canInsert：正在配的格子不让动
            (Mb::Mixer, 0..=7) => !self.progress.iter().any(|p| p.0 == k),
            (Mb::Refinery, 1) => container(id),
            // IESlot.ArcInput / ArcAdditive / ArcElectrode
            (Mb::ArcFurnace, 0..=11) => sim::tech::recipe::arc_input_ok(&s),
            (Mb::ArcFurnace, 12..=15) => sim::tech::recipe::arc_additive_ok(&s),
            (Mb::ArcFurnace, 23..=25) => sim::item::name(id) == "graphite_electrode",
            (Mb::Assembler, 0..=17) => true,
            // IESlot.ModWorkbench：蓝图（会改的工具、可调的工具咱们没有）；原料格什么都行，产物格不能放
            (Mb::Workbench, 0) => sim::item::name(id) == "blueprint",
            (Mb::Workbench, 1..=6) => true,
            // IESlot.AutoBlueprint
            (Mb::AutoWorkbench, 0) => sim::item::name(id) == "blueprint",
            (Mb::AutoWorkbench, 1..=16) => true,
            (Mb::ChunkLoader, 0) => sim::tech::chunkloader::is_paper(&s),
            (Mb::Crate, _) => sim::tech::crates::allowed(&s),
            (Mb::Toolbox, _) => sim::tech::toolbox::can_insert(&s, k),
            (Mb::CraftTable, _) => k < sim::tech::craftingtable::OUT,
            (Mb::Sorter, 0..48) => true,
            // 过滤格什么都记；缓冲格（界面里是普通 ItemStackHandler）什么都能放
            (Mb::Batcher, 0..18) => true,
            // IESlot.LogicCircuit；IESlot.Tagged（circuits/pcb、logic、solder）
            (Mb::LogicUnit, _) | (Mb::CircuitTable, 3) => sim::item::name(id) == "logic_circuit",
            (Mb::CircuitTable, 0) => sim::item::name(id) == "circuit_board",
            (Mb::CircuitTable, 1) => sim::item::name(id) == "electron_tube",
            (Mb::CircuitTable, 2) => sim::tech::logic::is_solder(&s),
            // ClocheMenu：土和种子要凑得成配方；肥料格只放肥料；产物格不能放
            (Mb::Cloche, 0) => sim::tech::cloche::valid_combination(self.cloche_items[1], Some(s)),
            (Mb::Cloche, 1) => sim::tech::cloche::valid_combination(Some(s), self.cloche_items[0]),
            (Mb::Cloche, 2) => sim::tech::cloche::fertilizer(&s) > 0.0,
            // ShelfSlot.mayPlace：那一面、有箱子
            (Mb::Shelf, _) => k / 27 < 8 && (k / 27 >= 4) == self.backside && self.crates[k / 27].is_some() && sim::tech::crates::allowed(&s),
            _ => false,
        }
    }

    /// Slot.getMaxStackSize：电极格只放一根。
    pub fn slot_max(&self, k: usize) -> Option<u8> {
        (self.mb == Mb::ArcFurnace && (23..=25).contains(&k) || matches!(self.mb, Mb::Workbench | Mb::AutoWorkbench) && k == 0 || self.bp_out(k).is_some() || self.mb == Mb::LogicUnit || self.mb == Mb::CircuitTable && k == 3 || self.mb == Mb::Cloche && k < 2).then_some(1)
    }

    /// 幽灵格：装配机的配方格。
    pub fn ghost(&self, k: usize) -> bool {
        self.mb == Mb::Assembler && (21..48).contains(&k) || self.mb == Mb::Sorter && k < 48 || self.mb == Mb::Batcher && k < 9 || self.bp_out(k).is_some()
    }

    /// 工程师工作台的蓝图产物格：第几个（IESlot.BlueprintOutput；拿走才扣料，归 sim 管）。
    pub fn bp_out(&self, k: usize) -> Option<usize> {
        if self.mb == Mb::CircuitTable {
            return (k == sim::tech::logic::TABLE_OUT).then_some(0);
        }
        if self.mb == Mb::CraftTable {
            return (k == sim::tech::craftingtable::OUT).then_some(0);
        }
        (self.mb == Mb::Workbench && k >= wb::OUT0 && k - wb::OUT0 < self.bp.len()).then(|| k - wb::OUT0)
    }

    /// 电弧炉原料格：名字后面接灰色的进度（" #00%"）。
    pub fn slot_suffix(&self, k: usize) -> Option<String> {
        if self.mb != Mb::ArcFurnace {
            return None;
        }
        let &(_, f) = self.progress.iter().find(|p| p.0 == k)?;
        Some(format!("§7 {:02}%", (f * 100.0).round() as i32))
    }

    /// 鼠标在不在“分开”按钮上（手上没拿东西）。
    pub fn hover(&mut self, x: f32, y: f32) {
        if let Some(d) = &mut self.derrick {
            d.hover(x, y);
        }
        if let Some(r) = &mut self.refining {
            r.hover(x, y);
        }
        self.mouse = [x, y];
        if self.mb == Mb::ChunkLoader {
            let row = inside(NEAR, [x, y]).then(|| ((y - NEAR[1]) / 9.0) as usize).filter(|&i| i < NEAR_PER_PAGE);
            if row.is_some() && row == self.hover_row {
                self.hover_t += 1;
            } else {
                self.hover_t = 0;
            }
            self.hover_row = row;
        }
        self.hover_btn = self.mb == Mb::ArcFurnace && !self.carrying && inside([10.0, 10.0, 16.0, 16.0], [x, y]);
    }

    /// Shift 点背包里的东西：按顺序找第一个放得进的格子（IEContainerMenu.quickMoveStack）。
    pub fn goes(&self, id: BlockId) -> Option<(usize, usize)> {
        // IEContainerMenu.quickMoveStack：moveItemStackToWithMayPlace(0, ownSlotCount)，逐格看能不能放
        let l = self.layout().2;
        // 幽灵格不收（ItemBatcherMenu 只往缓冲格送、分拣器什么都不送）
        let first = l.iter().position(|(r, _, _)| matches!(r, SlotRef::Box(k) if !self.ghost(*k) && self.may_place(*k, id)))?;
        Some((first, l.len()))
    }

    pub fn sync(&mut self, e: &Edits) {
        if let Some(d) = &mut self.derrick {
            return d.sync(e);
        }
        if let Some(r) = &mut self.refining {
            return r.sync(e);
        }
        if matches!(self.mb, Mb::Crate | Mb::Toolbox) {
            self.title = e.lv.entities.get(&self.pos).map_or(0, |b| b.title);
        }
        if let Some((m, list)) = self.shelf {
            let items = e.lv.entities.get(&m).map_or(&[][..], |b| &b.items[..]);
            self.crates = list.map(|i| items.get(i).copied().flatten());
        }
        let t = e.lv.entities.get(&self.pos).and_then(|b| b.tech.as_ref());
        self.empty = e.lv.entities.get(&self.pos).map_or_else(Vec::new, |b| b.items.iter().map(|s| s.is_none()).collect());
        if let Some(c) = &mut self.circuit {
            let items = e.lv.entities.get(&self.pos).map_or(&[][..], |b| &b.items[..]);
            c.sync(items, t.map_or(0, |t| t.energy));
        }
        if self.mb == Mb::Batcher {
            self.colors = t.map_or_else(Vec::new, |t| t.ext.clone());
        }
        if self.mb == Mb::Sorter {
            self.filters = e.lv.entities.get(&self.pos).map_or_else(Vec::new, |b| b.items.clone());
            self.tags = t.map_or_else(Vec::new, |t| t.names.clone());
        }
        self.tanks = t.map_or_else(Vec::new, |t| t.tanks.clone());
        self.v = t.map_or([0; 8], |t| t.v);
        self.energy = t.map_or(0, |t| t.energy);
        self.progress.clear();
        if self.mb == Mb::Mixer
            && let Some(t) = t
        {
            for p in &t.procs {
                let max = sim::tech::recipe::MIXER.get(p.r as usize).map_or(1, |r| r.rec.time.max(1));
                for &s in &p.slots {
                    self.progress.push((s as usize, 1.0 - p.tick as f32 / max as f32));
                }
            }
        }
        if self.mb == Mb::Cloche
            && let Some(b) = e.lv.entities.get(&self.pos)
        {
            // getGuiProgress：growth / 配方时间
            self.cloche_items = [b.items.first().copied().flatten(), b.items.get(1).copied().flatten()];
            let fs = self.tanks.first().copied().unwrap_or_default();
            if let Some(r) = sim::tech::cloche::find(self.cloche_items[1], self.cloche_items[0], sim::tech::fluid::Fs { fluid: fs.fluid, amount: fs.amount, press: false }) {
                self.progress.push((0, (sim::tech::cloche::growth(&self.v) / r.time as f32).clamp(0.0, 1.0)));
            }
        }
        if self.mb == Mb::ArcFurnace
            && let Some(t) = t
        {
            for p in &t.procs {
                let max = sim::tech::recipe::ARC.get(p.r as usize).map_or(1, |r| r.rec.time.max(1));
                if let Some(&s) = p.slots.first() {
                    self.progress.push((s as usize, p.tick as f32 / max as f32));
                }
            }
        }
        if self.mb == Mb::Assembler
            && let Some(b) = e.lv.entities.get(&self.pos)
        {
            for i in 0..3 {
                self.pattern_out[i] = sim::tech::assembler::pattern_output(&b.items, i);
                self.out_empty[i] = b.items.get(18 + i).is_none_or(|s| s.is_none());
            }
        }
        if matches!(self.mb, Mb::Workbench | Mb::AutoWorkbench) {
            let items = e.lv.entities.get(&self.pos).map_or(&[][..], |b| &b.items[..]);
            let cat = items.first().copied().flatten().as_ref().and_then(wb::category);
            let bp = cat.map_or_else(Vec::new, wb::recipes);
            if bp != self.bp {
                self.page = 0;
            }
            self.bp_has = (0..bp.len()).map(|i| items.get(wb::OUT0 + i).is_some_and(|s| s.is_some())).collect();
            self.bp = bp;
        }
        self.cat_empty = e.lv.entities.get(&self.pos).is_none_or(|b| b.items.first().is_none_or(|s| s.is_none()));
        if self.mb == Mb::AdvBlastFurnace {
            self.heaters = e.heaters_active(self.pos);
        }
        if self.mb == Mb::RadioTower {
            self.saved = e.radio_saved(self.pos);
            self.radio_near = e.radio_nearby(self.pos);
        }
        if self.mb == Mb::ChunkLoader {
            self.near = e.chunk_loader_nearby(self.pos);
            self.near_off = self.near_off.min(self.near.len().saturating_sub(NEAR_PER_PAGE));
            let id = e.get(self.pos);
            self.crystal = e.mb_abs(self.pos, id, sim::tech::chunkloader::CRYSTAL).map_or(self.pos.as_dvec3(), |p| p.as_dvec3() + 0.5);
        }
    }

    /// 区块加载器列表滚动（GuiReactiveList.mouseScrolled）。
    pub fn wheel(&mut self, dy: f32, out: &mut Vec<super::Do>) -> bool {
        if let Some(c) = &mut self.circuit {
            return c.wheel(self.mouse, dy);
        }
        // SorterScreen.mouseScrolled：开了标签的那面，在过滤格上滚 = 换标签
        if self.mb == Mb::Sorter
            && !self.carrying
            && let Some(k) = (0..48).find(|&k| { let [x, y] = sorter_slot(k / 8, k % 8); inside([x, y, 16.0, 16.0], self.mouse) })
        {
            if self.v[k / 8] & sim::tech::sorter::TAGS == 0 {
                return false;
            }
            let Some(s) = self.filters.get(k).copied().flatten() else { return false };
            let tags = sim::tech::sorter::tags_for(s.id);
            if tags.is_empty() {
                return false;
            }
            let up = dy > 0.0;
            let cur = self.tags.get(k).filter(|t| !t.is_empty());
            let index = cur.and_then(|c| tags.iter().position(|t| t == c)).map_or(if up { 0 } else { -1 }, |i| i as i32);
            let n = tags.len() as i32;
            let new = tags[(index + if up { -1 } else { 1 }).rem_euclid(n) as usize].clone();
            self.tags.resize(48, String::new());
            self.tags[k] = new.clone();
            out.push(super::Do::IeSorterTag(self.pos, k, new));
            return true;
        }
        // FrequencySlider.mouseScrolled：±1
        if self.mb == Mb::RadioTower && inside(SLIDER, self.mouse) {
            let f = (self.v[0] + if dy > 0.0 { 1 } else { -1 }).clamp(FREQ.0, FREQ.1);
            out.push(super::Do::IeRadioFreq(self.pos, f));
            return true;
        }
        if self.mb != Mb::ChunkLoader || self.near.len() <= NEAR_PER_PAGE {
            return false;
        }
        let max = self.near.len() - NEAR_PER_PAGE;
        if dy < 0.0 && self.near_off < max {
            self.near_off += 1;
        }
        if dy > 0.0 && self.near_off > 0 {
            self.near_off -= 1;
        }
        true
    }

    fn areas(&self) -> Vec<TankArea> {
        match self.mb {
            Mb::CokeOven => vec![TankArea { tank: 0, rect: [129.0, 20.0, 16.0, 47.0], overlay: "coke_oven/tank_overlay", ow: 20.0, oh: 51.0 }],
            Mb::Squeezer => vec![TankArea { tank: 0, rect: [112.0, 21.0, 16.0, 47.0], overlay: "squeezer/tank_overlay", ow: 20.0, oh: 51.0 }],
            Mb::Fermenter => vec![TankArea { tank: 0, rect: [112.0, 21.0, 16.0, 47.0], overlay: "fermenter/tank_overlay", ow: 20.0, oh: 51.0 }],
            Mb::Refinery => [(0, 13.0), (1, 40.0), (2, 109.0)]
                .into_iter()
                .map(|(i, x)| TankArea { tank: i, rect: [x, 20.0, 16.0, 47.0], overlay: "refinery/tank_overlay", ow: 20.0, oh: 51.0 })
                .collect(),
            Mb::Assembler => [(0, 204.0, 13.0), (1, 182.0, 70.0), (2, 204.0, 70.0)]
                .into_iter()
                .map(|(i, x, y)| TankArea { tank: i, rect: [x, y, 16.0, 46.0], overlay: "assembler/tank_overlay", ow: 20.0, oh: 50.0 })
                .collect(),
            Mb::Cloche => vec![TankArea { tank: 0, rect: [8.0, 8.0, 16.0, 47.0], overlay: "cloche/tank_overlay", ow: 20.0, oh: 51.0 }],
            _ => vec![],
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        if let Some(d) = &mut self.derrick {
            return d.draw(g, cv, l, t);
        }
        if let Some(r) = &mut self.refining {
            return r.draw(g, cv, l, t);
        }
        let (w, h, _, _) = self.layout();
        let Some(bg) = g.tex(&format!("ie/gui/{}", self.tex())) else { return };
        if self.mb == Mb::Shelf {
            return self.draw_shelf(g, cv, l, t, bg);
        }
        if self.mb == Mb::Crate {
            cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
            // 名字框：开界面时填上现在的名字（起过名的用名字，没起的用方块名）
            if self.name.is_none() {
                let n = if self.title != 0 { sim::item::title_text(self.title).to_string() } else { g.tr(&format!("block.immersiveengineering.{}", self.block)) };
                let mut e = Edit::new(&n, 30);
                e.color = LABEL;
                self.name0 = n;
                self.name = Some(e);
            }
            if let Some(e) = &self.name {
                g.text(cv, &e.text(), l + 8.0, t + 6.0, LABEL, true);
                if self.naming {
                    e.draw_cursor(g, cv, l + 8.0, t + 6.0, LABEL);
                }
            }
            let own = g.tr("container.inventory");
            g.text(cv, &own, l + 8.0, t + h - 91.0, LABEL, true);
            return;
        }
        if matches!(self.mb, Mb::Sorter | Mb::FluidSorter) {
            return self.draw_sorter(g, cv, l, t, bg);
        }
        // ToolboxScreen.drawBackgroundTexture：底图从上面 17 起画（盖子）；标题 = 起的名字，不然物品名（放下的方块用的键原版就没有翻译）
        if self.mb == Mb::Toolbox {
            cv.blit_sub(bg, l, t - 17.0, w, h + 17.0, 0.0, 0.0, w, h + 17.0, WHITE);
            let title = if self.title != 0 {
                sim::item::title_text(self.title).to_string()
            } else if self.pos == sim::tech::toolbox::HAND {
                sim::item::Stack::named("toolbox", 1).map_or_else(String::new, |s| g.item_name(s.id))
            } else {
                g.tr("item.immersiveengineering.toolbox.name")
            };
            g.text(cv, &title, l + 8.0, t + 6.0, LABEL, true);
            let own = g.tr("container.inventory");
            g.text(cv, &own, l + 8.0, t + h - 91.0, LABEL, true);
            return;
        }
        if self.mb == Mb::Batcher {
            return self.draw_batcher(g, cv, l, t, bg);
        }
        if self.mb == Mb::LogicUnit {
            // LogicUnitScreen.renderLabels：格子上写 1..10（灰）
            cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
            for i in 0..10 {
                let s = (i + 1).to_string();
                let hw = (g.text_width(&s) / 2.0).floor();
                g.text(cv, &s, l + 52.0 + (i % 5 * 18) as f32 - hw, t + 23.0 + (i / 5 * 18) as f32, 0xFF80_8080, true);
            }
            return;
        }
        if self.mb == Mb::CircuitTable {
            cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
            let mouse = self.mouse;
            if let Some(c) = &mut self.circuit {
                c.draw(g, cv, l, t, mouse);
            }
            return;
        }
        // BlastFurnaceScreen.drawBackgroundTexture：底图只画 176 宽
        let bw = if self.mb == Mb::AdvBlastFurnace { w.min(176.0) } else { w };
        cv.blit_sub(bg, l, t, bw, h, 0.0, 0.0, bw, h, WHITE);
        // drawContainerBackgroundPre
        match self.mb {
            Mb::CokeOven => {
                let (max, now) = (self.v[0], self.v[1]);
                if max > 0 && now > 0 {
                    let fh = (12.0 * (now as f32 / max as f32)).floor();
                    if let Some(f) = g.tex("ie/gui/sprites/coke_oven/flame") {
                        cv.blit_sub(f, l + 59.0, t + 37.0 + 12.0 - fh, 9.0, fh, 0.0, 12.0 - fh, 9.0, fh, WHITE);
                    }
                }
            }
            Mb::AdvBlastFurnace => {
                cv.blit_sub(bg, l + 140.0, t + 11.0, 70.0, 46.0, 176.0, 32.0, 70.0, 46.0, WHITE);
                for (i, y) in [27.0, 39.0].into_iter().enumerate() {
                    if self.heaters[i] {
                        cv.blit_sub(bg, l + 182.0, t + y, 10.0, 10.0, 200.0, 22.0, 10.0, 10.0, WHITE);
                    }
                }
                self.flame_and_arrow(g, cv, l, t, 76.0);
            }
            Mb::BlastFurnace => self.flame_and_arrow(g, cv, l, t, 76.0),
            Mb::Cloche => {
                // drawContainerBackgroundPre：长到哪了
                if let Some(&(_, p)) = self.progress.first()
                    && p > 0.0
                    && let Some(r) = g.tex("ie/gui/sprites/cloche/progress")
                {
                    let w = (p * 12.0).max(1.0) as i32 as f32;
                    cv.blit_sub(r, l + 101.0, t + 36.0, w, 12.0, 0.0, 0.0, w, 12.0, WHITE);
                }
                // FertilizerInfoArea.draw
                let stored = (47.0 * (self.v[1] as f32 / sim::tech::cloche::FERTILIZER as f32)) as i32 as f32;
                cv.gradient(l + 30.0, t + 22.0 + 47.0 - stored, l + 37.0, t + 69.0, 0xFF95_EE00, 0xFF8A_5A00);
            }
            Mb::AlloySmelter => self.flame_and_arrow(g, cv, l, t, 84.0),
            Mb::Mixer => {
                if let Some(pr) = g.tex("ie/gui/sprites/mixer/progress") {
                    for &(slot, f) in &self.progress {
                        let h = (f * 16.0).max(1.0) as i32 as f32;
                        cv.blit_sub(pr, l + 24.0 + (slot % 2) as f32 * 21.0, t + 7.0 + (slot / 2) as f32 * 18.0 + 16.0 - h, 2.0, h, 0.0, 16.0 - h, 2.0, h, WHITE);
                    }
                }
                // MultitankArea：从下往上，最后一种在最底下
                let (x, y, aw, ah) = (76.0, 11.0, 58.0, 47.0);
                let (mut sum, mut last) = (0, 0.0);
                for tk in self.tanks.iter().rev().filter(|k| !k.is_empty()) {
                    sum += tk.amount;
                    let ny = (ah * (sum as f32 / sim::tech::mixer::CAP as f32)) as i32 as f32;
                    draw_fluid(g, cv, tk.fluid, l + x, t + y + ah - ny, aw, ny - last);
                    last = ny;
                }
                // GuiButtonBoolean：false = output_bottom，true = output_all
                let b = if self.v[1] != 0 { "ie/gui/sprites/mixer/output_all" } else { "ie/gui/sprites/mixer/output_bottom" };
                if let Some(r) = g.tex(b) {
                    cv.blit_sub(r, l + 106.0, t + 61.0, 30.0, 16.0, 0.0, 0.0, 30.0, 16.0, WHITE);
                }
            }
            Mb::ArcFurnace => {
                // drawContainerBackgroundPre：每条加工在原料格右边一根进度条
                if let Some(pr) = g.tex("ie/gui/sprites/arc_furnace/progress") {
                    for &(slot, f) in &self.progress {
                        let h = (f * 16.0).max(1.0) as i32 as f32;
                        cv.blit_sub(pr, l + 27.0 + (slot % 3) as f32 * 21.0, t + 34.0 + (slot / 3) as f32 * 18.0 + 16.0 - h, 2.0, h, 0.0, 16.0 - h, 2.0, h, WHITE);
                    }
                }
                let b = if self.hover_btn { "ie/gui/sprites/arc_furnace/distribute_hover" } else { "ie/gui/sprites/arc_furnace/distribute" };
                if let Some(r) = g.tex(b) {
                    cv.blit_sub(r, l + 10.0, t + 10.0, 16.0, 16.0, 0.0, 0.0, 16.0, 16.0, WHITE);
                }
            }
            Mb::Workbench => {
                // ModWorkbenchScreen.drawContainerBackgroundPre：自己的格子（别页的产物格不画）画个半透明的槽
                for (r, x, y) in self.layout().2 {
                    if x < 0.0 || !matches!(r, SlotRef::Box(_)) {
                        continue;
                    }
                    let (x, y) = (l + x, t + y);
                    let (dark, main, light) = (0x7722_2222, 0x7744_4444, 0x7799_9999);
                    cv.fill(x, y - 1.0, x + 16.0, y, dark);
                    cv.fill(x - 1.0, y - 1.0, x, y + 16.0, dark);
                    cv.fill(x, y, x + 16.0, y + 16.0, main);
                    cv.fill(x, y + 16.0, x + 17.0, y + 17.0, light);
                    cv.fill(x + 16.0, y, x + 17.0, y + 16.0, light);
                }
                // BlueprintOutputArea.draw：这一页的产物格空着就画配方的东西，蒙一层
                for (i, &r) in self.bp.iter().enumerate() {
                    if i / 9 != self.page || self.bp_has[i] {
                        continue;
                    }
                    let (x, y) = (l + 118.0 + (i % 3 * 18) as f32, t + 21.0 + (i % 9 / 3 * 18) as f32);
                    // GuiGraphics.renderItem：不画数量
                    g.item(cv, Stack { count: 1, ..wb::BLUEPRINT[r].out }, x, y, 0.0);
                    cv.fill(x, y, x + 16.0, y + 16.0, 0xBB33_3333);
                }
                // 配方多于 9 个才有翻页按钮（GuiButtonIE，悬停同一张图）
                if self.bp.len() > 9 {
                    for (x, s) in [(118.0, "page_left"), (154.0, "page_right")] {
                        if let Some(b) = g.tex(&format!("ie/gui/sprites/mod_workbench/{s}")) {
                            cv.blit_sub(b, l + x, t + 9.0, 18.0, 12.0, 0.0, 0.0, 18.0, 12.0, WHITE);
                        }
                    }
                }
            }
            Mb::RadioTower => self.draw_radio(g, cv, l, t, bg),
            Mb::ChunkLoader => {
                // RefreshInfoArea：纸剩多久（满 1200 刻）
                let stored = (16.0 * (self.v[1] as f32 / 1200.0)) as i32 as f32;
                cv.blit_sub(bg, l + 141.0, t + 94.0 + 16.0 - stored, 2.0, stored, 176.0, 75.0 + 16.0 - stored, 2.0, stored, WHITE);
                self.draw_near(g, cv, l, t);
            }
            Mb::AutoWorkbench => {
                // GuiButtonItem：选中的按下去，没选中的蒙一层
                for (i, [x, y]) in self.auto_buttons().into_iter().enumerate() {
                    let on = self.v[1] == i as i32 + 1;
                    if let Some(b) = g.tex(if on { "ie/gui/sprites/hud/square_in" } else { "ie/gui/sprites/hud/square_out" }) {
                        cv.blit_sub(b, l + x, t + y, 18.0, 18.0, 0.0, 0.0, 18.0, 18.0, WHITE);
                    }
                    let o = wb::BLUEPRINT[self.bp[i]].out;
                    g.item(cv, Stack { count: 1, ..o }, l + x + 1.0, t + y + 1.0, 0.0);
                    if !on {
                        cv.fill(l + x + 1.0, t + y + 1.0, l + x + 17.0, t + y + 17.0, 0x7744_4444);
                    }
                }
            }
            Mb::Assembler => {
                // drawContainerBackgroundPre：产物格空着就画配方会合出的东西（灰色数量），再蒙一层（宽度照原版 27+i*74）
                for i in 0..3 {
                    let Some(o) = self.pattern_out[i].filter(|_| self.out_empty[i]) else { continue };
                    let (x, y) = (l + 27.0 + (i * 58) as f32, t + 64.0);
                    g.item(cv, Stack { count: 1, ..o }, x, y, 0.0);
                    let n = o.count.to_string();
                    let w = g.text_width(&n);
                    g.text(cv, &n, x + 17.0 - w, y + 9.0, GRAY, true);
                    cv.fill(x, y, l + 27.0 + (i * 74) as f32, y + 16.0, 0x7744_4444);
                }
                let r = if self.v[1] != 0 { "ie/gui/sprites/assembler/recursive" } else { "ie/gui/sprites/assembler/no_recursive" };
                if let Some(r) = g.tex(r) {
                    cv.blit_sub(r, l + 162.0, t + 69.0, 16.0, 16.0, 0.0, 0.0, 16.0, 16.0, WHITE);
                }
                for i in 0..3 {
                    let x = 11.0 + (i * 59) as f32;
                    let hov = inside([x, 67.0, 10.0, 10.0], self.mouse);
                    if let Some(c) = g.tex(if hov { "ie/gui/sprites/assembler/clear_hovered" } else { "ie/gui/sprites/assembler/clear" }) {
                        cv.blit_sub(c, l + x, t + 67.0, 10.0, 10.0, 0.0, 0.0, 10.0, 10.0, WHITE);
                    }
                }
            }
            _ => {}
        }
        // EnergyInfoArea.draw：从下往上的渐变条
        if let Some([x, y, ew, eh]) = self.energy_rect() {
            let cap = self.energy_cap().max(1);
            let stored = (eh * (self.energy as f32 / cap as f32)) as i32 as f32;
            cv.gradient(l + x, t + y + eh - stored, l + x + ew, t + y + eh, 0xFFB5_1500, 0xFF60_0B00);
        }
        // InfoArea.draw
        for a in self.areas() {
            let cap = self.mb.tanks()[a.tank];
            let [x, y, aw, ah] = a.rect;
            if let Some(tk) = self.tanks.get(a.tank).filter(|k| !k.is_empty()) {
                let fh = (ah * (tk.amount as f32 / cap as f32)).floor();
                draw_fluid(g, cv, tk.fluid, l + x, t + y + ah - fh, aw, fh);
            }
            if let Some(o) = g.tex(&format!("ie/gui/sprites/{}", a.overlay)) {
                let (xo, yo) = (((aw - a.ow) / 2.0).trunc(), ((ah - a.oh) / 2.0).trunc());
                cv.blit_sub(o, l + x + xo, t + y + yo, a.ow, a.oh, 0.0, 0.0, a.ow, a.oh, WHITE);
            }
        }
        // BlastFurnaceScreen.Advanced.renderLabels：只写预热器，不写标题
        if self.mb == Mb::AdvBlastFurnace {
            const C: u32 = 0xFFAE_AEAE;
            let s = g.tr("gui.immersiveengineering.blast_furnace.preheaters");
            let hw = (g.text_width(&s) / 2.0).floor();
            g.text(cv, &s, l + 175.0 - hw, t + 18.0, C, true);
            let s = g.tr("gui.immersiveengineering.left");
            g.text(cv, &s, l + 154.0, t + 28.0, C, true);
            let s = g.tr("gui.immersiveengineering.right");
            g.text(cv, &s, l + 154.0, t + 40.0, C, true);
            return;
        }
        // RadioTowerScreen.renderLabels：只写“存的频率”
        if self.mb == Mb::RadioTower {
            let s = g.tr("gui.immersiveengineering.config.radio_tower.saved_frequencies");
            g.text(cv, &s, l + 14.0, t + 61.0, 0xFF2D_1A00, false);
            return;
        }
        let title = g.tr(&format!("block.immersiveengineering.{}", self.name()));
        g.text(cv, &title, l + 8.0, t + 6.0, LABEL, true);
        let own = g.tr("container.inventory");
        g.text(cv, &own, l + 8.0, t + h - 91.0, LABEL, true);
    }

    /// SorterScreen / FluidSorterScreen：底图、流体过滤、各面的字、按钮、标题。
    fn draw_sorter(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, bg: crate::gui::atlas::Rect) {
        let (w, h, _, _) = self.layout();
        cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
        if self.mb == Mb::FluidSorter {
            for k in 0..48 {
                let Some(tk) = self.tanks.get(k).filter(|x| x.fluid != 0) else { continue };
                let [x, y] = sorter_slot(k / 8, k % 8);
                draw_fluid(g, cv, tk.fluid, l + x, t + y, 16.0, 16.0);
            }
        }
        // Direction.from3DDataValue：下 上 北 南 西 东，取第一个字
        for (side, d) in ["down", "up", "north", "south", "west", "east"].into_iter().enumerate() {
            let s: String = g.tr(&format!("desc.immersiveengineering.info.blockSide.{d}")).chars().take(1).collect();
            let x = l + (30 + side / 2 * 58) as f32 - (g.text_width(&s) / 2.0).floor();
            g.text(cv, &s, x, t + (44 + side % 2 * 76) as f32, 0xAACC_CCCC, true);
        }
        // GuiButtonBoolean：开 = components/damage/tags，关 = no_*
        for side in 0..6 {
            let cfg = self.v[side];
            let list: Vec<([f32; 4], &str, bool)> = if self.mb == Mb::Sorter {
                (0..3).map(|b| (sorter_button(side, b), ["tags", "damage", "components"][b], cfg & FILTER_BITS[b].1 != 0)).collect()
            } else {
                vec![(fsorter_button(side), "components", cfg != 0)]
            };
            for (r, name, on) in list {
                let tex = if on { format!("ie/gui/sprites/sorter/{name}") } else { format!("ie/gui/sprites/sorter/no_{name}") };
                if let Some(b) = g.tex(&tex) {
                    cv.blit_sub(b, l + r[0], t + r[1], 18.0, 18.0, 0.0, 0.0, 18.0, 18.0, WHITE);
                }
            }
        }
        let title = g.tr(&format!("block.immersiveengineering.{}", self.name()));
        g.text(cv, &title, l + 8.0, t + 6.0, LABEL, true);
        let own = g.tr("container.inventory");
        g.text(cv, &own, l + 8.0, t + h - 91.0, LABEL, true);
    }

    /// ItemBatcherScreen：底图、模式按钮、9 个颜色按钮、三行字（没有“物品栏”）。
    fn draw_batcher(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, bg: crate::gui::atlas::Rect) {
        let (w, h, _, _) = self.layout();
        cv.blit_sub(bg, l, t, w, h, 0.0, 0.0, w, h, WHITE);
        let m = if self.v[0] != 0 { "mode_single" } else { "mode_all" };
        if let Some(b) = g.tex(&format!("ie/gui/sprites/item_batcher/{m}")) {
            cv.blit_sub(b, l + 7.0, t + 92.0, 18.0, 18.0, 0.0, 0.0, 18.0, 18.0, WHITE);
        }
        // GuiButtonDyeColor：勾选框底 + 中间 4×4 的颜色
        let cb = g.tex("ie/gui/sprites/hud/checkbox");
        for i in 0..9 {
            let (x, y) = (l + 12.0 + (i * 18) as f32, t + 77.0);
            if let Some(b) = cb {
                cv.blit_sub(b, x, y, 8.0, 8.0, 0.0, 0.0, 8.0, 8.0, WHITE);
            }
            let c = self.colors.get(i).copied().unwrap_or(0).clamp(0, 15) as usize;
            cv.fill(x + 2.0, y + 2.0, x + 6.0, y + 6.0, 0xFF00_0000 | DYE_RGB[c]);
        }
        let title = g.tr("block.immersiveengineering.item_batcher");
        g.text(cv, &title, l + 8.0, t + 6.0, LABEL, true);
        let s = g.tr("gui.immersiveengineering.config.item_batcher.filter");
        g.text(cv, &s, l + 8.0, t + 20.0, 0xFFE0_E0E0, false);
        let s = g.tr("gui.immersiveengineering.config.item_batcher.buffer");
        g.text(cv, &s, l + 8.0, t + 49.0, 0xFFE0_E0E0, false);
    }

    /// SorterScreen.renderTooltip：开了标签的那面，过滤格的提示换成可选的标签。
    pub fn slot_lines(&self, g: &Gui, k: usize, s: &Stack) -> Option<Vec<(String, u32)>> {
        if self.mb != Mb::Sorter || self.carrying || k >= 48 || self.v[k / 8] & sim::tech::sorter::TAGS == 0 {
            return None;
        }
        let mut v = vec![crate::gui::screen::stack_lines(g, s).swap_remove(0)];
        let tags = sim::tech::sorter::tags_for(s.id);
        if tags.is_empty() {
            v.push((g.tr("desc.immersiveengineering.info.filter.tag.none_available"), WHITE));
        } else {
            v.push((g.tr("desc.immersiveengineering.info.filter.tag.selected_scroll"), WHITE));
            let sel = self.tags.get(k).filter(|t| !t.is_empty());
            for tag in &tags {
                let on = sel == Some(tag);
                v.push((format!("{}{}", if on { " -> " } else { " > " }, tag_label(g, tag)), if on { GRAY } else { 0xFF55_5555 }));
            }
        }
        Some(v)
    }

    /// ShelfScreen.drawBackgroundTexture + renderLabels。
    fn draw_shelf(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, bg: crate::gui::atlas::Rect) {
        let off = if self.backside { 4 } else { 0 };
        for i in 0..4 {
            let Some(c) = self.crates[off + i] else { continue };
            let Some((_, voff, color)) = sim::tech::crates::variant(c.name()) else { continue };
            let (x, y) = ((i % 2 * 176) as f32, (i / 2 * 69) as f32);
            let tint = if color == -1 { WHITE } else { 0xFF00_0000 | color as u32 };
            cv.blit_sub(bg, l + x, t + y, 176.0, 69.0, 0.0, (94 + voff) as f32, 176.0, 69.0, tint);
        }
        cv.blit_sub(bg, l + 88.0, t + 138.0, 176.0, 94.0, 0.0, 0.0, 176.0, 94.0, WHITE);
        // 换面按钮（GuiButtonIE，悬停同一张图）
        if let Some(b) = g.tex("ie/gui/sprites/shelf/swap") {
            cv.blit_sub(b, l + 88.0 + 176.0 + 2.0, t + 138.0, 16.0, 16.0, 0.0, 0.0, 16.0, 16.0, WHITE);
        }
        for i in 0..4 {
            let Some(c) = self.crates[off + i] else { continue };
            let (x, y) = ((i % 2 * 176) as f32, (i / 2 * 69) as f32);
            let n = crate::gui::screen::stack_lines(g, &c).swap_remove(0).0;
            g.text(cv, &n, l + x + 8.0, t + y + 3.0, LABEL, false);
        }
        let own = g.tr("container.inventory");
        g.text(cv, &own, l + 88.0 + 8.0, t + 138.0 + 3.0, LABEL, false);
    }

    /// 电路台：鼠标停在寄存器按钮上打字换寄存器（CircuitTableScreen.charTyped）。
    pub fn circuit_char(&mut self, g: &Gui, ch: char, out: &mut Vec<super::Do>) -> bool {
        let (mouse, pos) = (self.mouse, self.pos);
        self.circuit.as_mut().is_some_and(|c| !c.naming && c.char_typed(g, mouse, ch, pos, out))
    }

    /// 电路台名字框改了就发（EditBox 的 responder）。
    pub fn circuit_flush(&mut self, out: &mut Vec<super::Do>) {
        let pos = self.pos;
        if let Some(c) = &mut self.circuit {
            c.flush(pos, out);
        }
    }

    /// 木箱名字框在打字。
    pub fn field(&mut self) -> Option<&mut Edit> {
        if let Some(c) = &mut self.circuit {
            return if c.naming { Some(&mut c.name) } else { None };
        }
        if self.naming { self.name.as_mut() } else { None }
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        if let Some(c) = &self.circuit {
            return c.naming.then_some([172.0, 10.0, 54.0, 12.0]);
        }
        self.naming.then_some([8.0, 6.0, 162.0, 12.0])
    }

    /// 关界面时：名字改过了就给新名字（CrateMenu.receiveMessageFromScreen）。
    pub fn new_name(&self) -> Option<String> {
        let e = self.name.as_ref()?;
        (e.text() != self.name0).then(|| e.text())
    }

    /// 标题用的方块名。
    fn name(&self) -> &'static str {
        match self.mb {
            Mb::CokeOven => "coke_oven",
            Mb::BlastFurnace => "blast_furnace",
            Mb::AdvBlastFurnace => "advanced_blast_furnace",
            Mb::AlloySmelter => "alloy_smelter",
            Mb::Squeezer => "squeezer",
            Mb::Fermenter => "fermenter",
            Mb::Refinery => "refinery",
            Mb::Mixer => "mixer",
            Mb::ArcFurnace => "arc_furnace",
            Mb::Assembler => "assembler",
            Mb::Workbench => "workbench",
            Mb::AutoWorkbench => "auto_workbench",
            Mb::ChunkLoader => "chunk_loader",
            Mb::RadioTower => "radio_tower",
            Mb::Sorter => "sorter",
            Mb::FluidSorter => "fluid_sorter",
            Mb::Batcher => "item_batcher",
            Mb::LogicUnit => "logic_unit",
            Mb::CircuitTable => "circuit_table",
            Mb::Cloche => "cloche",
            Mb::Toolbox => "toolbox",
            Mb::CraftTable => "craftingtable",
            _ => unreachable!(),
        }
    }

    /// FrequencySlider.mouseToValue。
    fn slider_value(x: f32) -> i32 {
        let rel = (x - SLIDER[0] - 12.0) / (SLIDER[2] - 24.0);
        ((FREQ.0 as f32 + rel * (FREQ.1 - FREQ.0) as f32).round() as i32).clamp(FREQ.0, FREQ.1)
    }

    fn save_button(i: usize) -> [f32; 4] {
        [12.0 + (i % 8 * 20) as f32, 78.0 + (i / 8 * 22) as f32, 17.0, 17.0]
    }

    /// RadioTowerScreen：范围、别的塔的点、频率条、16 个存频率的按钮。
    fn draw_radio(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, bg: crate::gui::atlas::Rect) {
        let range = self.v[2].max(0) * 16;
        let s = g.fill("gui.immersiveengineering.config.radio_tower.range_m", &[&thousands(range)]);
        let w = g.text_width(&s);
        g.text(cv, &s, l + 202.0 - (w / 2.0).floor(), t + 130.0, WHITE, true);
        // 原版拿的是 x 和 y（不是 z），照抄
        let (cx, cy) = (l + 202.0, t + 96.0);
        for p in &self.radio_near {
            let (xx, yy) = (cx + (p.x * 25.0).ceil() as f32, cy + (p.y * 25.0).ceil() as f32);
            cv.fill(xx, yy, xx + 1.0, yy + 1.0, WHITE);
        }
        // FrequencySlider.renderWidget
        let [sx, sy, sw, sh] = SLIDER;
        let hov = inside(SLIDER, self.mouse) || self.dragging;
        cv.blit_sub(bg, l + sx, t + sy, sw, sh, 0.0, 150.0, sw, sh, WHITE);
        if hov {
            cv.blit_sub(bg, l + sx, t + sy, sw, 32.0, 0.0, 150.0 + sh, sw, 32.0, WHITE);
        }
        let inner = sx + 12.0;
        let off = |v: i32| (((v - FREQ.0) as f64 / (FREQ.1 - FREQ.0) as f64) * (sw - 24.0) as f64).round() as f32;
        cv.blit_sub(bg, l + inner + off(self.v[0]) - 1.0, t + sy + 19.0, 3.0, 6.0, if hov { 243.0 } else { 240.0 }, 0.0, 3.0, 6.0, WHITE);
        let mut step = FREQ.0;
        while step <= FREQ.1 {
            let o = off(step);
            let s = step.to_string();
            let w = g.text_width(&s);
            g.text(cv, &s, l + inner + o - (w / 2.0).floor(), t + sy + 4.0, WHITE, true);
            cv.fill(l + inner + o, t + sy + 13.0, l + inner + o + 1.0, t + sy + 17.0, WHITE);
            step += 64;
        }
        let s = g.fill("gui.immersiveengineering.config.radio_tower.khz", &[&self.v[0].to_string()]);
        let w = g.text_width(&s);
        g.text(cv, &s, l + sx + 100.0 - (w / 2.0).floor(), t + sy + 34.0, WHITE, true);
        // SaveButton：按钮底、再按染料颜色画一层
        for i in 0..16 {
            let [x, y, w, h] = Self::save_button(i);
            let hb = inside([x, y, w, h], self.mouse);
            if let Some(b) = g.tex(if hb { "ie/gui/sprites/radio_tower/save_hovered" } else { "ie/gui/sprites/radio_tower/save" }) {
                cv.blit_sub(b, l + x, t + y, w, h, 0.0, 0.0, w, h, WHITE);
            }
            if let Some(c) = g.tex("ie/gui/sprites/radio_tower/save_color") {
                cv.blit_sub(c, l + x, t + y, w, h, 0.0, 0.0, w, h, 0xFF00_0000 | DYE_RGB[i]);
            }
        }
    }

    /// 拖频率条（FrequencySlider.onDrag）。
    pub fn drag(&mut self, x: f32, _y: f32, out: &mut Vec<super::Do>) -> bool {
        if !self.dragging {
            return false;
        }
        let f = Self::slider_value(x);
        if f != self.v[0] {
            self.v[0] = f;
            out.push(super::Do::IeRadioFreq(self.pos, f));
        }
        true
    }

    /// GuiReactiveList（ChunkLoaderScreen：(6,52) 100×86，左右各空 6，字色 0x918E85 / 悬停 0xADA9A1，不带影子）。
    fn draw_near(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let (x, y, w, h) = (NEAR[0], NEAR[1], NEAR[2], NEAR[3]);
        let slider = self.near.len() > NEAR_PER_PAGE;
        if slider {
            let sx = l + x + w - 6.0;
            let sp = |g: &mut Gui, cv: &mut Canvas, n: &str, x: f32, y: f32, w: f32, h: f32| {
                if let Some(s) = g.tex(&format!("ie/gui/sprites/slider_vertical/{n}")) {
                    cv.blit_sub(s, x, y, w, h, 0.0, 0.0, w, h, WHITE);
                }
            };
            sp(g, cv, "top", sx, t + y, 6.0, 4.0);
            sp(g, cv, "bottom", sx, t + y + h - 4.0, 6.0, 4.0);
            let mut i = 0.0;
            while i < h - 8.0 {
                sp(g, cv, "center", sx, t + y + 4.0 + i, 6.0, 2.0);
                i += 2.0;
            }
            let max = (self.near.len() - NEAR_PER_PAGE) as f32;
            let size = (h - max * 9.0).max(6.0);
            let shift = (h - size) / max * self.near_off as f32;
            let by = (t + y + shift + 1.0).trunc();
            sp(g, cv, "button_top", sx + 1.0, by, 4.0, 2.0);
            sp(g, cv, "button_bottom", sx + 1.0, (t + y + shift + size - 4.0).trunc(), 4.0, 3.0);
            for k in 0..(size as i32 - 7).max(0) {
                sp(g, cv, "button_center", sx + 1.0, (t + y + shift + 3.0 + k as f32).trunc(), 4.0, 1.0);
            }
        }
        let sw = w - 12.0 - if slider { 6.0 } else { 0.0 };
        for i in 0..NEAR_PER_PAGE.min(self.near.len()) {
            let j = (self.near_off + i).min(self.near.len() - 1);
            let hov = self.hover_row == Some(i);
            let mut s = self.near_label(g, j);
            if g.text_width(&s) > sw {
                // 太长：鼠标停 20 刻以上就滚动
                if hov && self.hover_t > 20 {
                    let chars: Vec<char> = s.chars().collect();
                    let o = (self.hover_t / 10) as usize % chars.len();
                    s = chars[o..].iter().collect::<String>() + " " + &chars[..o].iter().collect::<String>();
                }
                while !s.is_empty() && g.text_width(&s) > sw {
                    s.pop();
                }
            }
            g.text(cv, &s, l + x + 6.0, t + y + 9.0 * i as f32, if hov { 0xFFAD_A9A1 } else { 0xFF91_8E85 }, false);
        }
    }

    /// NearbyBlockEntity.getDisplayString：“3x 方块名”。
    fn near_label(&self, g: &mut Gui, j: usize) -> String {
        let (name, ps) = &self.near[j];
        let n = world::blocks::reg().default_of(name).map(|id| Stack::new(id, 1)).map_or_else(|| name.to_string(), |s| crate::gui::screen::stack_lines(g, &s).swap_remove(0).0);
        format!("{}x {}", ps.len(), n)
    }

    /// AutoWorkbenchScreen.init：配方选择按钮的位置（3 个一行，多了往上挪）。
    fn auto_buttons(&self) -> Vec<[f32; 2]> {
        if self.mb != Mb::AutoWorkbench {
            return Vec::new();
        }
        let l = self.bp.len();
        let yy = if l > 6 { 59 - (l as i32 - 3) / 3 * 18 } else if l > 3 { 59 } else { 68 };
        (0..l).map(|i| [121.0 + (i % 3 * 18) as f32, (yy + (i / 3 * 18) as i32) as f32]).collect()
    }

    /// 点界面上的按钮（搅拌机的输出方式）。返回 true = 点到了。
    pub fn click(&mut self, x: f32, y: f32, shift: bool, out: &mut Vec<super::Do>) -> bool {
        if let Some(d) = &mut self.derrick {
            return d.click(x, y, out);
        }
        if let Some(c) = &mut self.circuit {
            return c.click(self.pos, x, y, self.carried, out);
        }
        // CrateScreen.mouseClicked：点名字框开始打字，点别处停
        if self.mb == Mb::Crate {
            let hit = inside([8.0, 6.0, 162.0, 12.0], [x, y]);
            if hit && !self.naming && let Some(e) = &mut self.name {
                e.focus();
            }
            let was = self.naming;
            self.naming = hit;
            if hit || was {
                return true;
            }
        }
        if self.mb == Mb::Batcher {
            if inside([7.0, 92.0, 18.0, 18.0], [x, y]) {
                out.push(super::Do::IeBatcherMode(self.pos, self.v[0] == 0));
                return true;
            }
            if let Some(i) = (0..9).find(|&i| inside([12.0 + (i * 18) as f32, 77.0, 8.0, 8.0], [x, y])) {
                let c = self.colors.get(i).copied().unwrap_or(0);
                out.push(super::Do::IeBatcherColor(self.pos, i, (c + 1) % 16));
                return true;
            }
        }
        if self.mb == Mb::Sorter
            && let Some((side, b)) = (0..18).map(|i| (i / 3, i % 3)).find(|&(s, b)| inside(sorter_button(s, b), [x, y]))
        {
            out.push(super::Do::IeSorterCfg(self.pos, side, self.v[side] ^ FILTER_BITS[b].1));
            return true;
        }
        if self.mb == Mb::FluidSorter {
            if let Some(side) = (0..6).find(|&s| inside(fsorter_button(s), [x, y])) {
                out.push(super::Do::IeSorterCfg(self.pos, side, (self.v[side] == 0) as i32));
                return true;
            }
            // FluidSorterScreen.mouseClicked：拿着装流体的东西点 = 设成那种，别的 = 清掉
            if let Some(k) = (0..48).find(|&k| { let [sx, sy] = sorter_slot(k / 8, k % 8); inside([sx, sy, 16.0, 16.0], [x, y]) }) {
                let f = self.carried.and_then(|c| fluid::bucket_fluid(c.id)).unwrap_or(0);
                out.push(super::Do::IeFluidFilter(self.pos, k / 8, k % 8, f));
                return true;
            }
        }
        if self.mb == Mb::Shelf && inside([88.0 + 176.0 + 2.0, 138.0, 16.0, 16.0], [x, y]) {
            self.backside = !self.backside;
            return true;
        }
        if self.mb == Mb::RadioTower {
            if inside(SLIDER, [x, y]) {
                self.dragging = true;
                let f = Self::slider_value(x);
                self.v[0] = f;
                out.push(super::Do::IeRadioFreq(self.pos, f));
                return true;
            }
            // SaveButton：Shift = 读出来，否则存进去
            if let Some(i) = (0..16).find(|&i| inside(Self::save_button(i), [x, y])) {
                out.push(if shift { super::Do::IeRadioFreq(self.pos, self.saved[i]) } else { super::Do::IeRadioSave(self.pos, i) });
                return true;
            }
        }
        // GuiReactiveList.mouseClicked → ChunkLoaderScreen：从水晶往这一组方块放振动粒子
        if self.mb == Mb::ChunkLoader && inside(NEAR, [x, y]) {
            let i = ((y - NEAR[1]) / 9.0) as usize;
            if i < NEAR_PER_PAGE.min(self.near.len()) {
                let j = self.near_off + i;
                out.push(super::Do::IeVibrate(self.crystal, self.near[j].1.clone()));
            }
            return true;
        }
        if let Some(i) = self.auto_buttons().into_iter().position(|[bx, by]| inside([bx, by, 18.0, 18.0], [x, y])) {
            out.push(super::Do::IeAutoWorkbench(self.pos, i));
            return true;
        }
        // ModWorkbenchContainer.clickMenuButton：1 往前翻、2 往后翻（只在这边记）
        if self.mb == Mb::Workbench && self.bp.len() > 9 {
            let pages = self.bp.len() / 9 + 1;
            if inside([118.0, 9.0, 18.0, 12.0], [x, y]) {
                self.page = (self.page + pages - 1) % pages;
                return true;
            }
            if inside([154.0, 9.0, 18.0, 12.0], [x, y]) {
                self.page = (self.page + 1) % pages;
                return true;
            }
        }
        if self.mb == Mb::Mixer && inside([106.0, 61.0, 30.0, 16.0], [x, y]) {
            out.push(super::Do::IeMixer(self.pos, self.v[1] == 0));
            return true;
        }
        if self.hover_btn && inside([10.0, 10.0, 16.0, 16.0], [x, y]) {
            out.push(super::Do::IeArcDistribute(self.pos));
            return true;
        }
        if self.mb == Mb::Assembler {
            if let Some(i) = (0..3).find(|&i| inside([11.0 + (i * 59) as f32, 67.0, 10.0, 10.0], [x, y])) {
                out.push(super::Do::IeAssembler(self.pos, i));
                return true;
            }
            if inside([162.0, 69.0, 16.0, 16.0], [x, y]) {
                out.push(super::Do::IeAssembler(self.pos, 3));
                return true;
            }
        }
        false
    }

    /// 电池容量（多方块看 Mb.energy；钟罩自己一个方块）。
    fn energy_cap(&self) -> i64 {
        if self.mb == Mb::Cloche { sim::tech::cloche::ENERGY } else { self.mb.energy().map_or(0, |e| e.1) }
    }

    /// EnergyInfoArea 的框（7×46）。
    fn energy_rect(&self) -> Option<[f32; 4]> {
        match self.mb {
            Mb::Squeezer | Mb::Fermenter | Mb::Mixer | Mb::Cloche => Some([158.0, 22.0, 7.0, 46.0]),
            Mb::Refinery => Some([157.0, 21.0, 7.0, 46.0]),
            Mb::ArcFurnace => Some([157.0, 22.0, 7.0, 46.0]),
            Mb::Assembler => Some([187.0, 13.0, 7.0, 46.0]),
            Mb::AutoWorkbench => Some([80.0, 36.0, 7.0, 46.0]),
            Mb::ChunkLoader => Some([157.0, 96.0, 7.0, 46.0]),
            Mb::RadioTower => Some([221.0, 10.0, 7.0, 46.0]),
            _ => None,
        }
    }

    /// BlastFurnaceScreen.drawFlameAndArrow（合金窑也用高炉的贴图）。
    fn flame_and_arrow(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, ax: f32) {
        let Some(tex) = g.tex("ie/gui/blast_furnace") else { return };
        let (process, max, burn, last) = (self.v[0], self.v[1], self.v[2], self.v[3]);
        if last > 0 {
            let h = (12.0 * (burn as f32 / last as f32)) as i32 as f32;
            cv.blit_sub(tex, l + 56.0, t + 37.0 + 12.0 - h, 9.0, h, 179.0, 13.0 - h, 9.0, h, WHITE);
        }
        if max > 0 {
            let w = (22.0 * (1.0 - process as f32 / max as f32)) as i32 as f32;
            cv.blit_sub(tex, l + ax, t + 35.0, w, 16.0, 177.0, 14.0, w, 16.0, WHITE);
        }
    }

    /// 鼠标在储罐上：液体名字、多少 / 容量（FluidInfoArea.fillTooltip）。返回 true = 画了。
    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) -> bool {
        if let Some(d) = &self.derrick {
            return d.tooltip(g, cv, l, t, (mx, my));
        }
        if let Some(r) = &self.refining {
            return r.tooltip(g, cv, l, t, (mx, my));
        }
        let at = [mx - l, my - t];
        if let Some(c) = &self.circuit {
            // gatherAdditionalTooltips：空格子是放什么的
            let empty = self.layout().2.iter().position(|(r, x, y)| matches!(r, SlotRef::Box(k) if *k < 4 && self.empty.get(*k).copied().unwrap_or(true)) && inside([*x, *y, 16.0, 16.0], at));
            return c.tooltip(g, cv, at, (mx, my), self.carried, empty);
        }
        // ToolboxScreen.gatherAdditionalTooltips：空格子是放什么的（严格在格子里）
        if self.mb == Mb::Toolbox
            && let Some(k) = self.layout().2.iter().find_map(|(r, x, y)| match r {
                SlotRef::Box(k) if self.empty.get(*k).copied().unwrap_or(true) && at[0] > *x && at[0] < x + 16.0 && at[1] > *y && at[1] < y + 16.0 => Some(*k),
                _ => None,
            })
        {
            let area = if k < 3 { "food" } else if k < 10 { "tool" } else if k < 16 { "wire" } else { "any" };
            let s = g.tr(&format!("desc.immersiveengineering.info.toolbox.{area}"));
            tooltip(g, cv, &[(s, GRAY)], mx, my, true);
            return true;
        }
        // RefineryScreen.gatherAdditionalTooltips：催化剂格空着
        if self.mb == Mb::Refinery && self.cat_empty && at[0] > 73.0 && at[0] < 89.0 && at[1] > 26.0 && at[1] < 42.0 {
            let s = g.tr("desc.immersiveengineering.info.refinery.slot.catalyst");
            tooltip(g, cv, &[(s, WHITE)], mx, my, true);
            return true;
        }
        // ItemBatcherScreen.gatherBatchmodeTooltip / gatherRedstoneTooltip
        if self.mb == Mb::Batcher {
            let mut v = Vec::new();
            if inside([7.0, 92.0, 18.0, 18.0], at) {
                v.push((g.tr("gui.immersiveengineering.config.item_batcher.batchmode"), WHITE));
                let m = if self.v[0] != 0 { "SINGLE" } else { "ALL" };
                v.push((g.tr(&format!("gui.immersiveengineering.config.item_batcher.batchmode.{m}")), GRAY));
            }
            if let Some(i) = (0..9).find(|&i| inside([12.0 + (i * 18) as f32, 77.0, 8.0, 8.0], at)) {
                let c = self.colors.get(i).copied().unwrap_or(0).clamp(0, 15) as usize;
                v.push((g.tr("gui.immersiveengineering.config.item_batcher.redstone_color"), WHITE));
                v.push((g.tr(&format!("color.minecraft.{}", DYES[c])), GRAY));
            }
            if !v.is_empty() {
                tooltip(g, cv, &v, mx, my, true);
                return true;
            }
        }
        // SorterScreen：按钮说明（<br> 分行，第一行白、后面灰）
        let bit = if self.mb == Mb::Sorter {
            (0..18).find(|&i| inside(sorter_button(i / 3, i % 3), at)).map(|i| format!("desc.immersiveengineering.info.filter.{}", FILTER_BITS[i % 3].0))
        } else if self.mb == Mb::FluidSorter {
            (0..6).find(|&s| inside(fsorter_button(s), at)).map(|_| "desc.immersiveengineering.info.filter.fluid_components".to_string())
        } else {
            None
        };
        if let Some(k) = bit {
            let s = g.tr(&k);
            let v: Vec<(String, u32)> = s.split("<br>").enumerate().map(|(i, x)| (x.to_string(), if i == 0 { WHITE } else { GRAY })).collect();
            tooltip(g, cv, &v, mx, my, true);
            return true;
        }
        // FluidSorterScreen.gatherAdditionalTooltips：过滤格上的流体名
        if self.mb == Mb::FluidSorter
            && let Some(k) = (0..48).find(|&k| { let [x, y] = sorter_slot(k / 8, k % 8); inside([x, y, 16.0, 16.0], at) })
            && let Some(tk) = self.tanks.get(k).filter(|x| x.fluid != 0)
        {
            let s = fluid_title(g, tk.fluid);
            tooltip(g, cv, &[(s, WHITE)], mx, my, true);
            return true;
        }
        if self.mb == Mb::Shelf && !self.carrying && inside([88.0 + 176.0 + 2.0, 138.0, 16.0, 16.0], at) {
            let s = g.tr("gui.immersiveengineering.config.shelf.swap");
            tooltip(g, cv, &[(s, WHITE)], mx, my, true);
            return true;
        }
        if self.mb == Mb::RadioTower {
            let mut v = Vec::new();
            if inside([78.0, 40.0, 64.0, 16.0], at) {
                v.push((g.tr("gui.immersiveengineering.config.radio_tower.frequency"), WHITE));
            }
            if inside([175.0, 126.0, 55.0, 16.0], at) {
                v.push((g.tr("gui.immersiveengineering.config.radio_tower.range"), WHITE));
            }
            if let Some(i) = (0..16).find(|&i| inside(Self::save_button(i), at)) {
                v.push((g.tr(&format!("color.minecraft.{}", DYES[i])), WHITE));
                v.push((g.fill("gui.immersiveengineering.config.radio_tower.khz", &[&self.saved[i].to_string()]), GRAY));
                v.push((g.tr("gui.immersiveengineering.config.radio_tower.save"), 0xFF55_5555));
                v.push((g.tr("gui.immersiveengineering.config.radio_tower.load"), 0xFF55_5555));
            }
            if !v.is_empty() {
                tooltip(g, cv, &v, mx, my, true);
                return true;
            }
        }
        // ChunkLoaderScreen.gatherAdditionalTooltips：纸格空着
        if self.mb == Mb::ChunkLoader && self.cat_empty && at[0] > 124.0 && at[0] < 140.0 && at[1] > 94.0 && at[1] < 110.0 {
            if let Some(p) = sim::item::Stack::named("paper", 1) {
                let s = crate::gui::screen::stack_lines(g, &p).swap_remove(0).0;
                tooltip(g, cv, &[(s, WHITE)], mx, my, true);
            }
            return true;
        }
        if self.hover_btn && inside([10.0, 10.0, 16.0, 16.0], at) {
            let s = g.tr("gui.immersiveengineering.config.arcfurnace.distribute");
            tooltip(g, cv, &[(s, WHITE)], mx, my, true);
            return true;
        }
        // BlueprintOutputArea.fillTooltipOverArea：空着的产物格 = 做什么（稀有度颜色）+ 要什么（灰色，同样的合起来）
        if self.mb == Mb::Workbench
            && let Some(i) = (0..self.bp.len()).find(|&i| i / 9 == self.page && !self.bp_has[i] && inside([118.0 + (i % 3 * 18) as f32, 21.0 + (i % 9 / 3 * 18) as f32, 16.0, 16.0], at))
        {
            let r = &wb::BLUEPRINT[self.bp[i]];
            let mut v = vec![crate::gui::screen::stack_lines(g, &r.out).swap_remove(0)];
            let tick = (START.get_or_init(Instant::now).elapsed().as_millis() / 50) as usize;
            let mut seen: Vec<(BlockId, u32)> = Vec::new();
            for ing in &r.inputs {
                // getRandomizedExampleStack：每 20 刻换一样
                let Some(&id) = ing.items.get(tick / 20 % ing.items.len().max(1)) else { continue };
                match seen.iter_mut().find(|s| s.0 == id) {
                    Some(s) => s.1 += ing.count as u32,
                    None => seen.push((id, ing.count as u32)),
                }
            }
            for (id, n) in seen {
                v.push((format!("{n}x {}", g.item_name(id)), GRAY));
            }
            tooltip(g, cv, &v, mx, my, true);
            return true;
        }
        if self.mb == Mb::Assembler {
            let k = if self.v[1] != 0 { "recursiveIngredients" } else { "nonRecursiveIngredients" };
            let mut v = Vec::new();
            if inside([162.0, 69.0, 16.0, 16.0], at) {
                v.push((g.tr(&format!("gui.immersiveengineering.config.assembler.{k}")), WHITE));
            }
            for i in 0..3 {
                let off = (58 * i) as f32;
                if inside([11.0 + off, 67.0, 10.0, 10.0], at) {
                    v.push((g.tr("gui.immersiveengineering.config.assembler.clearRecipe"), WHITE));
                }
                if inside([27.0 + off, 64.0, 16.0, 16.0], at)
                    && self.out_empty[i]
                    && let Some(o) = self.pattern_out[i]
                {
                    v.extend(crate::gui::screen::stack_lines(g, &o));
                }
            }
            if !v.is_empty() {
                tooltip(g, cv, &v, mx, my, true);
                return true;
            }
        }
        if self.mb == Mb::Mixer {
            if inside([106.0, 61.0, 30.0, 16.0], at) {
                let s = g.tr(if self.v[1] != 0 { "gui.immersiveengineering.config.mixer.outputAll" } else { "gui.immersiveengineering.config.mixer.outputSingle" });
                tooltip(g, cv, &[(s, WHITE)], mx, my, true);
                return true;
            }
            // MultitankArea.fillTooltipOverArea：鼠标那一层
            let (x, y, aw, ah) = (76.0, 11.0, 58.0, 47.0);
            if inside([x, y, aw, ah], at) {
                let rel = (y + ah - at[1]) as i32;
                let mut v = Vec::new();
                if self.tanks.iter().all(|k| k.is_empty()) {
                    v.push((g.tr("gui.immersiveengineering.empty"), WHITE));
                } else {
                    let (mut sum, mut last) = (0, 0);
                    for tk in self.tanks.iter().rev().filter(|k| !k.is_empty()) {
                        sum += tk.amount;
                        let ny = (ah * (sum as f32 / sim::tech::mixer::CAP as f32)) as i32;
                        if rel >= last && rel < ny {
                            v.push((fluid_title(g, tk.fluid), WHITE));
                            v.push((format!("{}/{}mB", tk.amount, sim::tech::mixer::CAP), GRAY));
                        }
                        last = ny;
                    }
                }
                if !v.is_empty() {
                    tooltip(g, cv, &v, mx, my, true);
                    return true;
                }
            }
        }
        // FertilizerInfoArea.fillTooltipOverArea
        if self.mb == Mb::Cloche && inside([30.0, 22.0, 7.0, 47.0], at) {
            let a = format!("{:.2}", self.v[1] as f32 / sim::tech::cloche::FERTILIZER as f32);
            let m = format!("{:.2}", sim::tech::cloche::fert_mod(&self.v));
            let v = vec![(g.tr("desc.immersiveengineering.info.fertFill").replace("%1$s", &a), WHITE), (g.tr("desc.immersiveengineering.info.fertMod").replace("%1$s", &m), WHITE)];
            tooltip(g, cv, &v, mx, my, true);
            return true;
        }
        if self.energy_rect().is_some_and(|r| inside(r, at)) {
            let cap = self.energy_cap();
            tooltip(g, cv, &[(format!("{}/{} IF", self.energy, cap), WHITE)], mx, my, true);
            return true;
        }
        let Some(a) = self.areas().into_iter().find(|a| inside(a.rect, at)) else { return false };
        let cap = self.mb.tanks()[a.tank];
        let tk = self.tanks.get(a.tank).copied().unwrap_or_default();
        let mut v = Vec::new();
        if tk.is_empty() {
            v.push((g.tr("gui.immersiveengineering.empty"), WHITE));
        } else {
            v.push((fluid_title(g, tk.fluid), WHITE));
        }
        v.push((format!("{}/{}mB", tk.amount, cap), GRAY));
        tooltip(g, cv, &v, mx, my, true);
        true
    }
}

static START: OnceLock<Instant> = OnceLock::new();

/// 能装液体的物品（有 FluidHandler.ITEM 的）：桶。
fn container(id: BlockId) -> bool {
    sim::item::name(id) == "bucket" || fluid::bucket_fluid(id).is_some()
}

/// 液体的名字（FluidType.getDescriptionId）。
pub fn fluid_title(g: &Gui, f: u16) -> String {
    let name = fluid::fluid_name(f);
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    if ns == "minecraft" { g.tr(&format!("block.minecraft.{path}")) } else { g.tr(&format!("fluid_type.{ns}.{path}")) }
}

/// 液体的静止贴图和染色（IClientFluidTypeExtensions.getStillTexture / getTintColor）。
pub(crate) fn fluid_tex(f: u16) -> (String, u32) {
    let name = fluid::fluid_name(f);
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    match ns {
        "minecraft" if path == "water" => ("block/water_still".into(), 0xFF3F_76E4),
        "minecraft" => (format!("block/{path}_still"), WHITE),
        "immersiveengineering" => (format!("ie/block/fluid/{path}_still"), WHITE),
        "immersivepetroleum" => (format!("ip/block/fluid/{path}_still"), WHITE),
        // MekanismFluids / GeneratorsFluids：都是 liquid/liquid 染色（ChemicalConstants 的颜色），蒸汽、重水另有贴图
        "mekanism" | "mekanismgenerators" => {
            let tint = match path {
                "steam" => return ("mek/liquid/steam".into(), WHITE),
                "heavy_water" => return ("block/water_still".into(), 0xFF0D_1455),
                "oxygen" => 0xFF6C_E2FF,
                "chlorine" => 0xFFCF_E800,
                "sulfur_dioxide" => 0xFFA9_9D90,
                "sulfur_trioxide" => 0xFFCE_6C6C,
                "sulfuric_acid" => 0xFF82_802B,
                "hydrogen_chloride" => 0xFFA8_F1E9,
                "ethene" => 0xFFEA_CCF9,
                "sodium" => 0xFFE9_FEF4,
                "superheated_sodium" => 0xFFD1_9469,
                "lithium" => 0xFFEB_A400,
                "hydrofluoric_acid" => 0xFFC6_C7BD,
                "uranium_oxide" => 0xFFE1_F573,
                "uranium_hexafluoride" => 0xFF80_9960,
                "brine" => 0xFFFE_EF9C,
                "nutritional_paste" => 0xFFEB_6CA3,
                "bioethanol" => 0xFFCE_EB3D,
                "deuterium" => 0xFFFF_3232,
                "fusion_fuel" => 0xFF7E_007D,
                "tritium" => 0xFF64_FF70,
                _ => WHITE,
            };
            ("mek/liquid/liquid".into(), tint)
        }
        _ => (String::new(), WHITE),
    }
}

/// 沉浸原油 FluidDisplay.drawFluid：从 `bottom` 往上铺 `pixel_h` 高（宽 = min(贴图宽, w)，u 只取到 u_max），
/// 整格从下往上，零头在最上面、取贴图下面那一截。
pub fn ip_fluid(g: &mut Gui, cv: &mut Canvas, f: u16, x: f32, bottom: f32, w: f32, pixel_h: i32, u_max: f32) {
    let (tex, c) = fluid_tex(f);
    let Some(r) = g.tex(&tex) else { return };
    if r.w == 0 || pixel_h <= 0 {
        return;
    }
    let s = r.w as f32;
    let frames = (r.h / r.w).max(1);
    let frame = (START.get_or_init(Instant::now).elapsed().as_millis() / 100) as u32 % frames;
    let v0 = (frame * r.w) as f32;
    let (dw, sw) = (s.min(w), s * u_max);
    let n = pixel_h / r.w as i32;
    let left = (pixel_h % r.w as i32) as f32;
    for i in 0..n {
        cv.blit_sub(r, x, bottom - s - s * i as f32, dw, s, 0.0, v0, sw, s, c);
    }
    if left > 0.0 {
        cv.blit_sub(r, x, bottom - left - s * n as f32, dw, left, 0.0, v0 + s - left, sw, left, c);
    }
}

/// GuiHelper.drawRepeatedFluidSpriteGui：一格一格地铺，零头取贴图的上面一截。
pub fn draw_fluid(g: &mut Gui, cv: &mut Canvas, f: u16, x: f32, y: f32, w: f32, h: f32) {
    let (tex, c) = fluid_tex(f);
    let Some(r) = g.tex(&tex) else { return };
    if r.w == 0 || h <= 0.0 {
        return;
    }
    let s = r.w as f32;
    // 动画：竖着一条，每帧 2 刻
    let frames = (r.h / r.w).max(1);
    let frame = (START.get_or_init(Instant::now).elapsed().as_millis() / 100) as u32 % frames;
    let v0 = (frame * r.w) as f32;
    let (nw, nh) = ((w / s) as i32, (h / s) as i32);
    let (lw, lh) = (w % s, h % s);
    for i in 0..=nw {
        let cw = if i < nw { s } else { lw };
        if cw <= 0.0 {
            continue;
        }
        for j in 0..=nh {
            let ch = if j < nh { s } else { lh };
            if ch <= 0.0 {
                continue;
            }
            cv.blit_sub(r, x + i as f32 * s, y + j as f32 * s, cw, ch, 0.0, v0, cw, ch, c);
        }
    }
}
