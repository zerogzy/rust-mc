# vanilla-extra-workstations Specification

## Purpose

原版扩展模组 `vanilla_extra` 补上村庄和村民要用的九种工作方块（烟熏炉、高炉、制图台、制箭台、锻造台、织布机、砂轮、酿造台、讲台），样子、数值和行为照原版 26.3；另外规定钟哪几面敲得响、墙没了怎么变，以及钟响时发给模组的 `BellRing` 事件。

## Requirements

### Requirement: 九种工作方块

装上 `vanilla_extra` 时 SHALL 有 `minecraft:smoker`、`blast_furnace`、`cartography_table`、`fletching_table`、`smithing_table`、`loom`、`grindstone`、`lectern`、`brewing_stand` 九种方块和同名物品，状态属性、默认状态、硬度、抗爆、发光照 26.3 `Blocks.java`；不装时一种也没有。

#### Scenario: 名字和状态

- **WHEN** 装上模组，查这九种
- **THEN** 每种都查得到方块和物品；状态个数是：烟熏炉、高炉各 8，砂轮 12，讲台 16，织布机 4，酿造台 8，其余各 1；默认状态砂轮是 `face=wall,facing=north`，讲台是 `facing=north,has_book=false,powered=false`

#### Scenario: 数值

- **WHEN** 查硬度、抗爆和发光
- **THEN** 烟熏炉、高炉硬度 3.5，点着发光 13、灭着 0；砂轮硬度 2、抗爆 6；木头的五种（制图台、制箭台、锻造台、织布机、讲台）2.5；酿造台 0.5、发光 1

#### Scenario: 不装就没有

- **WHEN** 不装模组
- **THEN** 九个名字都查不到方块

### Requirement: 放置和形状

放置的朝向 SHALL 照 26.3 各自的 `getStateForPlacement`，形状照各自的 `getShape`、`getCollisionShape`。

#### Scenario: 朝向

- **WHEN** 玩家朝南看，往地上放烟熏炉、高炉、织布机、讲台
- **THEN** 四种都朝北

#### Scenario: 砂轮的三种贴法

- **WHEN** 玩家朝南，点石头的顶面、北面、底面各放一个；再对着浮空的矮草（直接替换）低头、平视、抬头各放一个
- **THEN** 两回都依次是 `face=floor,facing=south`、`face=wall,facing=north`、`face=ceiling,facing=south`；平视着点顶面是 `face=floor,facing=south`，点到的面优先；拆掉它贴着的方块，砂轮还在

#### Scenario: 形状

- **WHEN** 查朝北的讲台、酿造台、贴墙朝北的砂轮
- **THEN** 讲台碰撞最高 14/16，轮廓最高 18/16；酿造台碰撞最高 14/16，底座高 2/16、宽 14/16；砂轮的轮子占 x 4/16 到 12/16、y 2/16 到 14/16、z 0 到 12/16

### Requirement: 挖掉和合成

九种的掉落 SHALL 照官方 jar 的 `loot_table/blocks`，合成照官方 jar 的 `recipe`；挖掘工具照 `#mineable/pickaxe`、`#mineable/axe`。

#### Scenario: 掉自己

- **WHEN** 本机有官方 jar，用铁镐挖掉九种里的每一种
- **THEN** 每种掉一个自己

#### Scenario: 要镐的

- **WHEN** 空手挖烟熏炉、高炉、砂轮
- **THEN** 什么都不掉；空手挖制图台掉一个制图台

#### Scenario: 用对工具挖得快

- **WHEN** 比较铁镐和空手挖高炉、酿造台的速度，铁斧和空手挖织布机、讲台的速度
- **THEN** 都是工具快

#### Scenario: 合成得出来

- **WHEN** 本机有官方 jar，照 26.3 的摆法合成除酿造台以外的八种
- **THEN** 都合成得出来，一次一个

### Requirement: 烟熏炉和高炉

烟熏炉 SHALL 只烧 26.3 `smoking` 配方里的东西，高炉只烧 `blasting` 配方里的；烧一样东西 100 刻，一份燃料烧的时间是熔炉的一半。点着、熄灭、界面、漏斗进出、比较器、存档和熔炉一样。

#### Scenario: 快一倍

- **WHEN** 烟熏炉里放生牛肉，高炉里放粗铁，燃料各一块煤，走 100 刻
- **THEN** 第 100 刻各出一个熟牛肉、铁锭；煤的燃烧总时间是 800 刻；方块是 `lit=true`

#### Scenario: 比较器

- **WHEN** 烟熏炉、高炉、熔炉的燃料格各放 64 块煤，另外两格空着，后面放比较器
- **THEN** 三种的比较器输出一样，不是 0；拿走煤以后都是 0

#### Scenario: 不收的不烧

- **WHEN** 烟熏炉里放粗铁，高炉里放生牛肉，各有煤，走 200 刻
- **THEN** 没有产出，煤没有少，方块是 `lit=false`

#### Scenario: 和原版的配方一致

