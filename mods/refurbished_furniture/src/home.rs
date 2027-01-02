//! 家具里除了物品以外存的东西，和到处都用的小工具。

use modapi::building::sim::level::Event;
use modapi::building::sim::place::Edits;
use modapi::dir::*;
use modapi::{BlockCtx, BlockEntityData, BlockId, DVec3, Extra, IVec3, SavedStacks, Slot, Stack, Tag, reg};
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, to_value};
use std::sync::LazyLock;

use crate::table::{Row, TABLE};

pub const NS: &str = "refurbished_furniture:";

/// 是哪一类家具（右键、每刻、存什么都按它分）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[rustfmt::skip]
pub enum K {
    /// 不是家具，或者只是摆着看的。
    None,
    Chair, Stool, Sofa, Toilet, Tank, Drawer, Cupboard, Freezer, MailBox, PostBox, Dish, Jar, Trampoline, Fan, Light, Switch, Doorbell, Mat,
    Generator, Workbench, Stove, Microwave, Toaster, Pan, Grill, Board, Recycle, Tv, Computer,
}

/// 类 → 哪一类，先写的先认。
#[rustfmt::skip]
const CLASSES: [(&str, K); 34] = [
    ("ChairBlock", K::Chair), ("StoolBlock", K::Stool), ("SofaBlock", K::Sofa), ("ToiletBlock", K::Toilet), ("KitchenSinkBlock", K::Tank), ("BasinBlock", K::Tank),
    ("BathBlock", K::Tank), ("DrawerBlock", K::Drawer), ("KitchenDrawerBlock", K::Drawer), ("CoolerBlock", K::Drawer), ("StorageCabinetBlock", K::Cupboard),
    ("CrateBlock", K::Cupboard), ("FreezerBlock", K::Freezer), ("FridgeBlock", K::Cupboard), ("MailboxBlock", K::MailBox), ("PostBoxBlock", K::PostBox),
    ("PlateBlock", K::Dish), ("StorageJarBlock", K::Jar), ("TrampolineBlock", K::Trampoline), ("CeilingFanBlock", K::Fan), ("LampBlock", K::Light),
    ("CeilingLightBlock", K::Light), ("RangeHoodBlock", K::Light), ("LightswitchBlock", K::Switch), ("DoorbellBlock", K::Doorbell), ("DoorMatBlock", K::Mat),
    ("ElectricityGeneratorBlock", K::Generator), ("WorkbenchBlock", K::Workbench), ("StoveBlock", K::Stove), ("MicrowaveBlock", K::Microwave),
    ("ToasterBlock", K::Toaster), ("FryingPanBlock", K::Pan), ("GrillBlock", K::Grill), ("CuttingBoardBlock", K::Board),
];

pub fn kind_of(row: &Row) -> K {
    let more = [("RecycleBinBlock", K::Recycle), ("TelevisionBlock", K::Tv), ("ComputerBlock", K::Computer)];
    CLASSES.iter().chain(&more).find(|c| row.is(c.0)).map_or(K::None, |c| c.1)
}

/// 每种方块的那一行和是哪一类，按方块下标。
static ROWS: LazyLock<Vec<Option<(&'static Row, K)>>> = LazyLock::new(|| {
    let find = |name: &str| TABLE.blocks.iter().find(|r| Some(r.name.as_str()) == name.strip_prefix(NS));
    reg().blocks.iter().map(|b| find(b.name).map(|r| (r, kind_of(r)))).collect()
});

pub fn row(id: BlockId) -> Option<&'static Row> {
    ROWS[reg().state(id).block as usize].map(|r| r.0)
}

pub fn kind(id: BlockId) -> K {
    ROWS[reg().state(id).block as usize].map_or(K::None, |r| r.1)
}

/// 家具的类；别的方块都是假。
pub fn class(id: BlockId, c: &str) -> bool {
    row(id).is_some_and(|r| r.is(c))
}

pub fn on(id: BlockId, prop: &str) -> bool {
    reg().is(id, prop, "true")
}

pub fn withb(id: BlockId, prop: &str, v: bool) -> BlockId {
    reg().with(id, prop, if v { "true" } else { "false" })
}

pub fn face(id: BlockId, d: usize) -> BlockId {
    reg().with(id, "facing", DIR_NAMES[d])
}

/// 家具的一个方块或者物品，默认状态。
pub fn own(name: &str) -> BlockId {
    reg().default_of(&format!("{NS}{name}")).unwrap_or(modapi::AIR)
}

