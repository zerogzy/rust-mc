# Design

## Context

- 参考源码是 `reference/原版源码-26.3`。26.3 和旧版差别不小：没有 `configured_feature` 目录，地物在 `worldgen/feature/`；没有 `random_patch`、`flower` 类型，小块花草是放置修饰器 `count` + `offset` + `block_predicate_filter` 加 `simple_block`；沙漠井是 `overlay` 加 `template`。命名照 26.3。
- 上一个变更（`levelgen-noise`）给了地形、群系和随机数，和原版逐方块对过。

## Goals / Non-Goals

**Goals**：见 proposal.md。

**Non-Goals**：接进游戏；对到引擎方块；下界、末地；结构。放完以后的方块更新（`scheduleTick`、`markPosForPostProcessing`：水往下流、树叶重算距离、悬空的沙子掉下来）和方块实体的内容（蜂巢里的蜂、可疑的沙子的战利品表）不算，记 `debt.md`。

## 地物类型清单

"配置"是主世界群系在地表以上能走到的次数，嵌套在别的地物里的也算。

| 类型 | 配置 | 做不做 |
|---|---|---|
| tree | 35 | 做；树干 10 种、树叶 12 种、树根 1 种、装饰 11 种 |
| simple_block | 51 | 做 |
| random_selector | 21 | 做 |
| overlay | 7 | 做 |
| fallen_tree | 6 | 做 |
| weighted_random_selector | 6 | 做 |
| disk | 5 | 做 |
| block_column | 3 | 做 |
| coral_tree、coral_claw | 各 5 | 做 |
| template | 3 | 做（沙漠井） |
| simple_random_selector、bamboo、iceberg | 各 2 | 做 |
| random_boolean_selector、vegetation_patch、vines、huge_brown_mushroom、huge_red_mushroom、block_blob、blue_ice、spike、freeze_top_layer、no_op | 各 1 | 做 |
| ore、geode、large_dripstone、speleothem、speleothem_cluster、monster_room、fossil、sculk_patch、spring_feature、lake、underwater_magma、multiface_growth、root_system、waterlogged_vegetation_patch | — | 不做：只放在地下（岩浆湖、硫磺泉的地表那几个也归这一类），归原版扩展模组 |
| sequence | — | 做了：地表用不到，和 overlay 一起顺手搬的 |
| block_pile | — | 不做：只有村庄用 |
| 其余（下界、末地的，`fill_layer`、`bonus_chest` 等） | — | 不做：主世界的群系用不到 |

不做的类型读得进来、占着编号，放的时候什么也不做（D3）。

## Decisions

### D1 放在哪、怎么接

全部放 `crates/levelgen/src/feature/`，公开接口是 `levelgen::feature`。读写世界走 trait `WorldGenLevel`：读方块、写方块（只有中心区块周围 3×3 个区块能写，超出的不写并返回 false）、几种高度图、群系、亮度、区域随机数。模块自带一个实现 `Region`：拿 3×3 个 `Chunk` 拼成，维护高度图，记下改了哪些方块。测试和基准用它，以后接进游戏可以另写。

### D2 方块表

地物要知道方块的属性、是不是空气、能不能替换、哪几面是完整的。这些在原版的代码里，jar 里没有 json，所以用导出程序从原版导一张表进仓库（`blocks.txt`，全部方块，照原版的状态编号），编译进程序。方块标签在 jar 里，运行时读。

表里的状态用自己的类型 `State`（编号，按原版次序连续），取属性、改属性是下标运算。和 `levelgen::BlockState`（登记的名字）互相能转。

`canSurvive`、`updateShape` 是每种方块自己的代码，手工搬涉及到的那些：地物会放的、和地表地形里会有的方块。没搬的方块按基类的行为（总能活、不变形）。

### D3 地物的次序和种子

