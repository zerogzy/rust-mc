//! 方块实体自己的数据（openspec 变更 mod-menus，design.md D4）。
//!
//! 原版里这些是 `BlockEntity` 子类的字段；这里类型注册时说明用哪个 Rust 类型，世界里的记录
//! （[`crate::level::BlockEntity::extra`]）带着它，存档走 `load_additional`、`save_additional`。

use crate::behavior::BlockCtx;
use crate::item::Slot;
use glam::IVec3;
use serde_json::{Map, Value};
use std::any::Any;

/// 存档里的一份数据（26.3 `ValueInput`、`ValueOutput` 对应的 json 对象）。
pub type Tag = Map<String, Value>;

/// 方块实体自己的字段。`Default` 是刚放下时的值。
pub trait BlockEntityData: Any + Send + Sync {
    /// 读档（`BlockEntity.loadAdditional`）。`self` 是默认值；缺的字段、类型不对的字段留着默认值。
    fn load_additional(&mut self, input: &Tag);
    /// 存档（`BlockEntity.saveAdditional`）。
    fn save_additional(&self, output: &mut Tag);
    /// 发给只是看得到它的客户端之前（`BlockEntity.getUpdateTag`）：把画面用不着、每刻都变的数清成默认值，省得一直发。
    /// 有人开着它的界面时发全部。默认原样发。
    fn prepare_update(&mut self) {}
}

trait Erased: Send + Sync {
    fn any(&self) -> &dyn Any;
    fn any_mut(&mut self) -> &mut dyn Any;
    fn load(&mut self, input: &Tag);
    fn prepare(&mut self);
    fn save(&self, output: &mut Tag);
    fn boxed(&self) -> Box<dyn Erased>;
    fn same(&self, o: &dyn Any) -> bool;
}

impl<T: BlockEntityData + Clone + PartialEq> Erased for T {
    fn any(&self) -> &dyn Any {
        self
    }
    fn any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn load(&mut self, input: &Tag) {
        self.load_additional(input);
    }
    fn prepare(&mut self) {
        self.prepare_update();
    }
    fn save(&self, output: &mut Tag) {
        self.save_additional(output);
    }
    fn boxed(&self) -> Box<dyn Erased> {
        Box::new(self.clone())
    }
    fn same(&self, o: &dyn Any) -> bool {
        o.downcast_ref::<T>() == Some(self)
    }
}

/// 世界里一个方块实体带着的那份数据；类型没有写数据的是空的。
#[derive(Default)]
pub struct Extra(Option<Box<dyn Erased>>);

impl Extra {
    /// 数据类型 `T` 的默认值。
    pub fn of<T: BlockEntityData + Default + Clone + PartialEq>() -> Self {
        Self(Some(Box::new(T::default())))
    }

    /// 就是这一份。
    pub fn new<T: BlockEntityData + Clone + PartialEq>(data: T) -> Self {
        Self(Some(Box::new(data)))
    }

    pub fn get<T: 'static>(&self) -> Option<&T> {
        // 先解开 Box 再取 Any，不然取到的是 Box 自己
        self.0.as_deref().and_then(|b| b.any().downcast_ref())
    }

    pub fn get_mut<T: 'static>(&mut self) -> Option<&mut T> {
        self.0.as_deref_mut().and_then(|b| b.any_mut().downcast_mut())
    }

    /// 要写进存档的内容；没有数据、或者写出来是空的时是 None。
    pub fn save(&self) -> Option<Tag> {
        let mut out = Tag::new();
        self.0.as_deref()?.save(&mut out);
        (!out.is_empty()).then_some(out)
    }

    /// 见 [`BlockEntityData::prepare_update`]。
    pub fn prepare_update(&mut self) {
        if let Some(b) = self.0.as_deref_mut() {
            b.prepare();
        }
    }

    pub fn load(&mut self, input: &Tag) {
        if let Some(b) = self.0.as_deref_mut() {
            b.load(input);
        }
    }
}

impl Clone for Extra {
    fn clone(&self) -> Self {
        Self(self.0.as_deref().map(|b| b.boxed()))
    }
}

