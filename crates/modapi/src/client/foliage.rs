//! 花草树叶的画法（openspec 变更 trees-mod，design.md D4）。原版和 NeoForge 没有对应的东西，名字是自己起的。

use crate::{Hooks, Registrar};

/// 几种活动的画法，默认全关，和原版一样。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FoliageLook {
    /// 树叶是实心的芯加一层斜着的叶片。
    pub shell: bool,
    /// 花草随风摆，走过去会踩倒。
    pub sway: bool,
    /// 落叶落在地上堆着、漂在水上、被风吹走。
    pub litter: bool,
}

impl FoliageLook {
    /// 几个模组打开的合在一起。
    pub fn of(hooks: &Hooks) -> Self {
        hooks.ext::<Self>().copied().unwrap_or_default()
    }
}

pub trait FoliageRegistrar {
    /// 打开写着 `true` 的那几种；别的模组打开过的不会关掉。
    fn foliage_look(&mut self, look: FoliageLook);
}

impl FoliageRegistrar for Registrar<'_> {
    fn foliage_look(&mut self, look: FoliageLook) {
        let now = self.ext::<FoliageLook>();
        *now = FoliageLook { shell: now.shell || look.shell, sway: now.sway || look.sway, litter: now.litter || look.litter };
    }
}
