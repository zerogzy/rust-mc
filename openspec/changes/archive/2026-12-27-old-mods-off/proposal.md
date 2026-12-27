# 提案：old-mods-off

## Why

用户 2026-12-26 定：搬出底层的模组默认不装，不装时就是原版 26.3。还没搬的老模组（枪械、家具、食物、背包、科技等 18 个）代码量大，一个个搬要很久；在那之前，默认的游戏里仍然满是它们的方块、物品、页签和按键。

这个变更先把"装不装"的开关做出来：代码还在引擎里，装不装由模组列表决定，默认都不装。以后搬走一个去掉一个。

## What Changes

- 18 个老模组进模组列表（只有 id 和依赖），默认不装，写进 `--mods` 才装。
- 没装的：方块、物品不进注册表，配方不进规则表，创造栏没有它的页，设置里没有它的按键，按了也没反应；饰品栏、JEI 不出现。
- 原料或产物不在游戏里的配方去掉。
- **BREAKING**：旧存档里这些模组的方块和物品，不装时读不出来。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `mod-loading`：加一条"还写在引擎里的老模组默认不装"。

## Impact

- `crates/world`（`old.rs`、`blocks.rs`、`pack.rs` 等）、`crates/sim/src/rules.rs`、`crates/game/src/curio.rs`、`crates/client`（`options.rs`、`gui/screen.rs`、`gui/menu/pages.rs`、`main.rs`）、`crates/modlist`。
- 单元测试、场景测试不经过 `modlist::start`，照旧是全装着的。
- 不含农夫琐事2 和 Better Animals Plus：它们和原版动物的代码缠在一起，另开变更。
