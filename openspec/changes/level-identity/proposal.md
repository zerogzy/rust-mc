# 世界知道自己是哪个维度，整个服务器共用的数据单独放

## Why

引擎只有一个世界：`Level` 不知道自己是哪个维度，生物和掉落物的编号各从 1 数起，背包、传送点这些整个服务器共用的模组数据挂在世界上。用户定了要有多个世界（下界、末地、以后的物理都要），几个世界并排之前先把这三件事理清，后面的变更才不用边搬边改。

这是"多个世界"八个变更里的第 1 个，玩家看不出区别。

## What Changes

- 维度类型带上原版 26.3 `DimensionType` 的全部字段，能从数据包的 `dimension_type` JSON 读，校验照原版。
- 每个世界知道自己是哪个维度（`minecraft:overworld`……）、是哪种维度类型。
- 几个世界的生物、投射物、掉落物、别的物件可以共用一套编号，不重号。
- 模组数据多一个挂的地方：整个服务器。背包的内容、方块电脑、FTB 的传送点和工具包搬过去。
- 模组接口：事件、命令、每刻、任务、方块行为的上下文都能问"这是哪个维度"。
- 进世界、重生的包里写世界自己的维度，不再写死主世界。
- **BREAKING**：旧存档里背包的内容、FTB 的传送点和工具包读不回来（开发阶段，不写兼容）。背包和升级卡物品上的旧编号还在，会认到新存的别的背包、别的卡上：两个旧背包可能打开是同一份，旧的自动熔炼卡认到没有格子的卡上还会让服务端崩。有背包的旧世界不要接着玩。

## Capabilities

### New Capabilities

- `levels`: 世界的身份：维度、维度类型、编号；后面的变更接着加并排的世界。
- `mod-server-data`: 模组挂在整个服务器上的数据。

### Modified Capabilities

无。`mod-attachments` 里世界、玩家、方块实体三种持有者照旧。

## Impact

- 代码：`crates/world`（维度类型）、`crates/sim`（`Level`、`Mobs`、事件上下文、附件）、`crates/game`（掉落物的编号、命令源）、`crates/server`（存档、进世界的包）、`crates/modapi`、`mods/sophisticatedbackpacks`、`mods/cc_system_devices`、`mods/ftbessentials`。
- 存档：`world.json` 多一个可缺省的字段。
- 联机：协议不变。
- 不做：第二个世界的加载和走刻（`level-set`）、命令（`level-commands`）、兼容桥的 Java 世界对象和其余模组（`level-mods`）、维度类型各字段的效果（`dimension-look`、`dimension-rules`）。
