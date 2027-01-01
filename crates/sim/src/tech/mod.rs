//! 科技模组（沉浸工程、沉浸原油、通用机械）的方块逻辑。
//!
//! 方块、物品、外观由 tools\科技导出\导出.py 写进 tech.bin；这里只管“做什么”。
//! 多方块（工程师锤成形、拆一块整台还原）在 multiblock.rs；电线和电网在 wire.rs、ie.rs；FE 能量接口在 fe.rs。

pub mod arcfurnace;
pub mod assembler;
pub mod autoworkbench;
pub mod barrel;
pub mod pipes;
pub mod sorter;
pub mod batcher;
pub mod lights;
pub mod balloon;
pub mod razor;
pub mod curtain;
pub mod magnet;
pub mod mek;
pub mod toolbox;
pub mod craftingtable;
pub mod feedthrough;
pub mod bpshelf;
pub mod mining;
pub mod cloche;
pub mod logic;
pub mod mif;
pub mod posts;
pub mod catwalk;
pub mod slope;
pub mod bottling;
pub mod chunkloader;
pub mod conveyor;
pub mod crates;
pub mod excavator;
pub mod mineral;
pub mod diesel;
pub mod fe;
pub mod fluid;
pub mod fluidcap;
pub mod ie;
pub mod lightning;
pub mod machine;
pub mod mixer;
pub mod multiblock;
pub mod power;
pub mod process;
pub mod radio;
pub mod recipe;
pub mod petroleum;
pub mod refinery;
pub mod refining;
pub mod ipsmall;
pub mod projector;
pub mod reservoir;
pub mod sawmill;
pub mod squeezer;
pub mod storage;
pub mod wire;
pub mod workbench;

use crate::shared::{Kind, Shared, Table};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;
use world::BlockId;
use world::blocks::reg;

/// 科技方块的方块实体里多出来的东西（原版各个 BlockEntity 的字段）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tech {
    /// 存的电（FE）。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub energy: i64,
    /// 各方块自己的整数字段（见各方块的说明）。
    #[serde(default, skip_serializing_if = "all_zero")]
    pub v: [i32; 8],
    /// 储罐（各方块自己定容量）。
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "fluid::placed")]
    pub tanks: Vec<fluid::Tank>,
    /// 多方块机器的加工队列（MultiblockProcessor）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub procs: Vec<process::Proc>,
    /// AveragingEnergyStorage：平均进、平均出、这一刻进、这一刻出。
    #[serde(default, skip_serializing_if = "all_zero4")]
    pub avg: [i32; 4],
    /// 放不进 v 的（无线电塔：存的 16 个频率、发的 16 路、收的 16 路）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ext: Vec<i32>,
    /// 字符串字段（分拣器各过滤格选的标签）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub names: Vec<String>,
    /// 最近几刻的读数（电流表 lastPackets）。不存档。
    #[serde(skip)]
    pub hist: Vec<f64>,
    /// 沉浸原油的润滑：润滑剂罐抹的油还剩几刻；这一刻有几处在给它上油（同步给客户端加快动画）。
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub lube: i32,
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub lubed: i32,
    /// 通用机械的方块（mek::Mek）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mek: Option<Box<mek::Mek>>,
}

fn is_zero(x: &i64) -> bool {
    *x == 0
}

fn is_zero32(x: &i32) -> bool {
    *x == 0
}

fn all_zero4(v: &[i32; 4]) -> bool {
    v.iter().all(|&x| x == 0)
}

fn all_zero(v: &[i32; 8]) -> bool {
    v.iter().all(|&x| x == 0)
}

impl Tech {
    /// 值得存档。
    pub fn worth(&self) -> bool {
        self.energy != 0 || self.mek.is_some() || !all_zero(&self.v) || self.tanks.iter().any(|t| t.amount > 0) || !self.procs.is_empty() || !self.ext.is_empty() || self.names.iter().any(|n| !n.is_empty())
    }
}

/// 电压等级。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Volt {
    Lv,
    Mv,
    Hv,
}

impl Volt {
    pub fn category(self) -> &'static str {
        match self {
            Volt::Lv => wire::LV,
            Volt::Mv => wire::MV,
            Volt::Hv => wire::HV,
        }
    }

    /// 这一级的电线（EnergyConnectorBlockEntity.getWireType）。
    pub fn wire(self) -> wire::Wire {
        match self {
            Volt::Lv => wire::Wire::Copper,
            Volt::Mv => wire::Wire::Electrum,
            Volt::Hv => wire::Wire::Steel,
        }
    }
}

