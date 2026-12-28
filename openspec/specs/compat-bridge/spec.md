# compat-bridge Specification

## Purpose

兼容桥第 2 层：内嵌 JVM 运行 `run/mods/` 里没有移植版的 NeoForge 26.3 模组 jar，把它的方块、物品、创造模式分页注册进引擎，方块行为回调到它的 Java 代码。试点是 Macaw 的窗户、活板门和小径。

## Requirements

### Requirement: 哪些 jar 走兼容桥

启动时 SHALL 从 `run/mods/` 里挑出要跑 Java 的 jar：它自己的 `[[mods]]` 里没有一个是这次装了 Rust 移植版的、没有 Mixin 配置、jar 里有带 `@Mod` 的类。装了移植版的 jar SHALL 只读资源、不跑它的 Java。有移植版、但是它的模组文件没放进来（见 `mod-loading`「模组文件决定装哪些」），或者带 `--mods` 时没写进去的，jar SHALL 走桥；不带 `--mods` 而桥又跑不了它时，SHALL 不装，另写一条警告，含 jar 的文件名和要放的模组文件名。带 Mixin 配置的 SHALL 写一条含文件名和 `Mixin` 的警告并跳过。没有要跑 Java 的 jar、或者给了 `--no-java` 时 SHALL 不启动 JVM。

#### Scenario: 没移植过的 jar 由桥加载

- **WHEN** 模组目录里有测试模组的 jar `rmc_test_java`，模组列表里没有它
- **THEN** 注册表里有方块 `rmc_test_java:plain`，jar 的资源读得到

#### Scenario: 有移植版的只读资源

- **WHEN** 模组列表里有 id 是 `rmc_test_java` 的 Rust 模组，模组目录里有同名的 jar
- **THEN** 挑出来的要跑 Java 的 jar 是空的，JVM 没有启动

#### Scenario: 不带参数时用移植版

- **WHEN** 模组目录里有 `farmersdelight` 的模组文件，和 modId 是 `farmersdelight`、带 `@Mod` 类的 jar，不带 `--mods` 启动
- **THEN** 注册表里有 `farmersdelight:cooking_pot`，桥没有去找 Java，JVM 没有启动

#### Scenario: 没放模组文件的走桥

- **WHEN** 模组目录里只有那个 jar，本机没有 Java 25，不带 `--mods` 启动
- **THEN** 桥去找了 Java；没有装农夫乐事，日志里有一条同时含 jar 文件名和 `farmersdelight.dll` 的警告

#### Scenario: 带 Mixin 的跳过

- **WHEN** 模组目录里的 jar 在 `neoforge.mods.toml` 里写了 `[[mixins]]`
- **THEN** 日志里有一条同时含这个 jar 文件名和 `Mixin` 的警告，它没有注册任何内容

#### Scenario: 没有要跑的 jar 不启动 JVM

- **WHEN** 模组目录是空的，走完启动时挑 jar 的步骤
- **THEN** JVM 没有启动，进程里没有加载 `jvm.dll`

#### Scenario: 关掉 Java 模组

- **WHEN** 模组目录里有测试模组的 jar，启动时给了 `--no-java`
- **THEN** JVM 没有启动，注册表里没有 `rmc_test_java:plain`，日志里有一条含这个 jar 文件名的警告

### Requirement: Java 运行时和 JVM 参数

SHALL 用 Java 25 或更高版本，找的顺序见 design.md D3。找不到时 SHALL 写一条错误，写明要 Java 25 和找过的位置，游戏照常启动、这些 jar 跳过。JVM 的堆上限 SHALL 是 64 MB，用串行垃圾回收，只用 C1 编译。

#### Scenario: 找不到 Java 25

- **WHEN** 各个位置都没有 Java 25，模组目录里有测试模组的 jar
- **THEN** 启动成功，日志里有一条含 `Java 25` 和这个 jar 文件名的错误，注册表里没有它的方块

