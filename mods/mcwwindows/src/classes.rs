//! 窗户模组的 14 个方块类（`com/mcwwindows/kikoz/objects/*` 和原版 `StainedGlassPaneBlock`）。
//!
//! 现在只是注册用的空壳（整格、没有状态属性）；状态属性、形状在任务 10.3 补齐，右键、连动这些行为在第 12 组照字节码写。

use modapi::{BlockBehaviour, BlockKey, BlockProps, Registrar};

/// 方块用的是哪个类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    ArrowSill,
    Blinds,
    ConnectedWindow,
    Curtain,
    CurtainRod,
    GothicWindow,
    MosaicBlock,
    OneWayGlass,
    OneWayPane,
    Parapet,
    Shutter,
    /// 原版 `StainedGlassPaneBlock`（马赛克玻璃板）。
    StainedGlassPane,
    Window,
    WindowBarred,
}

macro_rules! classes {
    ($($c:ident),*) => {
        $(
            #[doc = concat!("`", stringify!($c), "` 的行为。")]
            pub struct $c;
            impl BlockBehaviour for $c {}
        )*

        /// 用类 `class` 的行为注册方块 `mcwwindows:<path>`。
        pub fn register(r: &mut Registrar, path: &str, props: BlockProps, class: Class) -> BlockKey {
            match class {
                $(Class::$c => r.block(path, props, $c),)*
            }
        }
    };
}

classes!(ArrowSill, Blinds, ConnectedWindow, Curtain, CurtainRod, GothicWindow, MosaicBlock, OneWayGlass, OneWayPane, Parapet, Shutter, StainedGlassPane, Window, WindowBarred);
