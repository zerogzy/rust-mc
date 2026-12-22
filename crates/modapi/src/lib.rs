//! 模组的统一开发接口（openspec 变更 mod-event-bus，design.md D4）。
//!
//! **模组只依赖这个 crate**：模组的 `Cargo.toml` 不直接依赖 `sim`、`world`，共用部分也不依赖 `client`、`gfx`、`audio`
//! （服务器没有图形）。这里不够用时往这里加重新导出，不要在模组里绕过它。Cargo 检查不了这条，由审查守住。
//!
//! 现在重新导出的：
//!
//! - 模组和启动：[`ModDef`]、[`Registrar`]、[`Prio`]、[`Env`]、[`build`]、[`Hooks`]
//! - 事件：[`BreakBlock`]、[`BlockDrops`]、[`BlockBroken`]、[`PlaceBlock`]、[`LeftClickBlock`]、[`UseItemOn`]、[`UseItem`]、
//!   [`MobSpawn`]（原因 [`Why`]）、[`MobDrops`]、[`PlayerTick`]，以及 [`Event`]、[`Cancel`] 两个 trait
//! - 处理器用的：[`Ctx`]、[`World`]、[`Cmd`]、[`Actor`]、[`Who`]、[`MAX_DEPTH`]
//!
//! 另外（规则解析、匹配用）：物品 [`Stack`]、[`Slot`]，生物种类 [`Kind`]，药水效果 [`Effect`]，坐标 [`IVec3`]、[`DVec3`]，方块 [`BlockId`]、[`AIR`]、按名字查方块 [`id_of`]、方块注册表 [`reg`]（名字、标签）。
//!
//! 「现在重新导出的」里前三类来自 `sim::hooks`，后面这些来自 `sim` 和 `world`。

pub use sim::hooks::{
    Actor, BlockBroken, BlockDrops, BreakBlock, Cancel, Cmd, Ctx, Env, Event, Hooks, LeftClickBlock, MAX_DEPTH, MobDrops, MobSpawn, ModDef, PlaceBlock, PlayerTick, Prio, Registrar, UseItem, UseItemOn, Who, Why, World,
    build,
};

pub use glam::{DVec3, IVec3};
pub use sim::item::{Slot, Stack};
pub use sim::mob::Kind;
pub use sim::vitals::Effect;
pub use world::blocks::reg;
pub use world::{AIR, BlockId, id_of};
