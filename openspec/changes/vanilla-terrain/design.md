# 设计：vanilla-terrain

## Context

- `crates/levelgen` 能算原版地形，没有 crate 依赖它。底层取法加群系约 1.5 ms 一个区块，现有平地 0.12 ms（levelgen-noise 的 `bench.md`）。
- 现有地形是枚举 `Terrain { Flat, Earth }`。世界高度是常量 0 到 2048，42 个文件用到；另有约 20 处直接写死 0。
- 列是 128 个区段的数组。玩家改动的键是 `x | z<<4 | y<<8`（`u32`）。
- 气候只有五个带，颜色图写死 128 格一个点。

## Goals / Non-Goals

做的见 proposal。不做：地物（树、花草、雪层、水面结冰）、结构、beardifier（取 0）、含水层、洞穴、矿、深板岩、下界、末地、数据包、默认预设的改动。

## Decisions

### D1 高度：存储不变，加每个世界的最低高度

新类型 `LevelHeight { min_y, height }`，方法照 `LevelHeightAccessor`（`contains`、`max_y`、`sections`、`min_section`、`index`）。列的存储仍是最多 128 个区段，列里带 `LevelHeight`，数组下标 = 区段 y − 最低区段 y。对外的接口（读写、网格、事件、光照）一律用世界坐标的 y 和区段 y，不暴露下标。

按段位的 `u128` 集合（露出来的、在长的）位号也是数组下标，只在 `world` 里面用。

不选"按世界分配不同长度的数组"：128 个 `Option<Arc>` 是 1 KB，换成 `Vec` 要多一次跳转，现有世界会变慢，省的内存很少。

### D2 改动的键：解码时按有符号数取 y

编码 `x | z<<4 | (y as u32)<<8` 不变，解码从 `k >> 8` 改成 `(k as i32) >> 8`。y 大于等于 0 时结果相同，所以现有存档一个字节都不变。y 为负时高位是 1，区域文件的下标本来就是 `u32`，写得下。解码集中到一个函数 `world::edit_y`，原来散在 9 处。

### D3 模拟层怎么知道高度

`sim::View` 和客户端的 `EditWorld` 加 `height() -> LevelHeight`，默认 0 到 2048，测试里的假世界不用改。所有转发的实现都要转发它（`Sight`、`vanilla_commands`、`ai/ctx.rs`、`place.rs`），漏一个就会在原版世界里按 0 判断，场景测试用负高度的真实操作守。写死 0 和 `WORLD_HEIGHT` 的地方逐个换。

"没有顶"的哨兵：`top` 没有时返回 −1、`roof` 用 0 当没填，负高度里这两个都是真实的值。换成 `min_y − 1` 和 `Option`。

### D4 生成器接口

`world::generator`：

| 这里 | 照的原件 |
|---|---|
| `trait ChunkGenerator` | `ChunkGenerator` |
| `struct DimensionType { id, height, logical_height }` | `DimensionType`（其余字段没用到，不收） |
| `struct LevelStem { dimension, generator, settings }` | `LevelStem` |
| `struct WorldPreset { id, name, overworld }` | `WorldPreset`，只有主世界 |
| `Registry`（生成器类型、预设） | `BuiltInRegistries.CHUNK_GENERATOR`、`Registries.WORLD_PRESET` |

- `Terrain` 从枚举变成结构，里面是 `LevelStem` 的内容加 `Box<dyn ChunkGenerator>`。现有的方法名都留着，调用方不动。trait 的必须方法只有生成一列和取一片地面；预取、草图、气候、蜂窝、挖开地底、群系有默认实现。
- 造生成器的函数拿到 `GeneratorContext`：种子（`i64`）、设置 json、维度类型、官方 jar 的路径、不长植被的列、哪些列生成过、地物表。返回 `Result`，出错时世界打不开并写出原因。
- 真实地球专有的数据（经纬度、比例尺、地表分类）由 `Terrain::planet()` 取，地图和染色用它。原来 `match Terrain::Earth` 的地方都改成它。
- 登记入口在 `Registrar`：`chunk_generator(path, factory)`、`world_preset(path, name, stem)`，`modapi` 重新导出。冻结在注册表装上的时候。没装注册表的测试里只有自带的。

预设 id：真实地球是引擎自己的，用 `rmc:earth`；超平坦的内容和原版不一样（y 从 0 开始），但一直叫超平坦，用 `minecraft:flat`。

### D5 原版生成器

`world::vanilla::NoiseBasedChunkGenerator`，`world` 依赖 `levelgen`。

- 数据在建生成器时从官方 jar 读一次（约 0.5 s），进程里留着共用；建生成器约 75 ms。
- 一列：要 9 个区块的群系，用分片锁的缓存留着（最近 4096 个），`generate_band_with` 算地表上下一段；区块里有硫磺洞穴群系的，段往下延伸到盖住它（只有它的地下规则会换掉石头）。段以下共用实心石头区段；最底下 5 格的基岩按原版的 `bedrock_floor` 规则逐格算，基岩那个区段不共用。
- `levelgen` 新文件加两个入口：基岩规则单独取值；按步长成批取地面（D8）。不改现有算法。
- 段以下的石头和别的世界一样算"没露出来的地底"：挖到附近才放模组矿。模组地物读周围的地形时和真实地球一样用每一格的地面（表层、三格填充、下面石头），不是逐方块的。

