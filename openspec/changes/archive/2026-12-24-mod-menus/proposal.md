# Proposal

## Why

第一波让模组方块能存 27 格东西，但只能借原版的箱子界面，漏斗不认它、比较器读不到它，也没有每刻的回调和自己的存档字段。模组里带界面的方块（机器、储物、加工台）都要这几样，`docs/冲刺.md`「第二波」把它们点名放进这次冲刺。

## What Changes

- 菜单类型：模组注册菜单类型（照 26.3 `MenuType`、`AbstractContainerMenu`），写明容器格子和玩家物品栏格子各在哪、哪些格子收什么、Shift 点击往哪搬（`quickMoveStack`）。方块右键时能打开它。
- 界面：模组给菜单类型注册界面（照 NeoForge `RegisterMenuScreensEvent`、26.3 `AbstractContainerScreen`），写明背景贴图、大小、两行标题的位置和颜色。没注册界面的菜单不打开，写一条警告。
- 方块实体：每刻回调（`BlockEntityTicker`）、自己的数据和存档读写（`loadAdditional`、`saveAdditional`）、改过名的方块物品放下后标题是那个名字（`BaseContainerBlockEntity` 的 `CustomName`）。
- 物品存取能力：照 NeoForge 26.3 `RegisterCapabilitiesEvent` 和 transfer 包的 `ResourceHandler`。模组容器能被漏斗、投掷器存取；不是容器的方块登记能力以后也能。方块行为能给比较器读数（`getAnalogOutputSignal`）。
- 方块实体渲染器的注册，最小的一版（照 `EntityRenderersEvent.RegisterRenderers`、`BlockEntityRenderer`）。
- 试点 Macaw's Furniture 3.4.2：柜台的格子漏斗能存取；照 jar 注册它自己的菜单类型和界面 `mcwfurnitures:example_chest`。
- 用 `crates/modtest` 的测试模组验证试点用不到的部分。

和 `docs/冲刺.md` 写的不一样的两处，都要在收尾说明里告诉用户：

- 冲刺文档写“柜台改用它自己的菜单和界面，照 jar”。查字节码，jar 里的柜台用的就是原版的三排箱子菜单（`StorageTileEntity.createMenu` 返回 `ChestMenu.threeRows`）；jar 注册的 `example_chest` 菜单和界面没有任何方块打开。照“移植模组完全照原样”，柜台不变，另外把那个菜单和界面照 jar 注册上。
- “jar 里另一样带格子的家具移植一样”停下等用户定：现行 `mcwfurnitures` 规格和测试写明这个模组正好注册 96 个方块、物品页里正好这 96 个，加一样家具必须改那份规格，而冲刺的例外第 6 条规定不改已有能力的规格。

## Capabilities

### New Capabilities

- `mod-menus`：菜单类型和界面的注册、格子规则、Shift 点击，方块实体的每刻回调、自定义存档、自定义名字，方块实体渲染器，试点的菜单和界面。
- `mod-capabilities`：物品存取能力的注册和查询，漏斗、投掷器存取模组方块，比较器读模组方块。

### Modified Capabilities

（没有，照 `docs/冲刺.md` 例外 6。）

## Impact

- `crates/sim`：新文件 `menu.rs`、`capability.rs`、`block_entity/` 下的数据和每刻部分；`block_entity.rs`（类型加字段）、`behavior.rs`（比较器两个方法、`BlockCtx` 打开菜单）、`level.rs`、`redstone.rs`、`uses.rs`、`hooks/mod.rs` 各加几行。
- `crates/modapi`：导出新类型；新文件 `client/menu.rs`、`client/block_entity.rs`。
- `crates/client`：新文件 `gui/screen/modmenu.rs`、`modblockentity.rs`；`gui/screen.rs`、`main.rs`、`live.rs`、`save.rs` 各加几行。
- `crates/modtest`：新文件 `testmenu.rs`。`mods/mcwfurnitures`：新文件 `menu.rs`。
- 存档：版本仍是 3。方块实体记录加一个可省略的字段，旧存档照常读；没有自定义数据的方块实体写出来和以前一样。
- 性能：不装模组时每刻、漏斗、比较器的路径上只多一次按方块种类的判断。
