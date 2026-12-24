# mod-capabilities Specification

## Purpose

模组方块的格子能被漏斗、投掷器存取，能被比较器读。命名和语义照 NeoForge 26.3 的 `RegisterCapabilitiesEvent`、`Capabilities.Item.BLOCK`、`ResourceHandler`、`VanillaInventoryCodeHooks`，和原版 26.3 的 `HopperBlockEntity`、`ComparatorBlock`、`BlockBehaviour.getAnalogOutputSignal`。

场景里的测试模组是 `rmc_test_a`：`crate` 是 27 格的容器；`vault` 是 27 格、不是容器的方块实体，登记了物品能力，从下面取到的处理器只能抽不能放，别的面能放能抽；`sealed` 是 27 格、不是容器、也没登记能力；`shredder` 没有方块实体，按方块登记了能力，放进去的东西直接消失。

## Requirements

### Requirement: 漏斗存取模组容器

是容器的模组方块实体（默认就是，对应实现了 `Container` 的 `BaseContainerBlockEntity`）不用登记，漏斗 SHALL 就能往里放、从里抽，次序和冷却跟原版箱子一样：每 8 刻最多一次，一次 1 个，从第 0 格开始找。

#### Scenario: 往下放进容器

- **WHEN** `rmc_test_a:crate` 上面有一个朝下的漏斗，漏斗里有 3 个圆石，走 40 刻
- **THEN** `crate` 第 0 格是 3 个圆石，漏斗是空的

#### Scenario: 从容器里抽

- **WHEN** `rmc_test_a:crate` 第 5 格有 2 个泥土，它下面有一个空漏斗，走 40 刻
- **THEN** `crate` 是空的，漏斗里有 2 个泥土

#### Scenario: 满了放不进

- **WHEN** `rmc_test_a:crate` 27 格都是 64 个石头，上面朝下的漏斗里有 1 个圆石，走 40 刻
- **THEN** 漏斗里还是 1 个圆石，`crate` 没有变化

#### Scenario: 没登记的不是容器的不能存取

- **WHEN** `rmc_test_a:sealed` 上面有一个朝下的漏斗，里面有 3 个圆石，走 40 刻
- **THEN** 漏斗里还是 3 个圆石，`sealed` 是空的

### Requirement: 登记物品能力

模组 SHALL 能在初始化时按方块实体类型或按方块登记物品能力（照 `registerBlockEntity`、`registerBlock`）：给一个按方块状态和面返回处理器的函数，返回空就是这个面没有。同一个方块登记了几个时 SHALL 按登记的先后，用第一个返回了处理器的。按不存在的方块实体类型登记时 SHALL 启动失败，报错信息里含有那个类型的名字。

#### Scenario: 按面查处理器

- **WHEN** 查 (0, 64, 0) 的 `rmc_test_a:vault` 上面和下面的物品处理器，各试着放 1 个圆石
- **THEN** 两面都有处理器，上面的放进去 1 个，下面的放进去 0 个

#### Scenario: 没登记的查不到

- **WHEN** 查 `rmc_test_a:sealed` 和 `minecraft:stone` 上面的物品处理器
- **THEN** 都没有

#### Scenario: 先登记的优先

- **WHEN** 同一个方块 `rmc_test_a:vault` 先后登记两个函数，第一个只在下面返回处理器，第二个每个面都返回
- **THEN** 查下面得到第一个的处理器，查上面得到第二个的

#### Scenario: 类型不存在

- **WHEN** 测试模组给没注册过的方块实体类型 `rmc_test_a:nowhere` 登记物品能力
- **THEN** 启动失败，报错信息里含有 `rmc_test_a:nowhere`

### Requirement: 处理器的放和抽

处理器 SHALL 有这几个方法（照 `ResourceHandler`）：有几格、某格是什么和多少、某格最多放多少、某格收不收某样东西、往某格放、从某格抽；放和抽返回实际动了多少。默认的实现 SHALL 存取方块实体的格子：放的时候，格子空着或者是同一种东西、而且收它，才放得进，不超过那格的上限；抽的时候，东西对得上才抽得出。动了格子以后 SHALL 通知旁边的比较器。

#### Scenario: 放到上限为止

- **WHEN** `rmc_test_a:vault` 第 0 格有 60 个圆石，用上面的处理器往第 0 格放 10 个圆石
- **THEN** 返回 4，第 0 格是 64 个圆石

#### Scenario: 不同的东西放不进

