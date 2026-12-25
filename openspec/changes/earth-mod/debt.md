# earth-mod 留下的

## 底层里还留着、其实只有真实地球在用的

搬的是"真实地球自己的代码"，下面这些别的生成器也可能用，或者拆开要改地形行为，这次没动。模组经 `modapi::generator` 用它们。

- `crates/world/src/ore.rs`：按坐标放矿（`unearth` 的实现）。超平坦不放矿，原版地形的矿还没接，现在只有真实地球调。
- `world::climate::{Band, Climate}`：气候带和雨雪。天气、结冰、积雪按它算，原版地形是从群系换算过来的。
- `world::trees`、`world::branch`：树的形状和枝干方块。树苗长成树（`sim`）也用。
- `world::terrain_gen::{biome, buried, layered}`：堆一列、地底共用的石头区段。
- `world::worldgen::bands::{BandFeatures, write_features}`：按气候带放模组的地物。
- `world::lod::{Crown, TopOverrides, is_leaf}`、`Ground::cover`：远景的树冠和地表覆盖。
- `ChunkGenerator` 上为它开的可选方法：`cover`、`forests`、`forest`、`prefetch`、`loading`、`spawn_angle`、`climate`、`biomes`、`nests`、`unearth`、`climate_tint`。别的生成器都用默认值。名字是自己起的，原版和 NeoForge 没有对应的东西。

## 没做的

- 没装 `real_earth` 时打开真实地球的世界：只提示缺模组、打不开。原版在缺模组时会问要不要照样打开，这里没有这个选择。
- 存档列表里这类世界标成打不开，说明里写缺 `real_earth`；没有专门的图标。
- 出图工具 `--map-bake`、`--map-world` 没装模组就报错退出；下载进度只打印还剩几个文件，不再打印已下的文件数和字节数（那两个数在模组里，没开口子）。
- `--earth 纬度,经度` 是 `--world-preset rmc:earth` 加设置的简写，名字留在 `client` 的参数里。
- `tools/地图/打包.py` 的输出路径已经指向 `mods/real_earth/data/map/world.bin`，这次没有重新出一遍底图来验证。

## 旧存档

- `earth-2`、`earth-1` 加经纬度的世界照常读；再存一律写成 `earth-2`（`earth-1` 的会多写一项 `bare`，和以前一样）。
- 写着 `"generator": { "preset": "rmc:earth" … }` 的存档按别名读得进，再存照旧写 `earth-2`。
- 没有哪一种旧存档读不了。

## 报给规划会话、不在这次修的

- 默认预设换成 `minecraft:normal` 以后，新建世界默认碰得到原版地形飞行时的慢帧（`terrain-flight-frames` 在修）。
- 原版地形的远景比真实地球的慢、群系的生物名单没接：范围里写明不做。

## 性能

- 超平坦的 `--bench` 只量了一轮，分支的 p99 帧时间是 main 的 2 倍（`bench.md`），看着像噪声但没有证实。合回前排的补跑撤掉了，要在机器空的时候补一对，数字补进 `bench.md`。
