//! 按一叠物品的内容选模型和颜色（openspec 变更 sophisticatedbackpacks-mod，规格 mod-item-models）。
//!
//! 照 26.3 物品模型定义里的 `select`、`composite` 和颜色来源做的事；原版要给每种条件写一个可序列化的属性类，
//! 这里换成一个函数：给一叠物品，返回画哪几个模型、各是什么颜色。

use crate::{Hooks, ItemKey, Registrar, Stack};
use glam::Mat4;

/// 一叠物品画成什么样。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemLook {
    pub parts: Vec<ModelPart>,
    /// 贴在模型上的别的物品，和它们在模型里的摆法（模型的一个角在原点，占 0 到 1；物品自己的 `fixed` 摆法另算）。
    pub shown: Vec<(Stack, Mat4)>,
    /// 第一个模型 `tintindex` 2 往后的颜色（0xRRGGBB），最多到 15；没给的不染。
    pub tints: Vec<u32>,
}

/// 一个模型。第一个的摆法（手里、地上、图标怎么摆）管全部。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPart {
    /// [`ItemModel::models`] 里第几个。
    pub model: usize,
    /// `tintindex` 0、1 的颜色（0xRRGGBB）。
    pub tints: [u32; 2],
    /// 只画下面几成（0 到 1）。
    pub fill: f32,
}

impl ModelPart {
    pub fn new(model: usize, tints: [u32; 2]) -> Self {
        Self { model, tints, fill: 1.0 }
    }
}

pub trait ItemModel: Send + Sync + 'static {
    /// 用得到的全部模型（`<命名空间>:block/…`、`…:item/…`）。登记时问一次。
    fn models(&self) -> Vec<String>;
    /// 这一叠画成什么；`worn` 是穿在身上画的。画的时候才问，要快。
    fn look(&self, s: &Stack, worn: bool) -> ItemLook;
    /// 自己正拿着这种物品按住用（吃、拉）时画成什么，`ticks` 是用了几刻；None 照 [`Self::look`]。
    fn look_using(&self, s: &Stack, ticks: u32) -> Option<ItemLook> {
        let _ = (s, ticks);
        None
    }
}

struct Entry {
    item: ItemKey,
    first: usize,
    model: Box<dyn ItemModel>,
}

/// 登记的全部。
#[derive(Default)]
pub struct ItemModels {
    names: Vec<String>,
    list: Vec<Entry>,
}

impl ItemModels {
    /// 多烘一个模型，返回编号；已经有的用原来的。
    pub(super) fn add_name(&mut self, model: &str) -> usize {
        self.names.iter().position(|n| n == model).unwrap_or_else(|| {
            self.names.push(model.to_owned());
            self.names.len() - 1
        })
    }

    pub fn of(hooks: &Hooks) -> Option<&Self> {
        hooks.ext::<Self>()
    }

    /// 要多烘的模型，按 [`Self::look`] 的编号排。
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// 这一叠登记过的样子（`model` 换成了 [`Self::names`] 里的编号）；没登记是 None。`using` 是自己正拿着它用了几刻。
    pub fn look(&self, s: &Stack, worn: bool, using: Option<u32>) -> Option<ItemLook> {
        let e = self.list.iter().rev().find(|e| e.item.item == s.id)?;
        let mut l = using.and_then(|t| e.model.look_using(s, t)).unwrap_or_else(|| e.model.look(s, worn));
        l.parts.iter_mut().for_each(|p| p.model += e.first);
        Some(l)
    }
}

/// 给 [`Registrar`] 加上登记物品模型的方法。
pub trait ItemModelRegistrar {
    /// 物品 `item` 画成什么由 `m` 说了算；同一种物品登记几次用最后一次的（照 `ItemProperties.register`：后来的盖掉前面的，接在别的模组上的模组才换得了它的物品）。
    fn register_item_model(&mut self, item: ItemKey, m: impl ItemModel);
}

impl ItemModelRegistrar for Registrar<'_> {
    fn register_item_model(&mut self, item: ItemKey, m: impl ItemModel) {
        let names = m.models();
        let t = self.ext::<ItemModels>();
        let first = t.names.len();
        t.names.extend(names);
        t.list.push(Entry { item, first, model: Box::new(m) });
    }
}
