//! 轻松建造（Effortless Structure 3.4.0）的移植（openspec 变更 effortless-mod）：建造模式（线、墙、长方体、圆……）、
//! 图案（镜像、阵列、径向、随机方块）、替换、复制粘贴、撤销重做。
//!
//! 照原模组的流程：EffortlessClientStructureBuilder（点击 → 记一下点 → 点够了就建）、Context（追踪、体积、收集格子）、
//! BatchBuildSession（格子 → 操作 → 手里物品 → 图案）、BlockStateUpdateOperation（每一格能不能做、做）。
//!
//! 分两半，只经消息说话（`net`）：[`server`] 在权威一侧真做、记历史，[`client`] 选点、预览、提示和界面；[`work`] 是两边共用的算法。
//! 算法、图标和文字的许可见 `LICENSE-Effortless-LGPL-3.0.txt`。

mod files;

pub mod client;
pub mod net;
pub mod server;
pub mod work;

pub use files::RESOURCES;

pub static MOD: modapi::ModDef = modapi::ModDef {
    id: "effortless",
    deps: &[],
    init: |r| {
        client::app::register(r);
    },
};
