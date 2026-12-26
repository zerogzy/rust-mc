# 数字：commands-terrain

release，视图 `commands:terrain` 里量的，2026-12-26，种子 12345，站在 [-560, 109, 626]。机器上另有别的会话在编译，数字只说明量级；两列是两次运行。

| 命令 | 10:56 那次 | 09:10 那次 |
|---|---|---|
| `/fillbiome` 32×32×29 格（改了 512 个四分之一格） | 3.7 ms | 2.1 ms |
| `/place feature minecraft:oak` | 25.6 ms | 21.1 ms |
| `/place template ws:hut` | 1.7 ms | 0.9 ms |
| `/locate poi #minecraft:bee_home`（扫加载着的全部区块） | 4.2 ms | 4.2 ms |
| `/locate biome minecraft:desert`（1665 格外） | 191 ms | 78 ms |
| `/locate biome minecraft:mushroom_fields`（4869 格外） | 1137 ms | 没量 |

`/locate biome` 在主线程上等结果，找远处的群系会卡住画面一秒左右（原版也是卡服务端主线程）。

**没量的**：

- 查完半径 6400 格也找不到的情形。原打算用蘑菇岛量，结果它在 4869 格外找到了。按查过的面积算大约是上面的 1.7 倍、两秒上下，这是推算，不是实测。
- 没用过 `/fillbiome` 时一列的生成耗时改前改后。范围文件写了命令线不用跑对照，main 的基线程序也已经删了。生成走的仍是种子算的群系，这次没改那条路。
