//! 背包在网络上怎么走。客户端发 [`Ask`]，服务端做完回 [`Tell`]；单人时引擎直接交内容，不经过编解码。
//!
//! 背包的内容只有打开它的人收得到（[`View`]），变了才发；样子（储罐、正面展示的东西）所有人都收。

use crate::menu::PackAct;
use crate::packs::{Look, Pack, Packs, Refusal, Upgrade, clean, clean_upgrade, upgrade_index};
use modapi::NetworkStack;
use crate::work::Where;
use modapi::payload::{CodecError, Reader, Writer};
use modapi::{AIR, IVec3, PlayerItems, Slot};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// 按键打开身上第一个背包（BackpackOpenPayload）。
    Open,
    /// 界面上做的一件事，和它是第几件。
    Act { seq: u32, act: PackAct },
    /// 身上的背包都对着这个方块存取（InventoryInteractionPayload）。
    Interact { pos: [i32; 3], face: u8 },
    /// 照这个方块从背包里换合用的工具（BlockToolSwapPayload）。
    Swap { pos: [i32; 3] },
    /// 开关身上第一个背包的第几张升级卡（UpgradeTogglePayload）。
    Toggle(u8),
    /// 截图自测摆东西（[`crate::views`]）；编不进网络包，只有单人时走得通。
    #[serde(skip)]
    Test(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Tell {
    /// 打开界面。
    Open(Box<View>),
    /// 开着的背包现在是什么样，算到了客户端的第几件事。
    View { seq: u32, view: Box<View> },
    /// 换升级卡：成了，或者为什么不让换。
    Upgrade(Result<(), Refusal>),
    /// 快捷栏上方的提示：语言键和参数（`@` 开头的是语言键）。
    Say(String, Vec<String>),
    /// 背包不在原处了，关掉界面。
    Close,
    /// 这些背包的样子；`reset` = 刚进世界，以前的都不算。
    Looks { reset: bool, looks: Vec<(u32, Look)> },
}

/// 打开着的背包和玩家手里的东西。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub at: Where,
    /// 第几个背包。
    pub pack: usize,
    /// 背包这件物品。
    pub item: NetworkStack,
    pub body: Pack<NetworkStack>,
    /// 装着的卡：第几份、内容。
    pub ups: Vec<(usize, Upgrade<NetworkStack>)>,
    pub slots: Vec<Option<NetworkStack>>,
    pub carried: Option<NetworkStack>,
    pub creative: bool,
}

/// 编号最多到多少：再大的是坏包。
const MAX_INDEX: usize = 1 << 20;

impl View {
    pub fn new(at: Where, pack: usize, item: NetworkStack, lv: &Packs, inv: &PlayerItems, creative: bool) -> Self {
        let body = &lv.backpacks[pack];
        let f = &mut |s: &modapi::Stack| NetworkStack(s.clone());
        let ups = body.upgrades.iter().flatten().filter_map(|s| upgrade_index(s.tag)).filter_map(|u| Some((u, lv.upgrades.get(u)?.map(&mut *f)))).collect();
        Self { at, pack, item, body: body.map(f), ups, slots: inv.slots.iter().map(|s| s.clone().map(NetworkStack)).collect(), carried: inv.carried.clone().map(NetworkStack), creative }
    }

    /// 客户端照它摆出来：只有这一个背包和它的卡，别的都空着。编号不对的是坏包，返回 None。
    pub fn unpack(&self) -> Option<(Packs, [Slot; PlayerItems::LEN], Slot)> {
        if self.pack >= MAX_INDEX || self.ups.iter().any(|u| u.0 >= MAX_INDEX) {
            return None;
        }
        let g = &mut |s: &NetworkStack| s.0.clone();
        let mut p = Packs::default();
        p.backpacks.resize_with(self.pack + 1, Default::default);
        p.backpacks[self.pack] = clean(self.body.map(&mut *g));
        for (i, u) in &self.ups {
            if p.upgrades.len() <= *i {
                p.upgrades.resize_with(i + 1, Default::default);
            }
            p.upgrades[*i] = clean_upgrade(u.map(&mut *g));
        }
        let one = |s: &Option<NetworkStack>| s.clone().map(|s| s.0).filter(|s| s.id != AIR);
        let mut slots = [const { None }; PlayerItems::LEN];
        for (d, s) in slots.iter_mut().zip(&self.slots) {
            *d = one(s);
        }
        Some((p, slots, one(&self.carried)))
    }
}

pub fn write<T: Serialize>(o: &mut Writer, v: &T) -> Result<(), CodecError> {
    // 和 NeoForge 重组上限相同，避免超限界面先写出整份 JSON 才拒绝。
    struct Limited(Vec<u8>);
    impl std::io::Write for Limited {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > (128 << 20) - self.0.len() {
                return Err(std::io::Error::other("背包界面超过 128 MiB"));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut b = Limited(Vec::new());
    modapi::serde_json::to_writer(&mut b, v).map_err(|e| CodecError::new(e.to_string()))?;
    o.write_byte_array(&b.0)
}

pub fn read<T: DeserializeOwned>(i: &mut Reader) -> Result<T, CodecError> {
    modapi::serde_json::from_slice(i.read_byte_array()?).map_err(|e| CodecError::new(e.to_string()))
}

pub fn cell(p: [i32; 3]) -> IVec3 {
    IVec3::from(p)
}