#### Scenario: 版本太旧的不用

- **WHEN** 指定的 Java 目录里 `release` 文件写的是 17
- **THEN** 不用它，当作没找到，日志里有 `17`

#### Scenario: 参数是收紧过的

- **WHEN** 桥启动 JVM 以后查运行参数
- **THEN** `Runtime.maxMemory()` 不超过 64 MB，垃圾回收器只有 `Copy` 和 `MarkSweepCompact`，启动参数里有 `-XX:TieredStopAtLevel=1`

### Requirement: Java 模组注册内容

照 NeoForge 的 `DeferredRegister`：模组构造时登记，之后按"方块、物品、创造模式分页"的顺序取出来注册，同一类按登记的顺序。方块的属性和默认状态、硬度、抗爆、声音、要不要对的工具、挡不挡视线、活塞推动反应 SHALL 照 Java 里 `Properties` 和 `registerDefaultState` 写的值。一个模组的 Java 代码在注册时抛异常，SHALL 写一条含 jar 文件名和异常类名的错误，这个模组一样也不注册，别的模组照常。

#### Scenario: 方块和属性

- **WHEN** 测试模组注册方块 `rmc_test_java:lamp`（布尔属性 `lit` 默认 `false`、水平朝向 `facing` 默认 `north`，`strength(2.5F, 6.0F)`、`requiresCorrectToolForDrops`）
- **THEN** 注册表里它有 8 个状态，默认状态是 `facing=north,lit=false`，硬度 2.5、抗爆 6.0、要对的工具

#### Scenario: 物品和分页

- **WHEN** 测试模组给 `lamp`、`plain` 注册方块物品，另注册一个普通物品 `tool`（最多叠 16 个），分页 `rmc_test_java:tab` 按 `tool`、`plain`、`lamp` 的顺序列出
- **THEN** 三个物品都在，`tool` 最多叠 16 个，拿着 `lamp` 物品放下去是 `lamp` 方块，分页里的物品和顺序是这三个

#### Scenario: 复制原版方块的属性

- **WHEN** 测试模组的方块用 `Properties.ofFullCopy(Blocks.OAK_TRAPDOOR)`
- **THEN** 它的硬度、抗爆、破坏声音和原版 `oak_trapdoor` 相同

#### Scenario: 一个模组出错不影响别的

- **WHEN** 模组目录里有测试模组的 jar，和另一个构造时抛 `IllegalStateException` 的 jar
- **THEN** 启动成功，日志里有一条含后一个 jar 文件名和 `IllegalStateException` 的错误，注册表里没有它的方块，有 `rmc_test_java:plain`

### Requirement: 形状在注册时算好

每个状态的轮廓、碰撞、遮挡形状 SHALL 在注册时由 Java 算一次，之后碰撞、射线、网格化 SHALL 只查引擎的形状表，不进 JVM。

#### Scenario: 每个状态的形状

- **WHEN** 测试模组的 `lamp` 在 `lit=true` 时 `getShape` 返回 `Block.box(0,0,0,16,8,16)`，`lit=false` 时是两个盒子的 `Shapes.or`
- **THEN** 注册表里各状态的轮廓分别是那一个盒子、和那两个盒子盖住的区域

#### Scenario: 查形状不进 JVM

- **WHEN** 装好以后对测试模组的方块查 1000 次碰撞和轮廓、做一次射线
- **THEN** 桥的回调次数没有增加

### Requirement: 方块行为回调到 Java

模组类重写了的方法 SHALL 在引擎的对应时机调到 Java：`useItemOn`、`useWithoutItem`、`getStateForPlacement`、`setPlacedBy`、`updateShape`、`neighborChanged`、`onPlace`、`affectNeighborsAfterRemoval`、`tick`、`randomTick`。没重写的 SHALL 不进 JVM。Java 里读写世界（`getBlockState`、`setBlock`、`scheduleTick`、`playSound`）SHALL 作用在引擎的世界上，前面写的后面读得到。