- **WHEN** 本机有官方 jar，逐条读 `smoking`、`blasting` 的配方，材料和产出引擎都有的
- **THEN** 每条的每样材料都烧得出那个产出，时间 100 刻；配方里没有的原版物品一样也烧不了

#### Scenario: 右键开界面

- **WHEN** 右键烟熏炉、高炉
- **THEN** 打开的是熔炉界面，标题是 `container.smoker`、`container.blast_furnace`

#### Scenario: 冒烟

- **WHEN** 点着的烟熏炉、高炉各抽到 1000 次随机显示
- **THEN** 每次冒一缕 `smoke`，烟熏炉的在正中上方 1.1 格，高炉的在正面外 0.52 格，都没有火苗；声音 `block.smoker.smoke`、`block.blastfurnace.fire_crackle` 各 60 到 140 次；灭着的都没有

#### Scenario: 存了再读

- **WHEN** 烧到一半的高炉存盘再读，接着走刻
- **THEN** 三格的东西、剩余燃烧和进度和存的时候一样，按时出铁锭

### Requirement: 讲台的状态

拿着东西右键空讲台 SHALL 不开界面，也不往上放方块；主手空着时 SHALL 轮到副手。`powered=true` 时四周弱信号 15、对下面的方块强信号 15，`false` 时都是 0。没有书的讲台，比较器 SHALL 读到 0，`powered` 是什么都一样。

#### Scenario: 空讲台

- **WHEN** 手里拿着石头右键空讲台，再潜行着右键
- **THEN** 第一次没有放下石头，第二次放下了

#### Scenario: 主手空着

- **WHEN** 主手空着、副手拿着石头，右键空讲台
- **THEN** 副手的石头放在讲台上面，少一块

#### Scenario: 信号

- **WHEN** 讲台是 `powered=true`，下面是石头，石头旁边是红石粉
- **THEN** 红石粉的 `power` 是 15；讲台是 `powered=false` 时，重放的红石粉是 0

#### Scenario: 比较器读空讲台

- **WHEN** 比较器的背面挨着 `powered=true` 的讲台
- **THEN** 比较器输出 0

### Requirement: 没有界面的工作方块

制图台、锻造台、织布机、砂轮、酿造台右键 SHALL 不开界面、不往上放方块；制箭台右键和普通方块一样。

#### Scenario: 右键

- **WHEN** 拿着石头右键这五种和制箭台
- **THEN** 五种都没有放下石头、没有开界面；制箭台旁边放下了石头

### Requirement: 敲钟

右键钟 SHALL 照 26.3 `BellBlock.isProperHit`：点在离底 0.8124 格以上或者顶面、底面不响；落地的只有 `facing` 那条轴的两面响，贴墙的（单墙、双墙）只有另外两面响，吊着的四面都响。敲响、红石敲响都 SHALL 在服务端发一次 `BellRing` 事件，客户端预测时 SHALL NOT 发。

#### Scenario: 哪几面响

- **WHEN** `facing=north` 的落地、单墙、双墙、吊着的钟，各从东南西北四面离底 0.5 格处右键
- **THEN** 落地的南北响，单墙、双墙的东西响，吊着的四面都响；响的放 `block.bell.use`，发 `BellRing`，位置是钟的位置，方向是点到的面

#### Scenario: 红石敲

- **WHEN** 钟旁边的红石块放上又拿掉
- **THEN** `BellRing` 发了一次，不是玩家敲的

#### Scenario: 客户端预测

- **WHEN** 在客户端预测用的 `Level` 上右键钟
- **THEN** 有声音和晃动，没有 `BellRing`

#### Scenario: 听的把钟拆了

- **WHEN** 模组收到 `BellRing` 就把钟换成空气，红石敲响这口钟
- **THEN** 那一格还是空气

### Requirement: 钟的墙

贴墙的钟 SHALL 照 26.3 `BellBlock.updateShape`：双墙的少了一边，变成贴在剩下那边的单墙；单墙的对面放上撑得住的方块，变成双墙；单墙的靠着的那边没了，掉下来。

#### Scenario: 少一边、多一边

- **WHEN** 南北两块石头中间有 `facing=north` 的双墙钟，依次拿掉北边的石头、放回去、拿掉南边的、再拿掉北边的
- **THEN** 依次是 `single_wall,facing=south`、`double_wall,facing=south`、`single_wall,facing=north`、空气

### Requirement: 看得见

九种的模型、贴图 SHALL 在运行时从官方 jar 读。

#### Scenario: 贴图读得到

- **WHEN** 装上模组，用官方 jar 烘焙全部方块
- **THEN** 九种的每个状态都有面，没有用到缺失贴图，日志里没有它们的警告

#### Scenario: 截图

- **WHEN** 离屏跑脚本 `workstations.json`（端到端，主代理看图）
- **THEN** 退出码 0；九种的样子和原版一样，点着的炉子正面亮、冒烟，砂轮三种贴法、讲台四个朝向都对，物品栏里的图标除了酿造台（原版是平的贴图）都是立体的方块
