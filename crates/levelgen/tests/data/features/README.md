# 地物的对照数据

由 `tools/地物导出/导出.sh` 在原版 26.3 里跑出来，全部要求完全相等。改了导出程序就整个重导；同一输入导两次文件相同。

共同的写法：

- 名字都不带 `minecraft:`（地物、放置配置、群系）；方块状态带，写成 `minecraft:snow[layers=1]`，默认状态不写属性，否则写出全部属性。读回来用 `State::by_name`。
- 一段改动是若干行 `状态名 x,y,z x,y,z …`，列出和装饰前不一样的每一格，状态按名字排、位置按 x、y、z 排；没有改动就没有行。
- 世界高度 -64..320，海平面 63。说到"种子 i 的随机数"都是 `WorldgenRandom(XoroshiroRandomSource(i))`。

## order.txt

主世界地物的总次序，每行 `阶段 放置配置 [skip]`；同一阶段里从上到下就是编号 0、1、2……；带 `skip` 的是只在地下、这一版不做的（照样占编号）。

## random.txt

每行 `random 种子 x z 装饰种子`，后面若干段 `feature:编号/阶段`，每段先 `setFeatureSeed(装饰种子, 编号, 阶段)`，再依次取数：`bounded/N:值` 是 `nextInt(N)`，`int:`、`long:`、`bool:` 照字面，`float:`、`double:`、`gaussian:` 是数的二进制位（十六进制，不补零）。装饰种子是 `setDecorationSeed(种子, x, z)` 的返回值。

## sets.txt

Java `HashSet<BlockPos>` 的遍历次序。每行 `list|pop cx cy cz r h k x,y,z …`：先放进去 x 从 cx-r 到 cx+r（外层）、z 从 cz-r 到 cz+r、y 从 cy 往上 h 层（内层）的位置，x 再加上 k 乘 z 离中心的格数（k 不是 0 时大量撞桶）。`list` 是整个集合的遍历次序；`pop` 是反复取出并删掉遍历次序里的第一个，直到取空：取出的第 n 个（从 1 数）n 是偶数且小于 400 时，把它平移 (3, n%3-1, 2) 再放进去。

## providers.txt

每行 `int|height 提供器的json（没有空格） 种子 40 个值 next:值`：用这个种子的随机数连取 40 次，最后再取一个 `nextLong`。高度提供器的世界高度是 -64..320。

## positions.txt

`chunk 0 cx cz` 开一段：种子 0 的世界，这个区块和周围一圈铺好地表、没装饰过的地形（底层取法，见下）。后面每行 `place 放置配置 种子 x,y,z … next:值`：带群系检查，从（区块最小角 x，-64，区块最小角 z）起过一遍全部修饰器，给出的位置和次序，最后再取一个 `nextLong`。

## features.zip

- `single/<地物>.txt`：单个地物。每段 `place 地形 x y z 种子 true|false` 加一段改动（世界坐标）；`true|false` 是放没放成。
  包括深暗之域和远古城市的两个 `sculk_patch` 序列，各 32 段。序列末尾没放成时，前面已经放的幽匿仍然算改动。
  以区块 (0,0) 为中心的 3×3 个区块，每段都从没动过的地形开始，世界种子 0；地物的随机数和区域的随机数（`level.getRandom()`）都用种子 i 的（两个互不相干的对象）。地形和群系（整个区域一种）见下表，公式在 `Dump.java` 的 `terrain`。
  `cave_vine`、`cave_vine_in_moss`、`moss_patch_ceiling`、`nylium_bonemeal`、`patch_soul_fire`、`spore_blossom` 在这些地形上都没有改动。

  | 地形 | grass | hills | sand | ocean | swamp | snow | ice | cliff |
  |---|---|---|---|---|---|---|---|---|
  | 群系 | plains | forest | desert | warm_ocean | swamp | snowy_plains | frozen_ocean | jungle |

- `decorate/<种子>/<cx>_<cz>_<群系>.txt`：整套装饰一个区块的改动。周围一圈是铺好地表、没装饰过的地形。x、z 相对这个区块的最小角，y 是世界坐标。
- `region/<种子>/<cx>_<cz>_<群系>.txt`：以这个区块为中心的 3×3 个区块依次装饰（z 从小到大，同一个 z 里 x 从小到大），后面的看得见前面的改动；最后和装饰前比的改动，坐标同上（相对中心区块）。

地形是本项目的底层取法：原版的噪声设置去掉洞穴（`without_caves`）和含水层，和 `tests/scenario/levelgen_surface.rs` 的 `solid` 一样。
