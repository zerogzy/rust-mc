# Proposal

## Why

模组接口现在只能注册方块、物品和方块行为：模组物品吃不了、用不了，模组方块里存不了东西。老模块里的食物、家具、背包、机器都要这两样，三天冲刺的展示清单第 4、5 项（模组物品能吃、模组方块右键打开带格子的界面）也要它们。本变更是冲刺里 sim 线的第 1 段，范围照 `docs/冲刺.md`：只做试点模组用得到的部分。

## What Changes

- 物品的食物数值和吃完以后的行为：注册物品时能写营养、饱和系数、不饿也能吃、吃多少秒、吃完换成什么物品（照 26.3 `Item.Properties.food`、`usingConvertsTo`）；物品可以带一个行为，吃完时调它的 `finish_using_item`（照 26.3 `Item.finishUsingItem`），行为里给玩家加效果、取确定的随机数。
- 方块实体：模组注册方块实体类型，写明哪些方块带它、有几格（照 26.3 `BlockEntityType`、`EntityBlock.newBlockEntity`）。方块放下时建、换成别的方块时移除，格子里的东西随存档，方块没了时掉出来（照 `BlockEntity.preRemoveSideEffects`、`Containers.dropContents`）。存档格式不变。
- 带格子的容器：模组方块的行为里可以打开这一格的容器，用现有的箱子界面显示 9 列、1 到 6 排（照 26.3 `ChestMenu`），标题用方块实体类型给的翻译键；第一个人打开、最后一个人关上时各调一次回调（照 `ContainerOpenersCounter`）。
- 试点一，Spooky Foods 1.0.3（`ls_spooky_foods`，26.3 NeoForge 版，32 个类，没有 Mixin）：14 种食物全部移植，资源从 jar 读。吃完以后的处理只移植加药水效果的分支。
- 试点二，Macaw's Furniture 3.4.2（`mcwfurnitures`，26.3 NeoForge 版，57 个类，没有 Mixin）：只移植柜台这一族里的三个类（`Counter`、`StorageCounter`、`CupboardCounter`），24 种木头共 96 个方块，其中 72 个带 27 格的储物。资源从 jar 读。
- 没做的部分逐条写进本变更目录的 `debt.md`（清单的底稿在 design.md 的 Non-Goals）。

## Capabilities

### New Capabilities

- `item-behavior`：模组物品的食物数值怎么生效，吃完以后换成什么，吃完时物品行为什么时候被调、能做什么。
- `block-entity`：方块实体类型的注册，方块实体什么时候建、什么时候移除，格子随存档，方块没了时掉出来，打开通用容器界面，开关回调。
- `ls-spooky-foods`：试点模组 Spooky Foods 的 14 种食物：注册了哪些、各自的数值、吃完得到的药水效果。
- `mcwfurnitures`：试点模组 Macaw's Furniture 的柜台：有哪些方块、朝向和形状、哪些能存东西、右键和拆掉时发生什么、开关的声音。

### Modified Capabilities

（没有。照 `docs/冲刺.md` 的例外 6，本变更不改已有能力的规格。）

## Impact

- 代码：
  - `crates/world/src/blocks/builder.rs`、`crates/world/src/blocks.rs`：`ItemProps`、`Item` 加食物数值和吃完换成的物品。
  - `crates/sim`：新文件 `item_behavior.rs`（物品行为）、`block_entity.rs`（方块实体类型）；`hooks/mod.rs` 的 `Registrar` 末尾加方法；`level.rs`（模组方块实体的建和移除）、`behavior.rs`（`BlockCtx` 加打开容器）、`uses.rs`（`mod_use` 返回打开的界面）、`vitals.rs`（食物查表）。
  - `crates/client`：`interact.rs`（吃完时调物品行为、换成别的物品）、`gui/screen.rs`（模组容器的标题、排数）、`hooks.rs`（执行行为交出的命令）。
  - `crates/modapi`：导出新类型。`crates/modlist`：列表加两个模组。`crates/modtest`：测试模组加食物和带格子的方块。
  - 新 crate：`mods/ls_spooky_foods`、`mods/mcwfurnitures`。
- 存档：格式不变，版本仍是 3。模组方块实体用现有的方块实体记录（格子、附件）。
- 运行文件：两个模组的 jar 要放进 `run/mods/`（不进仓库）。
- 和客户端线（`mod-client-ui`）同时改的文件：`crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/modlist/src/lib.rs`、`crates/client/src/main.rs`、`crates/client/src/gui/screen.rs`。本变更在这些文件里只在末尾追加或改一两处，后合回的一方 merge main 时解决冲突。
- 性能：不装这两个模组的路径上只多一次判空。性能验收按 `docs/冲刺.md` 例外 3 欠着，收尾时和 main 对照跑一次。
