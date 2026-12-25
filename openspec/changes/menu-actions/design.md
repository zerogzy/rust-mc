# 设计

## Context

`gui/screen.rs` 的 `Screen` 一个结构管三件事：格子画在哪、鼠标怎么算成点击、点击以后东西怎么动。方块里的东西每次处理输入前 `load` 整箱抄到 `bag`，处理完 `store` 整箱写回。背包界面（`backpack/screen.rs`、`tabs.rs`）直接拿着 `&mut Level`、`&mut Inventory`。

## Goals / Non-Goals

目标：点击规则只有一份，在 `crates/game`；界面只发动作；点一下同一帧看到结果。

不做：对账（`stateId`、`changedSlots`、`carriedItem`）、预测、命令、存档、枪和成片放置的规则、`Game::tick`。

## Decisions

### D1 权威一侧的容器

`game::menu::Container` 对应原版的 `AbstractContainerMenu`：编号、开的是哪个方块、有哪些格子（`Vec<SlotRef>`，下标就是 `slotNum`）、合成格、结果、切石机选了第几个、铁砧的名字、合成器停用的格子、拖着平分到哪一步。`Game::menu` 是开着的那个，没开方块时是自己的物品栏。

一个动作开始时从 `Level` 抄一份方块里的格子，照规则动完，只把变了的那几格写回去，写过的方块各发一次 `inventory_changed`。不当场对着 `Level` 改：货架的东西在箱子物品的包里，写一次就多一个包编号，一次点击动几格就会多出几个没用的包；拆之前也是一个事件写一次。末影箱写进 `Level` 的末影箱那一份，`/trashcan` 关掉就没了，存在容器自己身上。还没有方块实体的箱子，打开时建一个空的（拆之前是第一次写回时建，存档里看得见）。

`slots` 的顺序就是现在界面里格子的顺序。界面按它一一摆位置；机器面板的顺序由两边各写一份容易走样，用测试把所有方块过一遍。

### D2 动作

名字和字段照 26.3：

| 动作 | 字段 | 对应的包 |
|---|---|---|
| `ContainerClick` | 编号、`slot_num`、`button_num`、`input`（七种 `ContainerInput`） | `ServerboundContainerClickPacket` |
| `ContainerClose` | 编号 | `ServerboundContainerClosePacket` |
| `ContainerButtonClick` | 编号、按钮 | `ServerboundContainerButtonClickPacket`（切石机选配方、货架翻面） |
| `PlaceRecipe` | 编号、配方、是不是尽量多 | `ServerboundPlaceRecipePacket` |
| `RenameItem` | 名字 | `ServerboundRenameItemPacket` |
| `ContainerSlotStateChanged` | 格子、编号、启用没有 | `ServerboundContainerSlotStateChangedPacket` |
| `SetCreativeModeSlot` | 格子、东西 | `ServerboundSetCreativeModeSlotPacket` |
| `SetCarriedItem` | 快捷栏第几格 | `ServerboundSetCarriedItemPacket` |

`ContainerClick` 的 `stateId`、`changedSlots`、`carriedItem` 是走网络以后对账用的，枚举里现在不写，注释注明位置。编号和开着的对不上就不理。

`PlaceRecipe` 的配方编号是 `rules().book` 的下标，后面接着那几个特殊配方。合成器停用、启用格子用 `ContainerSlotStateChanged`。

`PlayerAct` 补上 `DropItem`、`DropAllItems`、`SwapItemWithOffhand`（同一个包 `ServerboundPlayerActionPacket` 的另外几种）。

拖着平分照原版分三段发：开始、每一格、结束（`QUICK_CRAFT` 的 `buttonNum` 低两位是哪一段，再高两位是哪个键）。

### D3 界面手里的副本

`Screen` 里放一份 `Container` 的副本，画图、悬停、能不能放都问它。界面通过一个口子发动作：

```rust
pub struct Port<'a> { game: &'a mut Game, world: &'a mut dyn EditWorld, .. }
```

口子只给 `&Game`，改只能经 `send(Action)`；`send` 处理完把容器状态抄回 `Screen` 的副本。模组的鼠标手势一次事件点好几格、每点一下都要看结果，这样照旧成立。界面层不再出现 `&mut Inventory`、`&mut Level`。

动作要本地一侧做的事（声音、红色虚影、背包拒绝升级时的提示）放进 `Game::ui_out`，界面处理完一个事件后取走。丢出东西在权威一侧直接丢。

### D4 创造模式