/// 科技方块是哪一种（按方块名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tk {
    None,
    /// 接线器 / 中继器。
    Conn { volt: Volt, relay: bool },
    /// 结构接线器（只接绳子、钢缆）。
    Structural,
    /// 变压器（hv = 高压变压器）。
    Transformer { hv: bool },
    PostTransformer,
    /// 断路开关（rs = 红石控制的那种）。
    Breaker { rs: bool },
    /// 电流互感器（电流表）。
    Meter,
    /// 电容（creative = 创造电容）。
    Capacitor { volt: Volt, creative: bool },
    /// 红石线的接头：红石接线器、红石探针、捆绑接线器。
    Rs(Rs),
    /// 高炉预热器（三格高，电从顶上那格进，存在最下面那格）。
    Preheater,
    /// 工程师工作台（两格宽的桌子）。
    Desk,
    /// 木箱（reinforced = 加固木箱，防爆）。
    Crate { reinforced: bool },
    /// 岩芯钻（三格高，part 0 = 最下面那格，存东西）。
    SampleDrill,
    /// 摆在地上的岩芯样本（items[0] = 那份样本）。
    Coresample,
    /// 动能发电机（风车、水车转它）。
    Dynamo,
    /// 温差发电机。
    Thermo,
    /// 风车（v0 = 帆数）。
    Windmill,
    /// 水车（5×5 去掉四角，占位格存 offset）。
    Watermill,
    /// 外置加热器（给熔炉加热）。
    Heater,
    /// 充电站。
    Charger,
    /// 传送带。
    Conveyor(conveyor::Conv),
    /// 溜槽。
    Chute,
    /// 木桶 / 金属桶。
    Barrel { metal: bool },
    /// 液体管道。
    Pipe,
    /// 液体泵（两格高）。
    Pump,
    /// 管道阀门。
    Valve,
    /// 放液器。
    Placer,
    /// 流体分拣器。
    FluidSorter,
    /// 物品分拣器。
    Sorter,
    /// 计量分配器。
    Batcher,
    /// 旋转台。
    Turntable,
    /// 提灯、笼灯、电灯、探照灯、探照灯放的假光源。
    Lantern,
    Cagelamp,
    ELantern,
    Floodlight,
    FakeLight,
    /// 电路台（两格宽的桌子）。
    CircuitTable,
    /// 逻辑单元。
    LogicUnit,
    /// 机器接口。
    MachineInterface,
    /// 园艺玻璃罩（三格高，part 0 是主方块）。
    Cloche,
    /// 气球（接结构线）。
    Balloon,
    /// 刀片刺网（接低压线当用电器）。
    RazorWire,
    /// 条帘（有东西经过给红石）。
    StripCurtain,
    /// 电磁铁（吸掉落物）。
    Electromagnet,
    /// 工具箱（放下的）。
    Toolbox,
    /// 沉浸工程的工作台（合成格留着、18 格存东西）。
    CraftTable,
    /// 穿墙接线器（锤两个对着的接线器成形；中间那格画被穿过的方块）。
    Feedthrough,
    /// 蓝图架（9 格蓝图）。
    BpShelf,
    /// 沉浸原油：油井（基岩里那格）、井管、地震勘测仪（3 格高，上两格 slave）。
    Well,
    WellPipe,
    Seismic,
    /// 沉浸原油：便携式发电机（接一根低压 / 中压线当电源）、焚油烟囱、自动润滑器（两格高，上面那格 slave）。
    GasGen,
    Flare,
    AutoLube,
    /// 通用机械 + 发电机（mek::Kind）。
    Mek(mek::Kind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rs {
    Conn,
    Probe,
    Bundled,
    /// 红石状态单元（RedstoneStateCellBlockEntity）
    Cell,
    /// 红石计时器（RedstoneTimerBlockEntity）
    Timer,
    /// 警报器（SirenBlockEntity）
    Siren,
    /// 红石配线盘（RedstoneSwitchboardBlockEntity）：接头 0（右）= 输出那张网，1（左）= 输入那张网
    Board,
}

/// 方块名 → 种类。
pub fn tk_named(name: &str) -> Tk {
    match name {
        "connector_lv" => Tk::Conn { volt: Volt::Lv, relay: false },
        "connector_lv_relay" => Tk::Conn { volt: Volt::Lv, relay: true },
        "connector_mv" => Tk::Conn { volt: Volt::Mv, relay: false },
        "connector_mv_relay" => Tk::Conn { volt: Volt::Mv, relay: true },
        "connector_hv" => Tk::Conn { volt: Volt::Hv, relay: false },
        "connector_hv_relay" => Tk::Conn { volt: Volt::Hv, relay: true },
        "connector_structural" => Tk::Structural,
        "transformer" => Tk::Transformer { hv: false },
        "transformer_hv" => Tk::Transformer { hv: true },
        "post_transformer" => Tk::PostTransformer,
        "breaker_switch" => Tk::Breaker { rs: false },
        "redstone_breaker" => Tk::Breaker { rs: true },
        "current_transformer" => Tk::Meter,
        "capacitor_lv" => Tk::Capacitor { volt: Volt::Lv, creative: false },
        "capacitor_mv" => Tk::Capacitor { volt: Volt::Mv, creative: false },
        "capacitor_hv" => Tk::Capacitor { volt: Volt::Hv, creative: false },
        "capacitor_creative" => Tk::Capacitor { volt: Volt::Hv, creative: true },
        "connector_redstone" => Tk::Rs(Rs::Conn),
        "connector_probe" => Tk::Rs(Rs::Probe),
        "connector_bundled" => Tk::Rs(Rs::Bundled),
        "redstone_state_cell" => Tk::Rs(Rs::Cell),
        "redstone_timer" => Tk::Rs(Rs::Timer),
        "siren" => Tk::Rs(Rs::Siren),
        "redstone_switchboard" => Tk::Rs(Rs::Board),
        "circuit_table" => Tk::CircuitTable,
        "logic_unit" => Tk::LogicUnit,
        "machine_interface" => Tk::MachineInterface,
        "cloche" => Tk::Cloche,
        "balloon" => Tk::Balloon,
        "razor_wire" => Tk::RazorWire,
        "strip_curtain" => Tk::StripCurtain,
        "electromagnet" => Tk::Electromagnet,
        "toolbox_block" => Tk::Toolbox,
        "craftingtable" => Tk::CraftTable,
        "feedthrough" => Tk::Feedthrough,
        "blueprint_shelf" => Tk::BpShelf,
        "blastfurnace_preheater" => Tk::Preheater,
        "ie_workbench" => Tk::Desk,
        "crate" => Tk::Crate { reinforced: false },
        "reinforced_crate" => Tk::Crate { reinforced: true },
        "sample_drill" => Tk::SampleDrill,
        "coresample" => Tk::Coresample,
        "dynamo" => Tk::Dynamo,
        "thermoelectric_generator" => Tk::Thermo,
        "windmill" => Tk::Windmill,
        "watermill" => Tk::Watermill,
        "furnace_heater" => Tk::Heater,
        "charging_station" => Tk::Charger,
        "wooden_barrel" => Tk::Barrel { metal: false },
        "metal_barrel" => Tk::Barrel { metal: true },
        "fluid_pipe" => Tk::Pipe,
        "fluid_pump" => Tk::Pump,
        "pipe_valve" => Tk::Valve,
        "fluid_placer" => Tk::Placer,
        "fluid_sorter" => Tk::FluidSorter,
        "sorter" => Tk::Sorter,
        "item_batcher" => Tk::Batcher,
        "turntable" => Tk::Turntable,
        "ie_lantern" => Tk::Lantern,
        "cagelamp" => Tk::Cagelamp,
        "electric_lantern" => Tk::ELantern,
        "floodlight" => Tk::Floodlight,
        "fake_light" => Tk::FakeLight,
        "well" => Tk::Well,
        "well_pipe" => Tk::WellPipe,
        "seismic_survey" => Tk::Seismic,
        "gas_generator" => Tk::GasGen,
        "flarestack" => Tk::Flare,
        "auto_lubricator" => Tk::AutoLube,
        n if n.starts_with("chute_") => Tk::Chute,
        n => mek::kind_named(n).map(Tk::Mek).or_else(|| conveyor::conv_named(n).map(Tk::Conveyor)).unwrap_or(Tk::None),
    }
}

static TK: LazyLock<Vec<Tk>> = LazyLock::new(|| reg().blocks.iter().map(|b| tk_named(&b.name)).collect());

#[inline]
pub fn tk(id: BlockId) -> Tk {
    TK[reg().state(id).block as usize]
}

/// 能接电线（IImmersiveConnectable）。
pub fn connectable(id: BlockId) -> bool {
    matches!(tk(id), Tk::Conn { .. } | Tk::Structural | Tk::Transformer { .. } | Tk::PostTransformer | Tk::Breaker { .. } | Tk::Meter | Tk::Rs(_) | Tk::ELantern | Tk::Floodlight | Tk::Balloon | Tk::RazorWire | Tk::Feedthrough | Tk::GasGen)
}

/// 物品上带的科技数据（[`Stack::tech`](crate::item::Stack::tech)；存档存内容）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ItemData {
    /// 线圈拿着的那一头（WIRE_LINK）。
    Link(ie::Link),
    /// 电容带着的电和面设置（GENERIC_ENERGY + CAPACITOR_CONFIG）。
    Stored { energy: i64, sides: [u8; 6] },
    /// 工程师蓝图的类别（BLUEPRINT_TYPE）。
    Blueprint(String),
    /// 岩芯样本（CORESAMPLE）：取样的列、时间、各矿脉 (矿种, 已挖, 饱和度, 占比)。
    Coresample { x: i32, z: i32, time: u64, veins: Vec<(String, i32, f64, f64)> },
    /// 风车带着的帆（WINDMILL_BLADES）。
    Sails(i32),
    /// 传送带的盖板（CONVEYOR_COVER）：方块名。
    Cover(String),
    /// 桶里的流体（GENERIC_FLUID）。
    Fluid(fluid::Tank),
    /// 分拣器的过滤（BLOCK_ENTITY_DATA）：各面设置、48 格过滤物品名、选的标签、流体过滤。
    Sorter { cfg: [i32; 6], items: Vec<String>, names: Vec<String>, fluids: Vec<String> },
    /// 逻辑电路板（CIRCUIT_INSTRUCTION）。
    Circuit(logic::Instr),
    /// 逻辑单元带着的指令（CIRCUIT_INSTRUCTIONS）。
    Circuits(Vec<logic::Instr>),
    /// 气球放的时候往上挪几格（BALLOON_OFFSET，1..4；0 不带）。
    BalloonOffset(u8),
    /// 条帘的颜色（COLOR），0xRRGGBB；白的不带。
    Colour(u32),
    /// 沉浸原油的勘测结果（SURVEY_SCAN / RESERVOIR_INFO）。
    Survey(reservoir::Survey),
    /// 便携式发电机带着的燃料和电（TANK_DATA + POWER_DATA）。
    Gen { tank: fluid::Tank, energy: i64 },
    /// 投影仪的设置（PROJECTOR_SETTINGS）。
    Projector(projector::Settings),
    /// 通用机械的方块拆下来带着的（电、罐子、面配置、升级、格子）。
    Mek(Box<mek::storage::Carried>),
    /// 带电的物品里存的焦耳（能量板）。
    Joules(i64),
}

