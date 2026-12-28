//! 枪在网络上怎么走：客户端发 [`Ask`]，服务端办完回 [`Tell`]。两种都登记成收到就处理，单人时在开枪的那一帧里就回来。

use modapi::payload::{CodecError, Reader, Writer};
use modapi::{DVec3, IVec3};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// 位置、方向在消息里的样子。
pub type V = [f64; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// 打一次。`eye` = 本地这一帧的眼睛；`muzzle` = 枪口（弹道从这画，火箭从这出去）；`dirs` = 散布以后每一发往哪；
    /// `target` = 锁定的动物或玩家（实体编号）；`seen` = 本地画面上的生物这时在服务器的第几刻（插值以后的，带小数），0 = 没说。
    Fire { off: bool, aiming: bool, eye: V, muzzle: V, dirs: Vec<V>, target: Option<u32>, seen: f64 },
    /// 装进去几发。
    Load { off: bool, count: u32 },
    NextMode,
    NextScope,
    /// 扔手雷。
    Throw { eye: V, dir: V },
    /// 手里的和背上（真）、腰上（假）的枪对调。
    Holster { back: bool },
    /// 改枪：点了一格配件，见 [`crate::bench::part`]。
    Part { path: String, at: Option<String>, shift: bool },
    /// 改枪：Shift 点背包里的配件。
    PartQuick { from: u8, path: String },
    /// 改枪：点背包的第几格，`right` 是右键；`swap` 是和快捷栏第几格对调。
    Click { slot: u8, right: bool, swap: Option<u8> },
    /// 打印机做好一样。
    Print { pos: [i32; 3], recipe: u32 },
    /// 界面关了：手上拿着的放回去。
    Closed,
    /// 截图自测摆东西；编不进网络包，只有单人时走得通。
    #[serde(skip)]
    Test(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tell {
    /// 一发打到了哪：画弹道、激光。
    Hit { off: bool, muzzle: V, at: V, effects: Vec<String> },
    /// 爆炸、碎屑、血。`size`：伤害（血）或者身子多大（血雾）。
    Burst { name: String, pos: V, size: f32 },
    /// 飞着的留的烟：上一刻、这一刻的位置和速度。
    Smoke { trail: String, from: [V; 2], to: [V; 2] },
    /// 离得近的镜头晃。
    Rumble { pos: V, power: f32 },
    /// 不是引擎的声音（`pointblank:…`）。
    Sound { name: String, pos: V, volume: f32 },
    /// 飞出去一个；下一刻起在 [`Tell::Flying`] 里。
    Launch(Flying),
    /// 飞着的现在的样子，换掉原来的。
    Flying(Vec<Flying>),
    /// 打开打印机的界面。
    Open([i32; 3]),
    /// 没地方放手里的东西，枪拔不出来。
    Full,
}

impl Tell {
    /// 在哪发生的；不分地方的是 None。
    pub fn place(&self) -> Option<DVec3> {
        match self {
            Tell::Hit { muzzle: p, .. } | Tell::Burst { pos: p, .. } | Tell::Rumble { pos: p, .. } | Tell::Sound { pos: p, .. } | Tell::Smoke { to: [p, _], .. } => Some((*p).into()),
            Tell::Launch(m) => Some(m.pos[1].into()),
            _ => None,
        }
    }
}

/// 飞着的一个，交给画面的样子。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Flying {
    pub id: u32,
    /// 不带命名空间。
    pub item: String,
    /// 上一刻、这一刻在哪。
    pub pos: [V; 2],
    pub vel: V,
    /// 屁股后面有火。
    pub burning: bool,
}

pub fn write<T: Serialize>(o: &mut Writer, v: &T) -> Result<(), CodecError> {
    let b = serde_json::to_vec(v).map_err(|e| CodecError::new(e.to_string()))?;
    o.write_byte_array(&b)
}

pub fn read<T: DeserializeOwned>(i: &mut Reader) -> Result<T, CodecError> {
    serde_json::from_slice(i.read_byte_array()?).map_err(|e| CodecError::new(e.to_string()))
}

pub fn cell(p: [i32; 3]) -> IVec3 {
    p.into()
}