总次序（`FeatureSorter`）用完整清单算，不做的地物也占编号，因为编号进随机种子。放的时候跳过不做的：官方的按名字列了一张单子（有的类型要做、但那个配置只在地下）；数据包里用到不做的类型时读得进来，放的时候什么也不做，`FeatureData::undone` 能列出来。原版没有的类型报错。

原版的 `WorldgenRandom` 是套着 Xoroshiro 的旧式取数法（所有数都走 `next(bits)`），和已有的两种随机源都不同，另写一份。它换种子时不清掉存着的高斯数，照搬；地表地物不取高斯数，跳过地下的不影响结果。

### D4 遍历次序

原版的树、苔藓块、倒木把放过的位置存在 `HashSet<BlockPos>` 里，遍历次序影响后面取的随机数和树叶的距离。这里照 Java `HashMap` 写一个：同样的哈希、扩容、桶内先后，一个桶到 9 个时变成红黑树（根挪到最前面、新的插在父节点后面，次序跟着变）。红黑树不能省：沼泽里高低两层的苔藓块就会撞出来，省了有两格对不上。散列完全相同的两个位置在树里谁左谁右，Java 看对象地址，每次运行都可能不同，这里固定往左。对照数据是 `sets.txt`。

### D5 亮度

装饰时光照还没算，原版读到的是方块光 0、天空光 15（没有数据时的值）。蘑菇因此在露天和洞里都当作亮的，只能长在菌丝、灰化土一类的方块上。`WorldGenLevel::raw_brightness` 默认给 15。`Region` 按这个来。

原版里相邻区块的光照可能已经算过一部分，读到的数和线程的先后有关；这里取没算过的情况。

### D6 结果确定

装饰一个区块只取决于世界种子、数据和开始时 3×3 个区块的方块。同样的输入，什么线程、什么次序算都一样。

原版相邻区块的地物会互相看见（后装饰的看得到先装饰的伸过来的树），所以原版的结果取决于区块生成的先后。接进游戏时要选一种和先后无关的做法，两个选择：

- 每个区块都在没装饰过的地形上装饰，得到一张改动清单；一个区块的最终样子是地形加上自己和周围八个的清单，按固定次序盖上去。只要多算一圈，结果和先后无关；代价是边界两边的地物互相看不见，偶尔会叠在一起。
- 固定装饰的先后（按坐标模 3 分九批）。每个区块都等于原版某种生成次序的结果，但一个区块最远依赖十几个区块以外，单独算一个很贵。

建议第一种，`Region::changes` 和 `FeatureChunk::set` 就是给它用的，场景测试也按它测。和原版的差别要用户点头，收尾说明里提。

### D7 和原版核对

`tools/地物导出` 在原版的类上跑，不起服务器：

- **整套装饰**：3 个种子，每个种子挑一批区块，合起来覆盖能找到的主世界群系。起始地形是上一个变更对过的"底层取法"（地下实心），原版那边和这边各自算，不存文件。导出的是装饰后变了的方块。装饰走原版 `applyBiomeDecoration` 的步骤，跳过不做的地物；放地物的是原版自己的代码。
- **连着装饰**：一片 3×3 个区块按固定次序在同一份地形上依次装饰，后面的看得到前面的。
- **单个地物**：每个地物配置在几种人造地形（草地、起伏的草地、沙地、水底、雪地）的几个位置各放几次，用指定的随机种子。罕见的配置靠这一项覆盖。
- **零件**：随机数、整数和高度提供器、谓词、地物总次序，各导一批数。

对照的条件：矿、洞穴、含水层都没有，和上一个变更一样。

### D8 数学函数

`Mth.sin/cos` 查表，表用 `Math.sin` 造，按原版的写法算。`FancyTrunkPlacer`、`Iceberg` 等直接用 `Math.sin/cos/pow`，Java 和 Rust 末位可能不同；结果都取整后用，核对时没有不一致。用 `libm`，结果不随平台变。

### D9 性能

不设验收线。基准程序量装饰一个区块的耗时，按几种群系分开记，不含地形。