impl Kind for ItemData {
    fn table() -> &'static Table<Self> {
        static T: Table<ItemData> = Table::new();
        &T
    }

    fn same(&self, o: &Self) -> bool {
        self == o
    }

    fn feed(&self, h: &mut impl Hasher) {
        std::mem::discriminant(self).hash(h);
        match self {
            Self::Joules(j) => j.hash(h),
            Self::Stored { energy, sides } => (energy, sides).hash(h),
            Self::Mek(c) => {
                let m = &c.mek;
                (m.energy, &m.cfg, m.rs, m.powered, m.powered_last, m.delay, m.active).hash(h);
                // 浮点相等时散列也要相等，包括正负零。
                let scale = if m.scale == 0.0 { 0 } else { m.scale.to_bits() };
                (&m.n, m.received, scale, &m.transit).hash(h);
                c.tanks.len().hash(h);
                for t in &c.tanks {
                    (t.fluid, t.amount).hash(h);
                }
            }
            Self::Gen { tank, energy } => (tank.fluid, tank.amount, energy).hash(h),
            Self::Fluid(t) => (t.fluid, t.amount).hash(h),
            Self::Coresample { x, z, time, veins } => {
                (x, z, time).hash(h);
                let bits = |n: f64| if n == 0.0 { 0 } else { n.to_bits() };
                for (name, n, a, b) in veins {
                    (name, n, bits(*a), bits(*b)).hash(h);
                }
            }
            _ => serde_json::to_string(self).unwrap_or_default().replace("-0.0", "0.0").hash(h),
        }
    }
}

