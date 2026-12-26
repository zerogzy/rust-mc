# 收尾说明：commands-terrain

原版和地形有关的命令做全了：`/locate biome`、`/locate poi`、`/fillbiome`、`/place feature`，加上 `/place template` 的镜像。`/locate structure` 和 `/place` 的另外三种在 `terrain-structures` 里已经有了。

做了的：

1. **`/locate biome <群系或 #标签>`**：照原版的螺旋取样找，半径 6400 格，报坐标和距离。查的是种子算出来的群系，不看 `/fillbiome` 改过的（原版也是这样）。
2. **`/locate poi <兴趣点或 #标签>`**：21 种兴趣点、三个标签，半径 256 格。只找得到加载着的区块里的。
3. **`/fillbiome <角> <角> <群系> [replace <群系或 #标签>]`**：两个角对齐到 4 格，体积上限读规则 `max_block_modifications`。改完草、树叶、水的颜色、下雨下雪、小地图马上跟着变，存进世界目录的 `biomes.json`；没改过群系的世界没有这个文件。
4. **`/place feature <地物> [位置]`**：原版的地物按名字放一个，周围 3×3 个区块要加载着。
5. **`/place template` 的镜像**（`left_right`、`front_back`）：1286 个方块的每个状态都和从原版导出的对照数据一致。

旧存档：照常能进。

## 怎么看

`client.exe --preset 上次 --no-minimap --time 6000 --ui-test commands:terrain`：平原中间一片 32×32 的草变成黄褐色（恶地），中间一棵用命令放的橡树，后面两个小屋沿 x 对称，左边一个蜂箱。要本机的官方 26.3 jar，不要别的 jar，没有环境变量。

自己玩：进一个原版世界，`/fillbiome ~-16 ~-8 ~-16 ~15 ~15 ~15 minecraft:badlands`，`/place feature minecraft:oak`，`/locate biome minecraft:desert`。

## 数字（`bench.md`）

找 1665 格外的沙漠 78～191 ms，找 4869 格外的蘑菇岛 1.1 秒（这段时间画面会停），`/locate poi` 4 ms，改 32×32 的群系 2～4 ms。

## 和原版不一样的

1. `/locate poi` 只看加载着的区块；原版连没加载、存过盘的也找。
2. `/place feature` 不支持直接写地物内容；放地物时光照当成最亮，放完不通知旁边的方块。
3. 用 `/fillbiome` 改过的群系不影响以后生成的区块；原版旁边的新区块会读到。
4. 群系、兴趣点名字写错，执行时才报；原版读命令时就报，函数文件里有这种行时原版整个不载入。

## 下一条线要照着改的

- **联机**：改过的群系还没有同步给客户端的消息。服务端接上世界时，拿 `Terrain::edited_biomes()` 发，客户端收到用 `load_biomes` 装上。
- `sim::commands::Host` 多了 `column(cx, cz)`（默认 `None`），`/locate poi` 靠它；新写宿主时要转发。
- `ChunkGenerator` 多了 `locate_biome`、`has_feature`、`place_feature`、`fill_biomes`、`load_biomes`、`edited_biomes`，都有默认实现；`place_template` 多一个 `mirror` 参数。

没有要用户定的。`terrain-structures` 留的"`/place template` 镜像做不做"已经做了，不用定。