### D6 方块对照表

`levelgen` 给的方块名去引擎注册表里按名字找，建生成器时一次建好数组，下标是 `levelgen` 的方块编号。

核对了官方 jar 里主世界的 `noise_settings/overworld` 和 `material_rule/overworld/**`：用到的方块引擎里都有同名的，**没有要代替的**。这次用到的：

bedrock、calcite、coarse_dirt、dirt、grass_block、gravel、ice、mud、mycelium、packed_ice、podzol、powder_snow、red_sand、red_sandstone、sand、sandstone、snow_block、stone、water，陶瓦 terracotta、white、orange、yellow、brown、red、light_gray。

| 原版名 | 在哪 | 这次怎么办 |
|---|---|---|
| deepslate | 全部群系，y 小于 8 | 换成 stone。范围文件定的：深板岩归扩展模组 |
| cinnabar、sulfur | 只在硫磺洞穴群系，地下 | 引擎有同名的，照放：没有洞穴，整片埋在石头里，挖下去能见到 |
| 铜矿脉、铁矿脉的方块 | 地下 | 不生成矿脉 |

### D7 群系

- 按位置查群系取 D5 的群系缓存，没有就现算（一个区块 0.6 ms）。生成一列时每 4×4 小格的地表群系顺手算出来，放进列的附带数据（16 个编号）。
- 染色、天气、生物按地表群系：在世界最高处成片采样（`surface_biomes`）。不能用固定的高度问，高山底下是洞穴的群系。
- `world::biome::Biomes`：从官方 jar 读群系 json（温度、降水、颜色）和标签，加上模组 jar 的标签。
- 颜色照 `Biome.getGrassColor` 等。原版还要在周围 5×5 格取平均；这里用颜色图的双线性插值代替，边界的过渡形状和原版不完全一样，记进 `debt.md`。
- 天气：`Climate` 加"按原版群系"的来源，`rain` 由 `has_precipitation` 得，温度照 `getHeightAdjustedTemperature`。
- 生物：群系归到五个带，用现有的 `Band::of`：气温 < 0.15 是寒冷，不下雨的是干燥（沙漠、恶地、热带草原），< 0.45 是凉爽，< 0.9 是温和，其余炎热；海洋按同样的规则。原版自己的生物名单这次不接，记 `debt.md`。
- 模组地物：地物表除了五个带，再按群系 id 存一份名单。原版世界用后一份，`height_range` 直接用 y。五个带的那份和现有世界的行为不动；一个带都没对上的警告照旧。

### D8 远景

- 细的两级（一格代表 1、2 格）：用真正生成的列取顶上那一格，和近处完全一样。
- 粗的（4 格起）：`levelgen` 按 4 的倍数的格点成批采密度（`surface_points`），沿 y 用 8 格的插值格点找最上面从实变空的地方，再在两个格点之间线性算出高度。格点上的值和真正生成时用的角点相同，差别只来自地表规则。顶上的方块：取地表群系，在那一列上跑一次地表规则。
- 水：地面低于海平面就填到海平面。
- 远景默认的级数和距离先和真实地球一样，按实测的填充速度定，数字写进 `bench.md`。

### D9 颜色图的格距

`ClimateMap` 加一个格距。真实地球仍是 128，原版世界用 32（512 点盖 16384 格）。着色器里的 128 换成传进来的数。范围外夹到边上，和现在一样。

### D10 存档

`world.json` 加一个可缺省的 `generator` 对象，形状照 `level.dat` 的 `dimensions`：

```json
"generator": {
  "preset": "minecraft:normal",
  "type": "minecraft:overworld", "min_y": -64, "height": 384,
  "generator": { "type": "minecraft:noise", "settings": "minecraft:overworld", "biome_source": { "type": "minecraft:multi_noise", "preset": "minecraft:overworld" } }
}
```

真实地球和超平坦的存档不写它，内容和现在一字不差，旧版游戏也还能开。原版世界的 `terrain` 字段写 `noise-1`：旧版游戏读到会报"不认识这个世界的地形"，不会当成超平坦打开。种子沿用 `seed`（`u32`），原版的 `long` 种子这次输不进去，记 `debt.md`。

### D11 出生点

先用现有的办法：从 (0, 0) 往外找陆地。原版的 `NoiseSpawnFinder` 放在最后一组，做不完就砍，记 `debt.md`。

## Risks / Trade-offs

- 高度改造漏一处 → 用 D3 的逐个清单，加负高度的挖放、存读、光照、命令场景；收尾跑展示清单 16 个视图。
- 现有世界变慢 → 前后各跑一次 `bench_hooks` 和 `--bench`，不许慢到 1.5 倍。
- 原版地形比平地慢十几倍 → 先量一次进世界和飞行的情况，跟不上就记数字，不在这个变更里提速算法。
- 找不到官方 jar → 建原版世界报错写明原因；现有两种世界不受影响。

## 等用户定的

1. 最低高度以下：现有世界读到基岩，原版是虚空，创造模式打穿基岩会掉下去。这次和现有世界一样。
2. 地表没有雪层，水面不结冰：原版由地物 `freeze_top_layer` 放，等地物那一步。

## Migration Plan

存档只加字段。要撤掉时回退合并提交；那时原版世界的存档打不开，别的不受影响。