/// 是不是自己的物品 `name`。
pub fn is_own(s: &Stack, name: &str) -> bool {
    s.name().strip_prefix(NS) == Some(name)
}

/// 这件家具的正面朝哪（facing 的反面）。
pub fn front(id: BlockId) -> usize {
    opposite(facing_of(id))
}

/// 朝着这个方向的 yaw。
pub fn yaw(d: usize) -> f32 {
    match d {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    }
}

/// `Direction.get2DDataValue`。
pub fn turn(yaw: f32) -> u8 {
    ((yaw / 90.0 + 0.5).floor() as i32 & 3) as u8
}

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 烤架、烤箱里的一个位置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cook {
    pub time: u16,
    pub total: u16,
    /// 翻过面了。
    pub flipped: bool,
    /// 放上去时玩家朝哪（0 南 1 西 2 北 3 东）。
    pub rot: u8,
}

/// 家具里除了物品以外存的东西。大多数家具只用其中几项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    /// 0 不通电，1 用电的，2 发电机，3 灯的开关。
    #[serde(skip_serializing_if = "zero")]
    pub node: u8,
    /// 电线连着谁（两头都记）。
    #[serde(skip_serializing_if = "zero")]
    pub links: Vec<[i32; 3]>,
    #[serde(skip_serializing_if = "zero")]
    pub powered: bool,
    /// 开关开着。
    #[serde(skip_serializing_if = "zero")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "zero")]
    pub overloaded: bool,
    /// 发电机：剩的电、这份燃料总共多少、带着几个电器。
    #[serde(skip_serializing_if = "zero")]
    pub energy: u32,
    #[serde(skip_serializing_if = "zero")]
    pub total: u32,
    #[serde(skip_serializing_if = "zero")]
    pub nodes: u16,
    /// 水槽里：1 水 2 岩浆，多少（一桶 1000）；水龙头是哪一刻开的。
    #[serde(skip_serializing_if = "zero")]
    pub fluid: u8,
    #[serde(skip_serializing_if = "zero")]
    pub amount: u16,
    #[serde(skip_serializing_if = "zero")]
    pub tap: u64,
    /// 门垫的画：14 × 10，每格一个调色板编号。空 = 还没画。
    #[serde(skip_serializing_if = "zero")]
    pub image: Vec<u8>,
    /// 电视：频道、换台前的频道、雷雨前的频道 + 1、还有几刻换好、雷雨计时、锁住。
    #[serde(skip_serializing_if = "zero")]
    pub channel: u8,
    #[serde(skip_serializing_if = "zero")]
    pub before: u8,
    #[serde(skip_serializing_if = "zero")]
    pub calm: u8,
    #[serde(skip_serializing_if = "zero")]
    pub flick: u8,
    #[serde(skip_serializing_if = "zero")]
    pub timer: u16,
    #[serde(skip_serializing_if = "zero")]
    pub lock: bool,
    /// 正在做的那一份：几刻了、一共几刻；这一刻在不在干活。
    #[serde(skip_serializing_if = "zero")]
    pub time: u16,
    #[serde(skip_serializing_if = "zero")]
    pub need: u16,
    #[serde(skip_serializing_if = "zero")]
    pub working: bool,
    #[serde(skip_serializing_if = "zero")]
    pub cook: [Cook; 4],
    /// 盘子、锅里的东西朝哪；锅：翻过面了、该翻面了。
    #[serde(skip_serializing_if = "zero")]
    pub rot: u8,
    #[serde(skip_serializing_if = "zero")]
    pub flipped: bool,
    #[serde(skip_serializing_if = "zero")]
    pub turn: bool,
    /// 锅、烤架上每个位置是哪一刻翻的面（画面翻个跟头用）。
    #[serde(skip_serializing_if = "zero")]
    pub flips: [u64; 4],
    /// 工作台选中的配方 + 1；只用自己的材料（不翻旁边的箱子）。
    #[serde(skip_serializing_if = "zero")]
    pub recipe: u16,
    #[serde(skip_serializing_if = "zero")]
    pub alone: bool,
    /// 是邮箱；邮箱、门铃的名字。
    #[serde(skip_serializing_if = "zero")]
    pub letters: bool,
    #[serde(skip_serializing_if = "zero")]
    pub name: String,
    /// 还没塞进邮箱的包裹。
    #[serde(skip_serializing_if = "zero")]
    pub queue: Vec<Parcel>,
}

