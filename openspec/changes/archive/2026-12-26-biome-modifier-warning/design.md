## Context

`crates/sim/src/hooks/entity.rs` 读数据包的生成修改器，读不了、类型没登记、解析不了时都用 `world::log::warn`，跳过这一份接着读。

## Decisions

**规格跟着实现改成警告。** 用户定的。只坏了一份数据、别的照常，引擎里同类的情况（地物修改器、标签缺条目）都写警告。

## Risks / Trade-offs

原版 NeoForge 读坏的修改器会让载入注册表失败，这里跳过；这个差别早就有，不在这次改。
