//! 方块实体里除了物品和四个小数以外存的，和几句常用的话。

use kaleidoscope_cookery::hand::data;
use modapi::command::Text;
use modapi::{BlockCtx, BlockEntityData, IVec3, Tag};
use serde::{Deserialize, Serialize};

fn zero<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// 烤架、榨油机、厨具架各用其中几项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kit {
    /// 这一阶段过了几刻（烤架）。
    #[serde(skip_serializing_if = "zero")]
    pub timer: u16,
    /// 冷却：烤架翻面、榨油机砸下去。
    #[serde(skip_serializing_if = "zero")]
    pub cool: u16,
    /// 刷的油能热多久。
    #[serde(skip_serializing_if = "zero")]
    pub heat: u64,
    /// 撒的调料。
    #[serde(skip_serializing_if = "zero")]
    pub season: Vec<String>,
    /// 榨油机：还有几刻砸到、这一下几分。
    #[serde(skip_serializing_if = "zero")]
    pub impact: u16,
    #[serde(skip_serializing_if = "zero")]
    pub power: u16,
    /// 厨具架上一刻里面一共几件，变了就响一声。
    #[serde(skip_serializing_if = "zero")]
    pub had: u16,
}

impl BlockEntityData for Kit {
    fn load_additional(&mut self, t: &Tag) {
        *self = serde_json::from_value(serde_json::Value::Object(t.clone())).unwrap_or_default();
    }

    fn save_additional(&self, out: &mut Tag) {
        if let Ok(serde_json::Value::Object(m)) = serde_json::to_value(self) {
            out.extend(m);
        }
    }

    /// 画面一样也不用，每刻都在变的更不能发。
    fn prepare_update(&mut self) {
        *self = Self::default();
    }
}

pub fn kit<'a>(c: &'a mut BlockCtx, p: IVec3) -> &'a mut Kit {
    data(c.edits(), p)
}

/// 填进话里的数。
pub fn n(v: impl ToString) -> Text {
    Text::Literal(v.to_string())
}

/// 自己的声音。
macro_rules! voice {
    ($n:literal) => {
        concat!("kaleidoscope_grilling:", $n)
    };
}
pub(crate) use voice;

/// 自己的话。
macro_rules! msg {
    ($n:literal) => {
        concat!("message.kaleidoscope_grilling.", $n)
    };
}
pub(crate) use msg;
