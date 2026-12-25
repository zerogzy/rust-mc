# compat-bridge-furniture Specification

## Purpose

Macaw 家具 3.4.2（26.3 NeoForge）的原 jar 走兼容桥，和移植版 `mods/mcwfurnitures` 逐项一致；移植版没有的部分照 jar 的实际行为。

## Requirements

### Requirement: 家具 jar 装得上

`--mods` 里不写 `mcwfurnitures` 时，家具的原 jar SHALL 走桥装上，方块、物品、方块实体类型、菜单类型、创造模式物品页都注册好，启动时没有错误。

#### Scenario: 注册的内容

- **WHEN** 只用桥装上家具 jar
- **THEN** 日志里没有错误；jar 的 `BlockInit` 里的方块全部注册，类型 `mcwfurnitures:furniture_storage` 和菜单 `mcwfurnitures:example_chest` 都在

#### Scenario: 链接检查

- **WHEN** 对家具 jar 跑 `tools/链接检查`
- **THEN** 缺的条数是 0，或者剩下的每一条都在 `debt.md` 里写明为什么不影响

### Requirement: 柜台和移植版一致

移植版有的 96 个柜台，走桥 SHALL 和移植版逐项一致：属性和默认状态、形状、硬度、放下的朝向、右键的结果、格子数、标题、开关的声音、挖掉时掉的东西、存档里的内容、漏斗存取。

#### Scenario: 方块本身

- **WHEN** 两种装法各把 96 个柜台的属性、默认状态、每个状态的形状、硬度、抗爆写成文本
- **THEN** 两份文本一样

#### Scenario: 放置

- **WHEN** 两种装法各朝四个方向放下 96 个柜台
- **THEN** 放下的状态一样

#### Scenario: 打开和存取

- **WHEN** 两种装法各空手右键、拿着石头右键、拿着这种柜台自己右键每个柜台，再往带储物的里面放东西、打开、关上
- **THEN** 右键的结果、打开的界面、标题、放的声音（名字和音量）、格子里的东西都一样

#### Scenario: 存了再读

- **WHEN** 走桥的柜台里放了 5 个圆石和一把磨损 7 的铁剑，存档；分别用走桥和移植版两种装法读这个存档
- **THEN** 两边读到的格子都一样

#### Scenario: 挖掉

- **WHEN** 两种装法各挖掉装着东西的柜台
- **THEN** 掉的东西一样

### Requirement: 移植版没有的家具

其余家具 SHALL 照 jar：衣柜、抽屉、书柜等带储物的能打开、27 格；椅子坐的位置在方块底面上方 0.7 格，沙发在 0.4 格；比较器对着带储物的读到 0。

#### Scenario: 别的储物家具

- **WHEN** 走桥装上，右键每一个带方块实体的方块
- **THEN** 打开的都是三排的箱子界面

#### Scenario: 椅子和沙发

- **WHEN** 走桥装上，右键一把椅子、一张沙发
- **THEN** 坐的位置分别是方块中心、底面上方 0.7 格和 0.4 格

#### Scenario: example_chest 的界面

- **WHEN** 走桥装上，直接打开菜单 `mcwfurnitures:example_chest`，画一帧
- **THEN** 63 个格子，前 27 个指向玩家物品栏第 0 到 26 格；画了一块 176×166 的 `mcwfurnitures:textures/gui/generic_27.png`，没有画文字

### Requirement: 试玩

release 客户端的测试视图 SHALL 走真实输入，核对每一步，截图，出错时退出码不是 0。

#### Scenario: 柜台

- **WHEN** 跑 `--ui-test bridge-play:furniture`，不写 `mcwfurnitures`
- **THEN** 放下柜台、右键打开、用鼠标把快捷栏的东西放进去、关上、再打开，东西还在；截图里是三排箱子界面，退出码 0

#### Scenario: 坐

- **WHEN** 跑 `--ui-test bridge-play:seat`
- **THEN** 放下椅子和沙发，右键坐下，按潜行起来，再坐沙发；退出码 0

#### Scenario: Java 画的界面

- **WHEN** 跑 `--ui-test bridge-play:chest-screen`，直接打开 `example_chest`
- **THEN** 截图里是 jar 的 `FurnitureStorageScreeen` 画的背景和格子，退出码 0
