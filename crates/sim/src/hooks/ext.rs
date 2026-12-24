//! 事件总线的扩展槽（openspec 变更 mod-client-ui，design.md D1）。
//!
//! sim 不认识的扩展数据（客户端的按键、HUD 层、界面事件处理器……）按类型各存一份：模组在 `init` 里用
//! [`Registrar::ext`] 取出来往里加，建好以后用 [`Hooks::ext`] 只读地取。sim 只管存，不管里面是什么。

use super::{Hooks, Registrar};
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// 按类型存的扩展数据。
#[derive(Default)]
pub(super) struct Exts(HashMap<TypeId, Box<dyn Any + Send + Sync>>);

impl Registrar<'_> {
    /// 类型 `T` 的那份扩展数据，第一次用时建默认值。
    pub fn ext<T: Default + Send + Sync + 'static>(&mut self) -> &mut T {
        self.hooks
            .exts
            .0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .expect("按 TypeId 存的，类型一定对得上")
    }

    /// 正在初始化的模组 id（框架内的遗留处理器是 `minecraft`）。
    pub fn mod_id(&self) -> &'static str {
        self.mod_id
    }

    /// 记一条注册错误，`build` 最后和别的错误一起报，启动失败。
    pub fn error(&mut self, msg: String) {
        self.errors.push(msg);
    }
}

impl Hooks {
    /// 建好以后只读地取类型 `T` 的扩展数据；没有模组用过这个类型时是 `None`。
    pub fn ext<T: 'static>(&self) -> Option<&T> {
        self.exts.0.get(&TypeId::of::<T>()).and_then(|b| b.downcast_ref::<T>())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Env, ModDef, build};

    #[derive(Default)]
    struct Bag(Vec<&'static str>);

    #[derive(Default)]
    struct Other(u32);

    fn put_a(r: &mut super::Registrar) {
        let id = r.mod_id();
        r.ext::<Bag>().0.push(id);
        r.ext::<Bag>().0.push("a2");
    }
    fn put_b(r: &mut super::Registrar) {
        let id = r.mod_id();
        r.ext::<Bag>().0.push(id);
    }
    fn bad(r: &mut super::Registrar) {
        r.error("坏了：x:y".into());
    }

    #[test]
    fn ext_keeps_order_across_mods() {
        let a = ModDef { id: "ext_a", deps: &[], init: put_a };
        let b = ModDef { id: "ext_b", deps: &[], init: put_b };
        let h = build(&[&a, &b], &Env::default()).unwrap();
        assert_eq!(h.ext::<Bag>().unwrap().0, ["ext_a", "a2", "ext_b"]);
        assert!(h.ext::<Other>().is_none(), "没人用过的类型取到 None");
        let _ = Other(0).0;
    }

    #[test]
    fn error_fails_build() {
        let m = ModDef { id: "ext_bad", deps: &[], init: bad };
        let e = build(&[&m], &Env::default()).err().expect("记了错误就启动失败");
        assert!(e.contains("x:y"), "{e}");
    }

    #[test]
    fn empty_has_no_ext() {
        let h = build(&[], &Env::default()).unwrap();
        assert!(h.ext::<Bag>().is_none());
    }
}
