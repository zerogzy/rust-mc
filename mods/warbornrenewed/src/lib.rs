//! WarBorn Renewed（`warbornrenewed`）：头盔、防弹衣、吉利服、绷带、夜视仪、望远镜、电子战背包
//! （openspec 变更 warbornrenewed-mod，`specs/warbornrenewed`）。穿法和饰品格靠 `curios`。
//!
//! 护甲、电子战背包的附带数据第 0 位：夜视仪放下（NVG_DOWN）、背包开着（REB_ENABLED）。换迷彩（护甲 + 染料）时跟着走。

/// 自带的模型、贴图、声音、文字、配方（`mods/warbornrenewed/tools/导出.py` 写的清单）。
pub static RESOURCES: &[(&str, &[u8])] = &include!("resources.in");

mod items;
mod sight;
pub mod table;
mod toggles;
mod worn;

pub use worn::model_of;

use modapi::{BlockId, ModDef, Registrar, Stack};
use table::{PIECES, Piece};

pub const ID: &str = "warbornrenewed";

pub static MOD: ModDef = ModDef { id: ID, deps: &["curios"], init };

fn init(r: &mut Registrar) {
    items::register(r);
    worn::register(r);
    toggles::register(r);
    sight::register(r);
}

/// 本模组物品的短名；别的是 None。
fn short(id: BlockId) -> Option<&'static str> {
    Stack::new(id, 1).name().strip_prefix(ID)?.strip_prefix(':')
}

/// 是哪件护甲。
pub fn piece(id: BlockId) -> Option<&'static Piece> {
    let n = short(id)?;
    PIECES.iter().find(|p| p.name == n)
}

pub fn is_reb(id: BlockId) -> bool {
    short(id).is_some_and(|n| n.starts_with("reb_backpack_"))
}

pub fn is_binocular(id: BlockId) -> bool {
    short(id) == Some(table::BINOCULAR)
}
