# Design

## Context

- 参考源码是 `reference/原版源码-26.3`。26.3 和旧版差别不小，范围文件里几个名字是旧的：`SurfaceRules`/`SurfaceSystem` 现在叫 `MaterialRules`/`MaterialSystem`；`ImprovedNoise` 没有了，对应 `GradientNoise`、`PerlinNoise`、`SmearedPerlinNoise`、`NoiseStack`；`OreVeinifier` 现在是地表规则 `ore_vein`。命名照 26.3。
- 26.3 的密度值是 `float`，坐标是 `double`。范围文件写"原版用 double，不许换成 f32"，意思是不许自己降精度；这里照 26.3 的 f32/f64 混用逐位复刻。
- 26.3 同一个密度函数有两条算法：按体积（一批点）和按单点。两条的浮点运算次序不同，结果末位可能不同，原版在不同的地方用不同的一条，所以两条都要搬。

## Goals / Non-Goals

**Goals**：见 proposal.md。

**Non-Goals**：接进游戏；`Aquifer`、`ore_vein` 规则、`carver`、地物、结构、`Blender`（和旧存档的过渡）、`Beardifier`（结构改地形，按没有结构算，值为 0）；世界高度改造；核对下界和末地；SIMD。

## Decisions

### D1 crate 的依赖

只依赖 `serde_json`、`zip`。接口收 jar 的路径，不自己找；测试和基准用 dev-dependency `assets::find_jar`。以后 `world` 要依赖 `levelgen`，所以 `levelgen` 不能正常依赖 `world`、`assets`。

方块用名字表示（`BlockState` 是进程内登记的编号，带原版的 `minecraft:名字[属性=值]` 文本），接进游戏时再对到引擎的 `BlockId`。

### D2 密度函数的编译

照原版两遍：先内联引用、把 `cache` 登记成编号（按结构相等去重），再给每个节点标出实际依赖的轴，缺的轴包一层切片（只算一层再铺开）。去重和切片会改变走哪条浮点路径，所以要照搬，不是单纯的优化。

常量特化（`ConstAdd` 等）照原版的条件做，因为它决定运算次序。

### D3 采样状态

编译好的函数只读，可以多线程共用；缓存放在 `SamplerContext` 里，每个区块一份、不跨线程。缓存命中规则照原版（同一体积才复用；单点先看上一个位置、再看体积缓冲）。

### D4 数学函数

`Math.pow`、`Math.log` 等在 Java 和 Rust 里末位可能不同。官方 jar 的主世界设置没有用到需要 `Math.pow` 的非特化指数；通用的写上，不保证末位。`Mth.sin` 之类查表的不涉及。

### D5 群系

- 参数表在原版代码里（`OverworldBiomeBuilder`），jar 里没有 json，照抄成 Rust。
- 搜索用原版的 R 树，结构和遍历次序照搬。原版每个线程记住上一次的结果作为初始候选，距离并列时结果因此依赖查询次序；本实现把"上一次"放在查询者手里，区块内按原版的次序查，每个区块从空开始。并列只在参数落在两个区间的公共边界上才有，核对时如有不一致在这里补记。

### D6 没有含水层

本变更不做含水层，"完整"取法按原版 `Aquifer.createDisabled` 填：密度大于 0 是默认方块，否则 y 低于 min(−54, 海平面) 是岩浆、低于海平面是默认流体、其余是空气。原版那边导出时把噪声设置的 `aquifers` 去掉再跑，矿脉规则用原版的调试开关关掉，其余不变，两边条件一样。

### D7 底层取法

主世界 `final_density` 是：滑动（世界上下两端收口）包着一个 `range_choice`，条件是 `sloped_cheese < 1.5625`：成立取 `min(sloped_cheese, 5·entrances)`，不成立取地下的洞穴组合；外面再 `min(…, noodle)`、加 `beardifier`。

底层把两处去掉：

1. 整个 `range_choice` 换成它的输入 `sloped_cheese`；
2. `min(X, noodle)` 换成 `X`。

依据：`sloped_cheese` 就是没有洞穴的地形密度，近地表原本就取它；大于 1.5625 的地方离地表已经深，原版在那里只会往下挖，换成 `sloped_cheese`（仍大于 0）就是实心。`entrances`、`noodle` 只通过 `min` 起作用，去掉只会让密度变大，即只会多出方块。

"形状一致"的含义：没有洞口的地方一致，有洞口的地方底层把洞填上。用官方代码量过（3 个种子各 16 个区块、共 12288 列，比最高的石头）：87.1% 的列完全一样，6.2% 差 1 格，其余多数是洞口（2.8% 差 9 格以上），没有一列底层比完整低。差 1 格的来自插值：密度在 4×8×4 的格子角上取值再插，地下大于 1.5625 的角取的是洞穴组合的值（上限更小），换成 `sloped_cheese` 后把两格之间的过零点略微抬高。试过把 `sloped_cheese` 截到 0.6、0.8、1.0、1.5625：截到 1.5625 几乎没有差别，截得更低差 1 格的少一些、但开始有底层更低的列，不划算，所以不截。

按结构找这两处（`range_choice` 的 `when_in_range` 是以输入为左边的 `min`；`min` 的右边引用名以 `caves/noodle` 结尾），各恰好一处，否则报错，不悄悄给出带洞的地形。原版那边用同一规则改写后导出，两边逐格比。

`preliminary_surface_level` 本来就不含洞穴，不动。

### D8 地表规则

照 `MaterialSystem.buildSurface` 整套搬，包括恶地柱、冰山延伸、陡坡、石头深度、水面高度。`ore_vein` 规则读进来，但当作不匹配。`possibleBiomes`（周围 3×3 区块里有的群系）只影响省掉哪些判断；群系条件恒真或恒假的优化照搬。

### D9 只算地表上下一段

另给一个入口：按 `preliminary_surface_level` 定出上下界，只对这一段采样填方块，下面全当默认方块。体积的 y 起点和高度按 8 格（插值格）对齐。单点和体积路径的差别可能让边界处末位不同，所以要有测试确认底层取法下这一段的方块和整列算的一样。

### D10 对照数据

`tools/地形导出` 用官方 jar 自己的注册表、`RandomState`、`NoiseBasedChunkGenerator`（反射调私有的 `doFill`、`buildSurface`）跑出来。小的是文本，浮点写成位的十六进制；区块方块按列游程编码后放进一个 zip。进仓库的只有算出来的数字和方块名，不含官方的 json。

### D11 性能

先求对，后提速。每组记 `bench.md`，不设验收线。

## Risks / Trade-offs

- 浮点收缩（FMA）：Rust 默认不合并乘加，和 Java 一致；不开 `fast-math` 类选项。
- 整个变更没接进游戏，错误只能靠对照数据发现，所以种子和位置要包含负坐标、远处、各气候。
- 提速（SIMD、改次序）会破坏逐位一致，留给以后，收尾说明给建议。