#### Scenario: 放置时的状态

- **WHEN** 测试模组的 `lamp` 用 `getHorizontalDirection().getOpposite()` 定朝向，玩家朝南放一个
- **THEN** 世界里是 `facing=north`

#### Scenario: 右键

- **WHEN** 空手右键 `lamp`，它的 `useWithoutItem` 把 `lit` 换到另一个值、播放声音、返回 `SUCCESS`
- **THEN** 世界里 `lit=true`，有一个声音事件，这次右键算已处理

#### Scenario: 形状更新和连动

- **WHEN** 测试模组的 `column` 在 `updateShape` 里按上下是不是同种方块定 `part`，竖着放三个
- **THEN** 从下到上 `part` 是 `bottom`、`middle`、`top`；拆掉中间一个后，剩下两个都是 `single`

#### Scenario: 计划刻

- **WHEN** 测试模组的 `timer` 在 `onPlace` 里 `scheduleTick(pos, this, 5)`，`tick` 里把自己换成 `plain`
- **THEN** 放下后第 4 刻还是 `timer`，第 5 刻是 `plain`

#### Scenario: 工具磨损

- **WHEN** 生存模式拿着新的铁镐右键测试模组的 `carved`，它的 `useItemOn` 看到 `ItemTags.PICKAXES` 就换状态并 `hurtAndBreak(1, ...)`；再换成空手右键
- **THEN** 第一次状态变了，镐的耐久少 1；第二次状态不变

#### Scenario: 没重写的不进 JVM

- **WHEN** 放下、右键、拆掉没重写任何方法的 `plain`
- **THEN** 桥的回调次数没有增加

### Requirement: 继承原版方块类

模组方块的类继承了引擎里有行为的原版方块类（`TrapDoorBlock`、`StairBlock`、`SlabBlock`、`FenceBlock`、`DoorBlock`、`FenceGateBlock` 等）时，SHALL 有那个原版类的行为：放置、右键、形状更新、红石、形状。子类重写了的方法 SHALL 先调 Java，Java 里调 `super` 时 SHALL 得到原版类的结果。开关的声音 SHALL 照 Java 里给的 `BlockSetType`。

#### Scenario: 直接用原版类

- **WHEN** 测试模组用 `new TrapDoorBlock(BlockSetType.OAK, ...)` 注册 `trap`，玩家点一个方块侧面的上半部分放下，再空手右键
- **THEN** 放下后 `half=top`、`facing` 是点到的面，右键后 `open=true`，声音是 `block.wooden_trapdoor.open`；每个状态的轮廓和原版 `oak_trapdoor` 相同

#### Scenario: 手打不开的

- **WHEN** `trap_iron` 用 `BlockSetType.IRON`，空手右键它；再在旁边放一个红石块
- **THEN** 右键后 `open=false`；放红石块后 `open=true`

#### Scenario: 重写以后调 super

- **WHEN** `trap_counted` 继承 `TrapDoorBlock`，`useWithoutItem` 里先把自己的计数加一、再返回 `super.useWithoutItem(...)`，空手右键它两次
- **THEN** 计数是 2，`open` 先变 `true` 再变回 `false`

#### Scenario: 台阶叠成双层

- **WHEN** 测试模组用 `new SlabBlock(...)` 注册 `slab`，在下半台阶的顶面再放一个
- **THEN** 那一格是 `type=double`

### Requirement: 回调出错不影响游戏

回调里 Java 抛出异常（包括找不到桥里没写的类和方法）时，SHALL 按没重写这个方法处理，写一条含方块 id、方法名、异常类名的错误；同一个方块的同一个方法 SHALL 只写一次。游戏 SHALL 继续。

#### Scenario: 右键时抛异常

