# 饰品栏搬成模组

## Why

饰品栏（Curios）不是原版的东西，现在格子、界面、按键、左上角的显示都写死在引擎里：物品栏有个固定 10 格的字段，物品栏界面里有二十多处专门的代码。用户 2026-12-26 定了底层里不是原版的都搬成模组。

## What Changes

- 模组接口加"玩家身上额外的格子"：模组登记几种格子（id、几格、放得进什么、放在里面的鞘翅能不能飞），物品栏按登记的长出来，跟着存档、死亡掉落、清空物品栏走；别的模组能往已有的格子里加放得进的东西。
- 模组接口加"挂在物品栏界面旁边的一块面板"：按钮、格子摆在哪、背板和小圆点怎么画。
- 新模组 `mods/curios`：格子、面板、G 键、提示里的"栏位"一行、左上角的指南针、时钟、地图搬进去，默认不装。
- 引擎去掉写死的 10 格。枪、精妙背包、WarBorn 还在引擎里，改成按格子的 id 去找；没装饰品栏时找不到，照没有处理。
- **BREAKING**：旧存档里饰品格的东西读不出来（开发阶段允许）。

## Capabilities

### New Capabilities

- `player-extra-slots`：模组给玩家加的格子和物品栏旁边的面板。
- `curios`：饰品栏模组装上以后的样子。

### Modified Capabilities

无。

## Impact

- `crates/sim/src/hooks`（登记）、`crates/modapi`、`crates/game`（`inventory`、`curio`、`wear`、`menu`、`pack_work`、`body`、`bus`、`tick`）、`crates/client`（`curio`、`gui/screen`、`save`、`options`、`main`、`warborn`、`player_model`）、`crates/modlist`、`crates/world/src/old.rs`。
- 不搬：身上画枪、背包、WarBorn 的代码，H、N 两个拔枪的键，跟着各自的模组以后搬。