/// 共用的一份科技数据；默认是没有。
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub(crate) struct TechRef(Option<Shared<ItemData>>);

impl TechRef {
    pub const NONE: Self = Self(None);

    pub fn new(mut d: ItemData) -> Self {
        if let ItemData::Mek(c) = &mut d {
            // 这两样只对放着的机器有意义，不存档也不上网；留着的话，存了再读就叠不到一起
            c.mek.received = 0;
            c.mek.scale = 0.0;
        }
        Self(Some(Shared::new(d)))
    }

    pub fn get(&self) -> Option<&ItemData> {
        self.0.as_deref()
    }
}

impl std::fmt::Debug for TechRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

/// 这件物品带着 ItemData（线圈、电容）。
pub fn has_data(name: &str) -> bool {
    wire::Wire::of_coil(name).is_some() || name.starts_with("capacitor_") || name == "blueprint" || name == "coresample" || name == "windmill" || name.starts_with("conveyor_") || name == "wooden_barrel" || name == "metal_barrel" || name == "sorter" || name == "fluid_sorter" || name == "logic_circuit" || name == "logic_unit" || name == "balloon" || name == "strip_curtain" || name == "survey_result" || name == "gas_generator" || name == "auto_lubricator" || name == "oil_can" || name == "projector" || name == "energy_tablet" || mek::kind_named(name).is_some()
}