- **WHEN** `rmc_test_a:vault` 第 0 格有 60 个圆石，用上面的处理器往第 0 格放 10 个泥土
- **THEN** 返回 0，第 0 格还是 60 个圆石

#### Scenario: 抽出

- **WHEN** `rmc_test_a:vault` 第 0 格有 60 个圆石，用下面的处理器从第 0 格抽 10 个圆石，再从第 0 格抽 10 个泥土
- **THEN** 第一次返回 10，第二次返回 0，第 0 格剩 50 个圆石

### Requirement: 漏斗和投掷器用能力

漏斗和投掷器遇到不是容器、但登记了物品能力的方块时，SHALL 通过处理器存取（照 `HopperBlockEntity` 和 `DropperBlock` 的 NeoForge 补丁、`VanillaInventoryCodeHooks`）：漏斗放的时候用它朝着的那一格、朝漏斗这一面的处理器，抽的时候用上面那一格下面的处理器；速度和对容器一样。投掷器把 1 个东西放进前面方块的处理器，放不进就留在投掷器里，不扔出来。

#### Scenario: 漏斗放进处理器

- **WHEN** `rmc_test_a:vault` 上面有一个朝下的漏斗，里面有 3 个圆石，走 40 刻
- **THEN** `vault` 第 0 格是 3 个圆石，漏斗是空的

#### Scenario: 漏斗从处理器抽

- **WHEN** `rmc_test_a:vault` 第 5 格有 2 个泥土，它下面有一个空漏斗，走 40 刻
- **THEN** `vault` 是空的，漏斗里有 2 个泥土

#### Scenario: 没有方块实体的方块

- **WHEN** `rmc_test_a:shredder` 上面有一个朝下的漏斗，里面有 3 个圆石，走 40 刻
- **THEN** 漏斗是空的，世界里没有掉出来的圆石

#### Scenario: 投掷器放进处理器

- **WHEN** 投掷器朝着 `rmc_test_a:vault`，里面有 1 个圆石，触发一次
- **THEN** `vault` 第 0 格是 1 个圆石，投掷器是空的，没有扔出来的东西

### Requirement: 比较器读模组方块

方块行为 SHALL 有 `has_analog_output_signal`（按状态，默认没有）和 `get_analog_output_signal`（位置和方向，默认 0），比较器照 `ComparatorBlock.getInputSignal` 用它。模组 SHALL 能直接用两种算法：按容器格子算（照 `AbstractContainerMenu.getRedstoneSignalFromContainer`），按处理器算（照 `ResourceHandlerUtil.getRedstoneSignalFromResourceHandler`，只对有东西的格子取平均）。格子里的东西变了，旁边的比较器 SHALL 跟着更新，不管是界面、漏斗还是处理器改的。

#### Scenario: 按容器算

- **WHEN** 比较器读 9 格的 `rmc_test_a:bin`（按容器算），先是空的，再在第 0 格放 64 个石头
- **THEN** 先输出 0，后输出 2

#### Scenario: 按处理器算

- **WHEN** 比较器读 `rmc_test_a:vault`（按处理器算），第 0 格有 64 个圆石，其余是空的
- **THEN** 输出 15

#### Scenario: 漏斗放进去后更新

- **WHEN** 比较器读空的 `rmc_test_a:bin`，它上面朝下的漏斗里有 1 个圆石，走 20 刻
- **THEN** 比较器输出 1

#### Scenario: 没有信号的方块照旧

- **WHEN** 比较器读 `rmc_test_a:crate`（没有 `has_analog_output_signal`），里面塞满了石头
- **THEN** 比较器输出 0

### Requirement: 试点 Macaw 家具的柜台

带储物的 72 个柜台是容器，漏斗 SHALL 能存取。比较器 SHALL 照 jar 读到 0：jar 的 `getAnalogOutputSignal` 只有三个参数，盖不住 26.3 的四个参数的方法，`hasAnalogOutputSignal` 返回真，所以比较器不看柜台后面的红石，也读不到格子。

#### Scenario: 漏斗放进柜台

- **WHEN** `mcwfurnitures:oak_drawer_counter` 上面有一个朝下的漏斗，里面有 3 个圆石，走 40 刻
- **THEN** 柜台第 0 格是 3 个圆石，漏斗是空的

#### Scenario: 比较器读到 0

- **WHEN** 比较器读塞满石头的 `mcwfurnitures:oak_drawer_counter`
- **THEN** 输出 0