/// 一个包裹：谁寄的、附言、里面的东西。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Parcel {
    pub from: String,
    pub note: String,
    #[serde(default)]
    pub items: SavedStacks,
}

impl BlockEntityData for Home {
    fn load_additional(&mut self, t: &Tag) {
        if let Ok(h) = from_value(Value::Object(t.clone())) {
            // 这两样看是什么方块，建出来时就定了
            *self = Home { node: self.node, letters: self.letters, ..h };
        }
    }

    fn save_additional(&self, out: &mut Tag) {
        if let Ok(Value::Object(t)) = to_value(self) {
            out.extend(t);
        }
    }

    /// 每刻都变的数、画面用不着的不发。
    fn prepare_update(&mut self) {
        // 还有没有火要告诉画面，剩多少不用
        self.energy = self.energy.min(1);
        (self.total, self.time, self.need, self.timer, self.flick, self.before) = (0, 0, 0, 0, 0, 0);
        self.cook.iter_mut().for_each(|c| (c.time, c.total) = (0, 0));
        self.queue.clear();
    }
}

pub const SOURCE: u8 = 2;
pub const SWITCH: u8 = 3;

/// 电线接不接得上（[`Home::node`]）。
pub fn node(k: K) -> u8 {
    match k {
        K::Generator => SOURCE,
        K::Switch => SWITCH,
        K::Light | K::Fan | K::Doorbell | K::Stove | K::Freezer | K::Microwave | K::Toaster | K::Recycle | K::Tv | K::Computer | K::Workbench => 1,
        _ => 0,
    }
}

/// 刚放下的家具。
pub fn fresh(k: K) -> Home {
    Home { node: node(k), letters: k == K::MailBox, ..Default::default() }
}

pub const CENTER: DVec3 = DVec3::splat(0.5);

/// 对着世界改家具用的几样。
pub trait House {
    /// 这一格家具存的东西；没有时先放一份空的。
    fn home(&mut self, p: IVec3) -> &mut Home;
    /// 只看。
    fn peek(&self, p: IVec3) -> Option<&Home>;
    /// 家具模组的声音。
    fn play(&mut self, at: DVec3, name: &str, volume: f32, pitch: f32);
    /// 往上一弹掉出来。
    fn toss(&mut self, pos: DVec3, up: f64, stack: Stack);
    /// 0.9 到 1 之间的音调。
    fn soft(&mut self) -> f32;
    fn slot(&mut self, p: IVec3, i: usize) -> &mut Slot;
}

impl House for Edits<'_> {
    fn home(&mut self, p: IVec3) -> &mut Home {
        let k = kind(self.get(p));
        let e = &mut self.entity(p).extra;
        if e.get::<Home>().is_none() {
            *e = Extra::new(fresh(k));
        }
        e.get_mut().expect("刚放进去")
    }

    fn peek(&self, p: IVec3) -> Option<&Home> {
        self.lv.entities.get(&p)?.extra.get()
    }

    fn play(&mut self, at: DVec3, name: &str, volume: f32, pitch: f32) {
        self.lv.events.push(Event::Sound { pos: at, name: format!("{NS}{name}"), volume, pitch });
    }

    fn toss(&mut self, pos: DVec3, up: f64, stack: Stack) {
        self.lv.events.push(Event::Throw { pos, vel: DVec3::new(0.0, up, 0.0), stack });
    }

    fn soft(&mut self) -> f32 {
        0.9 + 0.1 * self.float()
    }

    fn slot(&mut self, p: IVec3, i: usize) -> &mut Slot {
        &mut self.entity(p).items[i]
    }
}

/// 右键时手上拿着什么。
pub fn held(c: &BlockCtx) -> Slot {
    c.held().and_then(|h| h.1)
}

/// 手里的用掉一个；创造模式不扣。
pub fn spend(c: &mut BlockCtx) {
    if let Some(s) = held(c).filter(|_| !c.creative()) {
        c.set_held(s.with(s.count - 1));
    }
}

/// 用一个换一个（`ItemUtils.createFilledResult`）：创造模式手里的不变，身上没有才给。
pub fn trade(c: &mut BlockCtx, to: Slot) {
    let Some(s) = held(c) else { return };
    if c.creative() {
        return;
    }
    match s.with(s.count - 1) {
        None => c.set_held(to),
        left => {
            c.set_held(left);
            if let Some(t) = to {
                c.give(t);
            }
        }
    }
}
