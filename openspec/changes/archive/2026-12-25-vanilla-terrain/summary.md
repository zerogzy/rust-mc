# 收尾说明：vanilla-terrain

原版 26.3 主世界的地形能在游戏里玩了：新建世界时按地图类型那个按钮换到原版的"默认"（`minecraft:normal`，名字照原版的语言文件），高度 −64～320，地形、群系和地表方块与 `levelgen` 算出的逐方块一致。默认预设没改，还是真实地球；真实地球和超平坦的地形、存档不变。

## 怎么看

release 客户端，都不要求 `run/mods/` 里有哪个 jar，要本机有官方 26.3 的 jar：

```
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:plains   --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:desert   --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:mountain --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:coast    --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain-play:vanilla --out <png>
```

- 前四个用种子 12345（`--seed` 能换），在原点 ±8192 格里自己找地方站，找不到时退出码 1。
- 最后一个是试玩：走一段、到 y = −40 挖两格放一块木板、存了退出再打开核对，出错时退出码 1。存档放系统临时目录 `rmc-test-<pid>-terrain`，做完就删。
- 自己逛：`client.exe --world-preset minecraft:normal`，或者在菜单里新建。

## 等用户定的

- 方块对照表没有要用户定的替代：地表规则用到的方块引擎全都有同名的。唯一换掉的是深板岩（换成石头），范围文件里定的。
- 最低高度以下读到基岩，原版是虚空。
- 地表没有雪层，水面不结冰：原版由地物放，等地物那一步。

## 性能

完整的在 `bench.md`。

- 原版一列 0.81 ms（单线程）；进世界到第一帧约 0.6 秒。
- 飞 20、60 格/秒都没有空洞。
- 近处和远景（30720 格）全部填满 14.5～15.4 秒，真实地球 3.3 秒，慢 4 倍多。远景一块 40 ms。
- 现有两种世界和改前比，平均帧差 0.2%，`bench_hooks` 各项差不到 2%。真实地球 p99 帧时间高 26%，三轮一低两高，像抖动，没再查。

## 做的时候发现并修掉的

- 远景取高度时一次分配十几 GB 内存（做的过程中引入的，没进过 main）。
- 负高度的地下全黑，着色器把 y < 0 写死成实心。

没做的和跟原版不一样的在 `debt.md`。