/// 存档、网络用：物品带的科技数据写成文字，没有的是空的。
pub fn data_text(s: &crate::item::Stack) -> String {
    s.tech().map_or_else(String::new, |d| serde_json::to_string(d).unwrap_or_default())
}

/// 反过来；读不懂是 None。多数物品没有科技数据，空的不去解析。
pub fn data_from_text(s: &str) -> Option<ItemData> {
    if s.is_empty() {
        return None;
    }
    serde_json::from_str(s).ok()
}

/// 有没有物品正拿着这份数据。测试用。
pub fn is_data_registered(d: &ItemData) -> bool {
    ItemData::table().any(|x| x == d)
}

/// [`data_from_text`] 读不读得懂。
pub fn data_readable(s: &str) -> bool {
    serde_json::from_str::<ItemData>(s).is_ok()
}

#[cfg(test)]
mod mek_hash_regression {
    use super::{ItemData, mek};
    use crate::shared::Kind;
    use std::collections::HashSet;
    use std::hash::{DefaultHasher, Hasher};

    fn carried(mek: mek::Mek) -> ItemData {
        ItemData::Mek(Box::new(mek::storage::Carried { mek, tanks: Vec::new() }))
    }

    fn feed_hash(data: &ItemData) -> u64 {
        let mut hasher = DefaultHasher::new();
        Kind::feed(data, &mut hasher);
        hasher.finish()
    }

    #[test]
    fn equal_energy_hashes_vary_with_machine_counters() {
        const CASES: usize = 256;
        let hashes: HashSet<_> = (0..CASES)
            .map(|n| feed_hash(&carried(mek::Mek { energy: 1000, n: vec![n as i64], ..Default::default() })))
            .collect();

        // 允许少量碰撞。漏掉机器计数时，这批样本只会得到一种散列。
        assert!(hashes.len() >= CASES * 3 / 4, "{CASES} 种计数只得到 {} 种散列", hashes.len());
    }

    #[test]
    fn equal_energy_hashes_vary_with_side_configuration() {
        const CASES: usize = 1 << 6;
        let hashes: HashSet<_> = (0..CASES)
            .map(|mask| {
                let sides = std::array::from_fn(|side| {
                    if mask & (1 << side) == 0 { mek::dt::INPUT } else { mek::dt::OUTPUT }
                });
                let mut machine = mek::Mek { energy: 1000, ..Default::default() };
                machine.cfg[mek::Trans::Item as usize] = Some(mek::Cfg { sides, eject: false });
                feed_hash(&carried(machine))
            })
            .collect();

        // 六个面的输入与输出各自变化，电量和机器计数保持相同。
        assert!(hashes.len() >= CASES * 3 / 4, "{CASES} 种面配置只得到 {} 种散列", hashes.len());
    }

    #[test]
    fn signed_zero_scale_preserves_equality_and_hash() {
        let positive = 0.0_f32;
        let negative = -0.0_f32;
        assert_ne!(positive.to_bits(), negative.to_bits());

        let positive = carried(mek::Mek { energy: 1000, scale: positive, ..Default::default() });
        let negative = carried(mek::Mek { energy: 1000, scale: negative, ..Default::default() });
        assert!(Kind::same(&positive, &negative), "正零和负零应视为相同的比例");
        assert_eq!(feed_hash(&positive), feed_hash(&negative));
    }
}