- **WHEN** 测试模组的 `broken` 在 `useWithoutItem` 里抛 `RuntimeException`，空手右键它 3 次
- **THEN** 3 次都没有处理，世界没变，日志里含 `rmc_test_java:broken` 和 `RuntimeException` 的错误只有 1 条

### Requirement: 窗户原 jar 和移植版一致

Macaw 的窗户 2.4.3 的 jar 走桥（模组列表里没有 `mcwwindows`）时，SHALL 和手工移植版一致。对照的两边在两个进程里各跑同一串操作，比较输出。

#### Scenario: 注册的内容一致

- **WHEN** 两边各建注册表，列出 `mcwwindows` 的方块 id、每个方块的属性和取值、默认状态、硬度、抗爆、声音、活塞推动反应、物品 id、分页里的物品和顺序
- **THEN** 两边相同，方块 346 个，物品 351 个

#### Scenario: 每个状态的形状一致

- **WHEN** 两边对全部方块的每个状态列出轮廓和碰撞盖住的区域、挡光多少
- **THEN** 两边相同

#### Scenario: 放置和右键一致

- **WHEN** 两边对每个方块朝四个方向各放一次、空手右键一次、拿锤子和钥匙各右键一次，竖着放三个哥特窗、横着放三个连通窗，再拆掉中间一个
- **THEN** 每一步以后这些格子的状态两边相同

### Requirement: 活板门和小径直接能用

Macaw 的活板门 1.1.5 和小径 1.1.1 的 jar 放进 `run/mods/` 就 SHALL 能用，行为照 jar 的代码。

#### Scenario: 活板门注册齐

- **WHEN** 装上活板门的 jar
- **THEN** 有 224 个 `mcwtrpdoors` 的方块、237 个物品，创造模式分页里有 237 个物品，第一个是 `mcwtrpdoors:print_classic`

#### Scenario: 活板门能放能开

- **WHEN** 放下 `mcwtrpdoors:oak_barn_trapdoor` 并空手右键；对 `mcwtrpdoors:metal_trapdoor` 做同样的事
- **THEN** 前者 `open=true`；后者用的是 `BlockSetType.IRON`，还是 `open=false`

#### Scenario: 小径注册齐

- **WHEN** 装上小径的 jar
- **THEN** 有 317 个 `mcwpaths` 的方块、317 个物品，创造模式分页里有 317 个物品

#### Scenario: 小径的形状和刻痕

- **WHEN** 看 `PathBlock` 类方块的轮廓；生存模式拿镐右键 `EngravedBlock` 类的方块，拿锹右键 `FlattenedBlock` 类的方块
- **THEN** 轮廓是 `Block.box(0, 0.01, 0, 16, 0.99, 16)`；后两个方块的 `engraved`、`flattened` 从 `false` 变 `true`，轮廓高度从 16 变成 15，工具耐久各少 1

#### Scenario: 画面和试玩

- **WHEN** 用 release 客户端跑测试视图 `bridge:show`，和走真实输入的 `bridge-play:trapdoor`、`bridge-play:path`
- **THEN** 退出码是 0；截图里活板门和小径用的是 jar 里的贴图，没有紫黑格；试玩里放下、打开、挖掉各一次后方块状态符合上面的场景

### Requirement: 链接检查

SHALL 有一个工具读指定 jar 里全部类引用的 `net.minecraft`、`net.neoforged`、`com.mojang` 的类、方法、字段，对照桥的 Java 那一半，缺的逐条列出（谁引用、缺什么、描述符）并以非 0 退出；一个不缺时退出码 0。窗户、活板门、小径三个 jar SHALL 一个不缺。

#### Scenario: 缺了会报

- **WHEN** 对引用了 `net.minecraft.world.level.block.Block#rmcMissing` 的测试 jar 跑检查
- **THEN** 退出码不是 0，输出里有 `rmcMissing`

#### Scenario: 试点 jar 不缺

- **WHEN** 对窗户、活板门、小径三个 jar 跑检查
- **THEN** 退出码是 0