原版创造模式的物品页在客户端自己算，只把变了的格子发给服务端，手上拿的东西也只有客户端知道。引擎里手上的东西在 `Inventory::carried`，属于权威一侧，这一步不挪。物品网格、摧毁格上的点击走 `SetCreativeModeSlot` 改格子，另加一个过渡动作 `CreativeCarried` 改手上的。到两端分开时手上的归本地，这个动作去掉。

### D5 过渡动作

`Action::Ui(UiAct)`，不逐个设计包：

| 动作 | 谁发 | 带什么 | 以后换成 |
|---|---|---|---|
| `Home(Do)` | 家具、沉浸工程、通用机械的面板和整页界面 | 现有的 `home::Do`，枚举和处理搬进 `game` | 各模组自己的包（走模组消息） |
| `Pack(PackAct)` | 精妙背包 | 点了哪一格、哪个键、按钮 | 格子换成 `ContainerClick`，按钮换成精妙背包自己的包 |
| `Sign` | 告示牌 | 位置、哪一面、四行字 | `ServerboundSignUpdatePacket` |
| `CreativeCarried` | 创造模式物品页 | 手上换成什么 | 去掉（D4） |
| `CreativeClear` | Shift 点摧毁格 | 无 | 逐格 `ServerboundSetCreativeModeSlotPacket` |
| `View` | 翻到别的物品页、打开饰品栏 | 在不在物品页、饰品栏开没开 | 物品页归本地；饰品栏是 Curios 的包 |
| `Hidden` | 饰品栏的眼睛按钮 | 第几格 | Curios 的包 |
| `Choose` | 一种摆法合出好几样时挑一个 | 哪个产物 | Polymorph 的包 |
| `Fuel` | JEI 往炉子里添燃料 | 哪种、是不是尽量多 | JEI 自己的包 |
| `HotMerge` | 森罗烧烤按着 Caps Lock 并热食 | 哪一格 | 森罗烧烤自己的包 |
| `Slots` | 改枪、打印机、投影仪、夜视仪和护甲开关 | 把哪几格换成什么 | 枪和这几个模组自己的包；规则到时一起搬 |
| `Spill` | 打印机吐出来、物品栏放不下的 | 哪台打印机、什么东西 | 同上；规则搬走后不用了 |
| `PutBack` | 关掉改枪、打印机这类整页界面 | 无 | `ServerboundContainerClosePacket` |
| `PackInteract` | 按键：身上的背包对着方块存取 | 方块、哪一面 | 精妙背包的 `InventoryInteractionPayload` |
| `PackSwap` | 按键：照方块换工具 | 方块 | 精妙背包的包 |
| `PackSwitch` | 按键：开关第几张升级卡 | 第几张 | 精妙背包的 `UpgradeTogglePayload` |

丢手上的、主副手交换不是过渡动作，用原版的 `PlayerAction`（`DROP_ITEM`、`DROP_ALL_ITEMS`、`SWAP_ITEM_WITH_OFFHAND`），换快捷栏用 `SetCarriedItem`。枪要先收好才换格，这段延迟留在本地，收好了才发。

`Slots` 等于界面说了算，只给规则还留在 `client` 的几个老界面用。守护测试里写死谁能用它。

### D6 守着

一条读源码的测试：`gui/`、`backpack/`、`home/`、`guns/ui.rs`、`projector.rs`、`kgrack.rs` 里不出现 `&mut Inventory`、`&mut Level`，不对 `game.inv`、`game.lv` 赋值；`main.rs` 里处理界面输入的那些函数同样。`UiAct::Slots` 只出现在 D5 表里的文件。合进 `compat-bridge-3` 以后它加的 `check_menu`（每刻问模组菜单还能不能开着）也在名单里：问的那一下由 `Game::menu_still_valid` 做。

### D7 全局量

`gui::PACKS`、`NOW`、`kgrack::CAPS` 在点击规则里的用法去掉：规则到了权威一侧，直接看 `Level`；按没按着 Caps Lock 是本地的按键状态，仍由界面读，按着时发 `HotMerge`。画物品的代码读的那几处不动，留在 `debt.md`。

## Risks / Trade-offs

- 规则搬动时抄错：拆之前先写乱点界面的逐刻对照，每种界面都点到，记录逐字节比。
- `inventory_changed` 的次数：原来一个鼠标事件一次，现在一个动作一次。一个事件多个动作的只有模组手势和拖着平分的三段；平分只在结束那段改东西。模组手势会多通知几次，通知本身只让比较器重算，重复没有影响。
- 每次动作抄一份容器状态：几百个格子编号加几个数，点击才发生，不进每帧。
- `compat-bridge-3` 同时在改 `screen.rs`：点击规则搬走以后它的改动会冲突，后合的一方手工接。