impl PartialEq for Extra {
    fn eq(&self, o: &Self) -> bool {
        match (self.0.as_deref(), o.0.as_deref()) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same(b.any()),
            _ => false,
        }
    }
}

impl std::fmt::Debug for Extra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Extra({:?})", self.save())
    }
}

/// 方块状态 `state` 的方块实体刚建出来时的数据。
pub fn fresh_extra(state: world::BlockId) -> Extra {
    super::of_state(state).and_then(|t| t.ty.data).map_or_else(Extra::default, |f| f())
}

/// 类型 `id`（完整 id）的方块实体刚建出来时的数据；没有这种类型时是空的。
pub fn fresh_extra_of(id: &str) -> Extra {
    super::named(id).and_then(|t| t.ty.data).map_or_else(Extra::default, |f| f())
}

/// 模组给的方块实体放到方块状态 `state` 上之前配齐：格子数照类型，没带自己的数据的补上默认值。别的方块不动。
pub(crate) fn fit(state: world::BlockId, b: &mut crate::level::BlockEntity) {
    let Some(t) = super::of_state(state) else { return };
    b.items.resize(t.ty.slots as usize, None);
    if b.extra.0.is_none() {
        b.extra = fresh_extra(state);
    }
}

impl BlockCtx<'_, '_> {
    /// `pos` 这一格方块实体自己的数据；没有方块实体、或者数据不是 `T` 时是 None。
    pub fn data<T: BlockEntityData>(&mut self, pos: IVec3) -> Option<&mut T> {
        self.e.lv.entities.get_mut(&pos)?.extra.get_mut()
    }

    /// `pos` 这一格方块实体的格子；没有方块实体时是空的。
    pub fn items(&self, pos: IVec3) -> &[Slot] {
        self.e.lv.entities.get(&pos).map_or(&[], |b| &b.items)
    }

    /// 改 `pos` 这一格方块实体的第 `index` 格，通知旁边的比较器（`Container.setItem` 加 `setChanged`）。
    /// 没有这一格时返回 false，什么也不改。
    pub fn set_item(&mut self, pos: IVec3, index: usize, stack: Slot) -> bool {
        let Some(s) = self.e.lv.entities.get_mut(&pos).and_then(|b| b.items.get_mut(index)) else { return false };
        *s = stack;
        self.e.inventory_changed(pos);
        true
    }

    /// `pos` 这一格的东西变了，通知旁边的比较器（`BlockEntity.setChanged` 里的 `updateNeighbourForOutputSignal`）。
    pub fn inventory_changed(&mut self, pos: IVec3) {
        self.e.inventory_changed(pos);
    }

    /// `pos` 这一格方块实体的自定义名字（`Nameable.getCustomName`）；没起名是 None。
    pub fn custom_name(&self, pos: IVec3) -> Option<&'static str> {
        self.e.lv.entities.get(&pos).filter(|b| b.title != 0).map(|b| crate::item::title_text(b.title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default, Clone, PartialEq)]
    struct N(i64);

    impl BlockEntityData for N {
        fn load_additional(&mut self, input: &Tag) {
            self.0 = input.get("n").and_then(Value::as_i64).unwrap_or(self.0);
        }
        fn save_additional(&self, output: &mut Tag) {
            if self.0 != 0 {
                output.insert("n".into(), self.0.into());
            }
        }
    }

    #[test]
    fn 存读克隆比较() {
        let mut a = Extra::of::<N>();
        assert_eq!(a.save(), None, "写出来是空的不存");
        a.get_mut::<N>().unwrap().0 = 7;
        let tag = a.save().unwrap();
        let mut b = Extra::of::<N>();
        assert_ne!(a, b);
        b.load(&tag);
        assert_eq!(b.get::<N>().unwrap().0, 7);
        assert_eq!(a, b);
        let mut c = a.clone();
        c.get_mut::<N>().unwrap().0 = 8;
        assert_eq!(a.get::<N>().unwrap().0, 7, "克隆出来的是另一份");
        assert!(a.get::<u32>().is_none(), "类型不对取不到");
        assert_eq!(Extra::default(), Extra::default());
        assert_ne!(Extra::default(), a);
    }
}
